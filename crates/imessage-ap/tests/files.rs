//! Attachment files over HTTP (decision 0014), on the demo archive with its
//! files copied and converted: what each URL serves, range requests, and
//! that documents only download.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
    response::Response,
};
use fixture_gen::{Variant, generate_variant};
use http_body_util::BodyExt;
use imessage_ap::{
    archive, attachments, auth, derive,
    dirs::Dirs,
    ingest,
    server::{AppState, Config, router},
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

fn request(uri: &str, cookie: Option<&str>, range: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, HOST);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(r) = range {
        b = b.header(header::RANGE, r);
    }
    let mut req = b.body(Body::empty()).unwrap();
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
    attachments::run(&backup, &dirs, &attachments::Options::default()).unwrap();
    derive::run(&dirs, &derive::Options::default()).unwrap();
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
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/auth/setup")
        .header(header::HOST, HOST)
        .header(header::ORIGIN, format!("http://{HOST}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({ "code": code, "password": "demo1234" }).to_string(),
        ))
        .unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    let res = router(state.clone()).oneshot(req).await.unwrap();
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

async fn get(app: &App, uri: &str, range: Option<&str>) -> Response {
    router(app.state.clone())
        .oneshot(request(uri, Some(&app.cookie), range))
        .await
        .unwrap()
}

async fn body(res: Response) -> Vec<u8> {
    res.into_body().collect().await.unwrap().to_bytes().to_vec()
}

fn header_of(res: &Response, name: header::HeaderName) -> String {
    res.headers()
        .get(name)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default()
}

/// The hash of the file a demo attachment holds.
fn sha_of(app: &App, name: &str) -> String {
    let db = archive::open_read_only(&app.dirs).unwrap();
    db.query_row(
        "SELECT sha256 FROM attachment WHERE transfer_name = ?1 AND sha256 IS NOT NULL",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

/// Every attachment in the "All message kinds" conversation, as the app
/// gets them.
async fn kinds_attachments(app: &App) -> Vec<Value> {
    let res = get(app, "/api/conversations", None).await;
    let list: Value = serde_json::from_slice(&body(res).await).unwrap();
    let c = list["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["title"] == "All message kinds")
        .unwrap();
    let (id, n) = (c["id"].as_str().unwrap(), c["items"].as_u64().unwrap());
    let mut out = Vec::new();
    let mut start = 0;
    while start < n {
        let end = (start + 300).min(n);
        let res = get(
            app,
            &format!("/api/conversations/{id}/items?start={start}&end={end}"),
            None,
        )
        .await;
        let w: Value = serde_json::from_slice(&body(res).await).unwrap();
        for item in w["items"].as_array().unwrap() {
            if let Some(a) = item["body"]["attachments"].as_array() {
                out.extend(a.iter().cloned());
            }
            for r in item["reactions"].as_array().unwrap() {
                if !r["sticker"].is_null() {
                    out.push(r["sticker"].clone());
                }
            }
            if let Some(img) = item["body"]["card"]["image"].as_object() {
                out.push(Value::Object(img.clone()));
            }
        }
        start = end;
    }
    out
}

fn by_name<'a>(all: &'a [Value], name: &str) -> &'a Value {
    all.iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no attachment {name}"))
}

#[tokio::test]
async fn files_need_a_session() {
    let app = demo_app().await;
    let sha = sha_of(&app, "IMG_2001.PNG");
    let res = router(app.state.clone())
        .oneshot(request(&format!("/api/files/{sha}/thumb"), None, None))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn windows_carry_urls_that_serve_derived_files_first() {
    let app = demo_app().await;
    let all = kinds_attachments(&app).await;

    // A PNG: a thumbnail sized before it loads, and the original to open.
    let png = by_name(&all, "IMG_2001.PNG");
    let thumb = png["urls"]["thumb"].as_str().unwrap();
    let size = png["thumb_size"].as_array().unwrap();
    assert!(size[0].as_u64().unwrap() > 0 && size[1].as_u64().unwrap() > 0);
    assert_eq!(png["urls"]["view"], png["urls"]["original"]);
    let res = get(&app, thumb, None).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_of(&res, header::CONTENT_TYPE), "image/webp");
    assert!(header_of(&res, header::CACHE_CONTROL).contains("immutable"));
    assert_eq!(&body(res).await[8..12], b"WEBP");

    // A HEIC photo opens its preview, never the HEIC.
    let heic = by_name(&all, "IMG_2201.HEIC");
    let view = heic["urls"]["view"].as_str().unwrap();
    assert!(view.ends_with("/preview"), "{view}");
    let res = get(&app, view, None).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(header_of(&res, header::CONTENT_TYPE).starts_with("image/"));

    // A voice message plays its conversion.
    let voice = by_name(&all, "Audio Message.caf");
    assert!(voice["urls"]["play"].as_str().unwrap().ends_with("/audio"));
    assert!(voice["urls"]["thumb"].is_null());

    // Missing files have no URLs; the placeholder names the file.
    let missing = by_name(&all, "IMG_2401.HEIC");
    assert!(missing["urls"].is_null());
    assert_eq!(missing["state"], "missing");

    // The sticker reaction and the link preview draw their images.
    let sticker = by_name(&all, "sticker-reaction.png");
    assert!(sticker["urls"]["thumb"].is_string());
    let preview = by_name(&all, "preview.png");
    assert!(preview["urls"]["view"].is_string());
}

/// Decision 0016: an animated GIF draws its animated copy from the derived
/// store; a one-frame GIF has none and keeps its thumbnail; a link-preview
/// image stored with no type is typed by its bytes and shown.
#[tokio::test]
async fn gifs_animate_and_untyped_images_are_shown() {
    let app = demo_app().await;
    let all = kinds_attachments(&app).await;

    let gif = by_name(&all, "trail-dance.gif");
    assert_eq!(gif["media"], "web_image");
    let anim = gif["urls"]["anim"].as_str().unwrap();
    assert!(anim.ends_with("/anim"), "{anim}");
    let res = get(&app, anim, None).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_of(&res, header::CONTENT_TYPE), "image/webp");
    let webp = body(res).await;
    // An animated WebP: a VP8X header with the animation flag, and frames.
    assert_eq!(&webp[8..16], b"WEBPVP8X");
    assert!(webp[20] & 0x02 != 0, "no animation flag");
    assert!(webp.windows(4).filter(|w| w == b"ANMF").count() >= 2);
    // Full screen still opens the original GIF.
    assert_eq!(gif["urls"]["view"], gif["urls"]["original"]);

    let still = by_name(&all, "still.gif");
    assert!(still["urls"]["anim"].is_null());
    assert!(still["urls"]["thumb"].is_string());
    assert_eq!(still["state"], "ok");
    let sha = sha_of(&app, "still.gif");
    let res = get(&app, &format!("/api/files/{sha}/anim"), None).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let untyped = by_name(&all, "8F3C2A.pluginPayloadAttachment");
    assert_eq!(untyped["media"], "web_image");
    assert!(untyped["urls"]["thumb"].is_string());
    let res = get(&app, untyped["urls"]["original"].as_str().unwrap(), None).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_of(&res, header::CONTENT_TYPE), "image/png");
    assert!(!header_of(&res, header::CONTENT_DISPOSITION).starts_with("attachment"));
}

