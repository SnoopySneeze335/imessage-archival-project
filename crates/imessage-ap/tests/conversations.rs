//! The conversation list and item windows the web app loads (decision 0011),
//! on the demo archive.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use fixture_gen::{Variant, generate_variant};
use http_body_util::BodyExt;
use imessage_ap::{
    archive, auth,
    dirs::Dirs,
    ingest,
    server::{AppState, Config, router},
    view::{
        check,
        conversations::{MAX_WINDOW, UNFILED},
    },
};
use serde_json::Value;
use tower::ServiceExt;

const HOST: &str = "192.168.1.20:8080";
const PEER: &str = "192.168.1.30:50000";

struct App {
    _tmp: tempfile::TempDir,
    state: Arc<AppState>,
    dirs: Dirs,
    cookie: String,
}

fn request(method: &str, uri: &str, body: Option<Value>, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST);
    if method != "GET" {
        b = b.header(header::ORIGIN, format!("http://{HOST}"));
    }
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    let mut req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    req.extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    req
}

async fn demo_app() -> App {
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    generate_variant(&backup, Variant::Demo { large: false }).unwrap();
    let dirs = Dirs::under(&tmp.path().join("data"));
    ingest::run(&backup, &dirs).unwrap();
    let web = tmp.path().join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<!doctype html><title>t</title>").unwrap();
    let state = AppState::new(Config {
        web_dir: web,
        dirs: dirs.clone(),
        trusted_proxies: auth::parse_proxies("").unwrap(),
        demo: true,
    })
    .unwrap();
    let code = state.setup_code().unwrap();
    let res = router(state.clone())
        .oneshot(request(
            "POST",
            "/api/auth/setup",
            Some(serde_json::json!({ "code": code, "password": "demo1234" })),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    App {
        _tmp: tmp,
        state,
        dirs,
        cookie,
    }
}

async fn get(app: &App, uri: &str) -> (StatusCode, Value) {
    let res = router(app.state.clone())
        .oneshot(request("GET", uri, None, Some(&app.cookie)))
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn conversation<'a>(list: &'a [Value], title: &str) -> &'a Value {
    list.iter()
        .find(|c| c["title"] == title)
        .unwrap_or_else(|| panic!("no conversation titled {title}"))
}

#[tokio::test]
async fn the_list_holds_what_check_render_lists_newest_first() {
    let app = demo_app().await;
    let (status, body) = get(&app, "/api/conversations").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["present"], true);
    let list = body["conversations"].as_array().unwrap();

    let db = archive::open_read_only(&app.dirs).unwrap();
    let report = check::run(&db, check::Options::default()).unwrap();
    // Every chat with an item, plus Unfiled for the orphan.
    assert_eq!(list.len(), report.conversations + 1);
    let unfiled: Vec<_> = list.iter().filter(|c| c["id"] == UNFILED).collect();
    assert_eq!(unfiled.len(), 1);
    assert_eq!(
        unfiled[0]["items"].as_u64().unwrap() as usize,
        report.problems["problem:orphan"].count
    );
    // Items across all conversations are the report's items.
    let items: u64 = list.iter().map(|c| c["items"].as_u64().unwrap()).sum();
    assert_eq!(items as usize, report.items);

    let times: Vec<i64> = list
        .iter()
        .map(|c| c["last"]["sent_at"].as_i64().unwrap())
        .collect();
    assert!(times.windows(2).all(|w| w[0] >= w[1]), "{times:?}");

    let group = conversation(list, "All message kinds (group)");
    assert_eq!(group["group"], true);
    assert!(group["addresses"].as_array().unwrap().len() >= 3);
    let one = conversation(list, "All message kinds");
    assert_eq!(one["group"], false);
    assert_eq!(one["addresses"].as_array().unwrap().len(), 1);
    // The preview item is the conversation's newest.
    assert_eq!(one["last"]["body"]["kind"], "message");
}

#[tokio::test]
async fn windows_carry_layout_that_does_not_depend_on_the_window() {
    let app = demo_app().await;
    let (_, body) = get(&app, "/api/conversations").await;
    let list = body["conversations"].as_array().unwrap();
    let id = conversation(list, "All message kinds")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let total = conversation(list, "All message kinds")["items"]
        .as_u64()
        .unwrap() as usize;
    assert!(total > 60 && total <= MAX_WINDOW, "{total}");

    let (status, whole) = get(
        &app,
        &format!("/api/conversations/{id}/items?start=0&end={total}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(whole["total"], total);
    let whole = whole["items"].as_array().unwrap();
    assert_eq!(whole.len(), total);
    for (i, item) in whole.iter().enumerate() {
        assert_eq!(item["index"], i);
        assert!(item["guid"].is_string() && item["body"]["kind"].is_string());
    }
    assert_eq!(whole[0]["separator"], true);
    assert_eq!(whole[0]["run_start"], true);
    assert_eq!(whole[total - 1]["run_end"], true);
    // The owner's label messages run together with their examples only when
    // both are the owner's, so some items continue a run and some end one.
    assert!(whole.iter().any(|i| i["run_start"] == false));
    assert!(whole.iter().any(|i| i["run_end"] == false));

    // The same items loaded in small windows have the same layout.
    for start in (0..total).step_by(7) {
        let end = (start + 7).min(total);
        let (_, part) = get(
            &app,
            &format!("/api/conversations/{id}/items?start={start}&end={end}"),
        )
        .await;
        for item in part["items"].as_array().unwrap() {
            let i = item["index"].as_u64().unwrap() as usize;
            assert_eq!(item, &whole[i], "item {i} in window {start}..{end}");
        }
    }
}

#[tokio::test]
async fn bad_windows_and_unknown_conversations_are_refused() {
    let app = demo_app().await;
    for (uri, status) in [
        (
            "/api/conversations/999999/items?start=0&end=1",
            StatusCode::NOT_FOUND,
        ),
        (
            "/api/conversations/abc/items?start=0&end=1",
            StatusCode::NOT_FOUND,
        ),
        (
            "/api/conversations/unfiled/items?start=1&end=1",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/conversations/unfiled/items?start=0&end=99",
            StatusCode::BAD_REQUEST,
        ),
        ("/api/conversations/unfiled/items", StatusCode::BAD_REQUEST),
    ] {
        let (got, _) = get(&app, uri).await;
        assert_eq!(got, status, "{uri}");
    }
    let (status, body) = get(&app, "/api/conversations/unfiled/items?start=0&end=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"][0]["features"][0], "message");

    // Too large a window, even inside a long enough conversation.
    let (_, body) = get(&app, "/api/conversations").await;
    let big = body["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["items"].as_u64().unwrap() as usize > 0)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (got, _) = get(
        &app,
        &format!(
            "/api/conversations/{big}/items?start=0&end={}",
            MAX_WINDOW + 1
        ),
    )
    .await;
    assert_eq!(got, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_conversation_api_needs_a_session() {
    let app = demo_app().await;
    for uri in [
        "/api/conversations",
        "/api/conversations/unfiled/items?start=0&end=1",
        "/api/messages/x/thread",
    ] {
        let res = router(app.state.clone())
            .oneshot(request("GET", uri, None, None))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[tokio::test]
async fn an_empty_data_directory_lists_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let web = tmp.path().join("web");
    std::fs::create_dir_all(&web).unwrap();
    let dirs = Dirs::under(&tmp.path().join("data"));
    let state = AppState::new(Config {
        web_dir: web,
        dirs: dirs.clone(),
        trusted_proxies: Vec::new(),
        demo: false,
    })
    .unwrap();
    let code = state.setup_code().unwrap();
    let res = router(state.clone())
        .oneshot(request(
            "POST",
            "/api/auth/setup",
            Some(serde_json::json!({ "code": code, "password": "demo1234" })),
            None,
        ))
        .await
        .unwrap();
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let app = App {
        _tmp: tmp,
        state,
        dirs,
        cookie,
    };
    let (status, body) = get(&app, "/api/conversations").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["present"], false);
    assert_eq!(body["conversations"].as_array().unwrap().len(), 0);
}

/// Every item of the 1:1 "All message kinds" conversation, and its id.
async fn kinds_items(app: &App) -> (String, Vec<Value>) {
    let (_, body) = get(app, "/api/conversations").await;
    let list = body["conversations"].as_array().unwrap();
    let c = conversation(list, "All message kinds");
    let id = c["id"].as_str().unwrap().to_owned();
    let total = c["items"].as_u64().unwrap();
    let (_, w) = get(
        app,
        &format!("/api/conversations/{id}/items?start=0&end={total}"),
    )
    .await;
    (id, w["items"].as_array().unwrap().clone())
}

/// The item right after the label message for `label` (decision 0010).
fn example<'a>(items: &'a [Value], label: &str) -> &'a Value {
    let at = items
        .iter()
        .position(|i| {
            i["body"]["text"]
                .as_str()
                .is_some_and(|t| t.starts_with(&format!("▶ {label}:")))
        })
        .unwrap_or_else(|| panic!("no label message for {label}"));
    &items[at + 1]
}

#[tokio::test]
async fn messages_come_in_parts_with_reactions_and_quotes_on_them() {
    let app = demo_app().await;
    let (_, items) = kinds_items(&app).await;

    let parted = example(&items, "parts");
    let kinds: Vec<&str> = parted["body"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["text", "attachment", "text"]);
    let reactions = parted["reactions"].as_array().unwrap();
    assert_eq!(reactions.len(), 1);
    assert_eq!(reactions[0]["part"], 1);

    // The reply quotes part 1, the photo.
    let reply = example(&items, "reply:quote");
    assert_eq!(reply["quote"]["available"], true);
    assert_eq!(reply["quote"]["guid"], parted["guid"]);
    assert_eq!(reply["quote"]["media"], "web_image");

    // A reply whose original is gone quotes nothing, and says so.
    let gone = example(&items, "problem:reply_target_missing");
    assert_eq!(gone["quote"]["available"], false);
    assert!(gone["quote"]["text"].is_null());

    let edited = example(&items, "edit_history");
    let history = edited["history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["part"], 0);
    assert_eq!(history[0]["versions"].as_array().unwrap().len(), 2);

    let unsent = example(&items, "unsent_part");
    assert_eq!(unsent["unsent_parts"], serde_json::json!([1]));
    assert_eq!(unsent["edited"], false);

    let blank = example(&items, "problem:empty:blank_text");
    assert_eq!(blank["body"]["empty"], "blank_text");
    assert_eq!(blank["body"]["parts"], serde_json::json!([]));
}

#[tokio::test]
async fn a_thread_lists_its_original_and_replies_where_they_sit() {
    let app = demo_app().await;
    let (id, items) = kinds_items(&app).await;
    let original = example(&items, "thread");
    assert_eq!(original["thread_replies"], 3);
    let guid = original["guid"].as_str().unwrap();

    let (status, thread) = get(&app, &format!("/api/messages/{guid}/thread")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(thread["total"], 3);
    assert_eq!(thread["original"]["guid"], guid);
    assert_eq!(thread["original"]["conversation"], id.as_str());
    assert_eq!(thread["original"]["index"], original["index"]);
    let replies = thread["replies"].as_array().unwrap();
    assert_eq!(replies.len(), 3);
    for r in replies {
        assert_eq!(r["reply_to"], guid);
        let at = r["index"].as_u64().unwrap() as usize;
        assert_eq!(
            items[at]["guid"], r["guid"],
            "replies sit where the window has them"
        );
    }

    // A thread whose original is not in the archive still lists its reply.
    let gone = example(&items, "problem:reply_target_missing");
    let target = gone["reply_to"].as_str().unwrap();
    let (status, thread) = get(&app, &format!("/api/messages/{target}/thread")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(thread["original"].is_null());
    assert_eq!(thread["replies"][0]["guid"], gone["guid"]);

    let (status, _) = get(&app, "/api/messages/no-such-guid/thread").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