#[tokio::test]
async fn video_answers_range_requests() {
    let app = demo_app().await;
    let all = kinds_attachments(&app).await;
    let play = by_name(&all, "IMG_2301.MP4")["urls"]["play"]
        .as_str()
        .unwrap()
        .to_owned();
    let full = get(&app, &play, None).await;
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(header_of(&full, header::ACCEPT_RANGES), "bytes");
    let whole = body(full).await;

    let res = get(&app, &play, Some("bytes=0-99")).await;
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header_of(&res, header::CONTENT_TYPE), "video/mp4");
    assert_eq!(
        header_of(&res, header::CONTENT_RANGE),
        format!("bytes 0-99/{}", whole.len())
    );
    assert_eq!(body(res).await, whole[..100]);

    // Safari asks for the last bytes too.
    let res = get(&app, &play, Some("bytes=-10")).await;
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(body(res).await, whole[whole.len() - 10..]);
}

#[tokio::test]
async fn documents_only_download() {
    let app = demo_app().await;
    let sha = sha_of(&app, "Itinerary.pdf");
    let res = get(&app, &format!("/api/files/{sha}/original"), None).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        header_of(&res, header::CONTENT_TYPE),
        "application/octet-stream"
    );
    let d = header_of(&res, header::CONTENT_DISPOSITION);
    assert!(
        d.starts_with("attachment; filename=\"Itinerary.pdf\""),
        "{d}"
    );
    assert_eq!(
        header_of(&res, header::CONTENT_SECURITY_POLICY),
        imessage_ap::server::CONTENT_SECURITY_POLICY
    );
    assert_eq!(header_of(&res, header::X_CONTENT_TYPE_OPTIONS), "nosniff");

    // An image shows in the page, or downloads under its name when asked.
    let png = sha_of(&app, "IMG_2001.PNG");
    let res = get(&app, &format!("/api/files/{png}/original"), None).await;
    assert_eq!(header_of(&res, header::CONTENT_DISPOSITION), "inline");
    assert_eq!(header_of(&res, header::CONTENT_TYPE), "image/png");
    let res = get(&app, &format!("/api/files/{png}/original?download"), None).await;
    assert!(header_of(&res, header::CONTENT_DISPOSITION).contains("IMG_2001.PNG"));
}

#[tokio::test]
async fn unknown_files_and_variants_are_not_found() {
    let app = demo_app().await;
    let pdf = sha_of(&app, "Itinerary.pdf");
    for uri in [
        format!("/api/files/{}/original", "0".repeat(64)),
        format!("/api/files/{pdf}/thumb"),
        format!("/api/files/{pdf}/bogus"),
        "/api/files/..%2F..%2Fetc%2Fpasswd/original".to_owned(),
        format!("/api/files/{}/original", pdf.to_uppercase()),
    ] {
        let res = get(&app, &uri, None).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

/// The viewer's and gallery's list (decision 0015) holds exactly the
/// photos and videos the conversation draws with something to show, in
/// order, each pointing at its item.
#[tokio::test]
async fn media_list_matches_the_drawn_photos_and_videos() {
    let app = demo_app().await;
    let res = get(&app, "/api/conversations", None).await;
    let list: Value = serde_json::from_slice(&body(res).await).unwrap();
    let id = list["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["title"] == "All message kinds")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = get(&app, &format!("/api/conversations/{id}/media"), None).await;
    assert_eq!(res.status(), StatusCode::OK);
    let m: Value = serde_json::from_slice(&body(res).await).unwrap();
    let media = m["media"].as_array().unwrap();
    assert_eq!(m["total"].as_u64().unwrap() as usize, media.len());

    let expected: Vec<String> = kinds_attachments(&app)
        .await
        .iter()
        .filter(|a| {
            !a["urls"].is_null()
                && match a["media"].as_str().unwrap() {
                    "web_image" | "image" => !a["urls"]["view"].is_null(),
                    "video" => !a["urls"]["play"].is_null(),
                    _ => false,
                }
        })
        // Link-preview images are drawn on their card, not listed.
        .filter(|a| {
            a["name"] != "preview.png"
                && !a["name"]
                    .as_str()
                    .is_some_and(|n| n.ends_with(".pluginPayloadAttachment"))
        })
        .map(|a| a["guid"].as_str().unwrap().to_owned())
        .collect();
    let got: Vec<String> = media
        .iter()
        .map(|e| e["guid"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(got, expected);
    assert!(media.iter().any(|e| e["media"] == "video"));
    assert!(media.iter().all(|e| e["media"] != "sticker"));
    // Positions only grow, and each points at an item that holds the file.
    let indexes: Vec<u64> = media.iter().map(|e| e["index"].as_u64().unwrap()).collect();
    assert!(indexes.windows(2).all(|w| w[0] <= w[1]));
    let first = &media[0];
    let i = first["index"].as_u64().unwrap();
    let res = get(
        &app,
        &format!("/api/conversations/{id}/items?start={i}&end={}", i + 1),
        None,
    )
    .await;
    let w: Value = serde_json::from_slice(&body(res).await).unwrap();
    let held = w["items"][0]["body"]["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["guid"] == first["guid"]);
    assert!(held);

    let res = get(&app, "/api/conversations/999999/media", None).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
