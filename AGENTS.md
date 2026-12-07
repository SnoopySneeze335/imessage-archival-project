# AGENTS.md

Rules for every coding agent working in this repo (Claude Code, Codex and
others). Full detail lives in [docs/SPEC.md](docs/SPEC.md); progress is
tracked in [docs/ROADMAP.md](docs/ROADMAP.md). If this file and the spec
disagree, the spec wins. Point it out in the PR.

## Summary

imessage-ap is a self-hosted, open-source archive for iMessage history. It
imports local iPhone backups, keeps every message and attachment permanently,
and shows them in a fast, iMessage-like web app. It runs as one Docker
container, for one user, on a home server reachable over Tailscale. No data
ever leaves that server.

**Milestone in progress: 4, Viewer.** Work only on it unless told otherwise.

## Stack

| Layer | Choice |
| --- | --- |
| Backup reading | `imessage-database` crate (`crabapple` for encrypted backups in Milestone 7) |
| Server, ingester, CLI | Rust 2024, axum, rusqlite (`crates/imessage-ap`) |
| Database | SQLite in WAL mode, FTS5 for search |
| Media | ImageMagick with libheif (`libheif-plugin-libde265`), ffmpeg |
| Frontend | React, TypeScript (strict), Vite, TanStack Virtual (`web/`) |
| Charts | Apache ECharts |
| Packaging | Multi-stage Dockerfile, linux/amd64, `ghcr.io/<owner>/imessage-ap` |

## Layout

```
crates/imessage-ap/   server + CLI (serve, ingest, stats, healthcheck)
fixtures/generator/   make-fixture: builds the fake iPhone backup
fixtures/media/       tiny invented media the generator embeds
web/                  React app, built to web/dist
scripts/ci/           repository guards (file size, PII scan)
scripts/cloud-setup.sh  toolchain setup for cloud sessions
docker/               container entrypoint, demo.sh (`docker run … demo`)
docs/                 SPEC.md, ROADMAP.md
docs/decisions/       decision records (read before changing what they cover)
docs/reference/       real iOS schemas (no data); the fixture must match them
```

## Commands

```bash
# Rust (toolchain pinned in rust-toolchain.toml)
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all

# Fake backups for tests and manual runs -> fixtures/out/ (gitignored)
cargo run -p fixture-gen -- --out fixtures/out/backup-v1 --force
cargo run -p fixture-gen -- --out fixtures/out/backup-v2 --variant v2 --force  # later backup
cargo run -p fixture-gen -- --out fixtures/out/demo --variant demo --large --force  # every message kind

# Server against the built web app (first run prints a setup code to the log)
cargo run -p imessage-ap -- serve --port 8080 --data ./data --web web/dist
cargo run -p imessage-ap -- set-password --data ./data   # or --stdin

# Demo archive of invented data (password demo1234); --prepare only builds the data
scripts/demo.sh

# Import the fixture and print counts
cargo run -p imessage-ap -- ingest --backup fixtures/out/backup-v1 --data ./data
cargo run -p imessage-ap -- attachments --backup fixtures/out/backup-v1 --data ./data  # files + thumbnails; resumable
cargo run -p imessage-ap -- derive --data ./data --plan  # what derive would do; converts nothing
cargo run -p imessage-ap -- derive --data ./data   # previews, voice and video conversions, animated GIFs; resumable; --kind image|video|voice|gif
cargo run -p imessage-ap -- stats --data ./data
cargo run -p imessage-ap -- check-render --data ./data   # every message through the view; counts and GUIDs only
cargo run -p imessage-ap -- inspect --backup fixtures/out/backup-v1   # stickers and backgrounds in a backup; counts and key names only
cargo run -p imessage-ap -- migrate --data ./data   # schema upgrade only (ingest also migrates)

# Web
cd web && npm ci && npm run typecheck && npm run build   # npm run dev proxies /api to :8080
cd web && npm run e2e -- --project=chromium   # browser tests; needs cargo build and scripts/demo.sh --prepare

# Guards (CI runs these; run them before pushing)
scripts/ci/check-file-size.sh
scripts/ci/check-pii.sh

# Image (PRs from this repo are also pushed as ghcr.io/<owner>/imessage-ap:pr-<N>)
docker build -t imessage-ap .
```

A change is done when fmt, clippy, the tests, the web build and both guards pass.

## Privacy rules (non-negotiable)

- **No real data, ever.** No real messages, contacts, phone numbers, emails,
  attachments, backups or databases in the repo, its history, tests, logs,
  issues or PRs. Tests use only the generated fixture backup.
- Fixtures use invented people, fictional `555-0100`..`555-0199` numbers and
  `example.com`/`.org`/`.net` emails, and live only under `fixtures/`.
  CI fails on phone or email patterns anywhere else, and on any file over 5 MB.
- When the real backup misbehaves, the user shares **counts, error messages
  and GUIDs only**. Never ask for message text, names or numbers.
- **No outbound network requests at runtime**: no CDNs, web fonts, analytics,
  telemetry, update checks or link-preview fetching. Every response carries
  `Content-Security-Policy: default-src 'self'`; never loosen it to allow
  another origin. Bundle every asset.
- Logs never contain message text, names or addresses: log GUIDs and counts.
  Request logs carry the route pattern only, never query strings or bodies.
- Screenshots in PRs and issues come from the demo archive only.
- Nothing before Milestone 9 may need a secure context (clipboard API,
  `crypto.subtle`, service workers): plain HTTP must keep working.
- Backup passwords are used for one import run only and never written to disk.
- Never write anything into a backup folder; `/backups` is mounted read-only.

## Non-goals for v1 (refuse to add these)

- Sending, replying to or editing messages.
- Live sync with a phone, Mac or iCloud; data arrives only by importing backups.
- Multiple users, sharing or public access.
- Any cloud service or outbound request at runtime, including link previews
  and telemetry.
- LLMs of any kind.
- Importing CopyTrans PDFs or other exports.
- iCloud backups; only local Apple Devices / iTunes backups.

## Data rules

- Message identity is Apple's GUID; attachment file identity is its sha256.
- The archive is append-only. A message missing from a newer backup stays,
  and a changed message keeps every version. Imports are idempotent.
- `archive.db`, blobs and derived files are rebuildable from backups.
  `user.db` (people, links, merges, settings) is not: treat changes to its
  schema with extra care and provide migrations.
- Times are stored in UTC and displayed in the user's timezone setting.

## Decisions

Lasting technical decisions are recorded in `docs/decisions/NNNN-title.md`
(context, decision, consequences). Read the relevant ones before changing
what they cover; to reverse one, add a new record that supersedes it.

- [0001](docs/decisions/0001-runtime-image.md): Ubuntu 24.04 runtime image,
  `libheif-plugin-libde265`, and the build-time HEIC decode check.
- [0002](docs/decisions/0002-archive-identity.md): archive.db identity keys,
  append-only imports, and strictly read-only backup access.
- [0003](docs/decisions/0003-count-check-differences.md): why the archive's
  handle and chat counts differ from the crate's, and the Jan 4 leftovers.
- [0004](docs/decisions/0004-versions-and-multiple-backups.md): message
  versions, newest-backup-wins, and import-order independence.
- [0005](docs/decisions/0005-blobs-and-derivatives.md): the blob store,
  resumable crash-safe copies, thumbnails and the derivative queue.
- [0006](docs/decisions/0006-decoder-workarounds.md): how files reach
  ImageMagick and ffmpeg (HEIF sequences, `chnl` v1), and retrying failed
  derivatives after a decoder fix.
- [0007](docs/decisions/0007-derive-queue.md): the derive queue: what is
  converted for browsers and how, resuming, disk-space guard, `--plan`.
- [0008](docs/decisions/0008-access-and-sign-in.md): plain HTTP and HTTPS
  behind a proxy, cookies, setup code, Origin check, rate limiting.
- [0009](docs/decisions/0009-store-locations.md): a setting per store
  (databases, blobs, derived, exports) and the two-archives guard.
- [0010](docs/decisions/0010-render-model.md): the view module,
  `check-render`, the demo archive and its coverage test.
- [0011](docs/decisions/0011-conversation-loading.md): the conversation
  index, the list, windows of items by position, and where the theme lives.
- [0012](docs/decisions/0012-parts-quotes-threads.md): message parts, reply
  quotes, threads, edit history, unsent parts and how each placeholder and
  empty message is drawn.
- [0013](docs/decisions/0013-balloons-and-effects.md): link previews and app
  balloons from stored payloads only, polls, links opened only when tapped,
  and effects.
- [0014](docs/decisions/0014-serving-attachments.md): the file route, derived
  files before originals, range requests, downloads that never run as pages.
- [0015](docs/decisions/0015-viewer-gallery-inspect.md): the media list,
  the full-screen viewer, the details panel and gallery, and `inspect`.
- [0016](docs/decisions/0016-animated-gifs-typed-files.md): files typed by
  their bytes, animated copies of GIFs (schema 6), hiding the list.

## Dependencies

- Pin exact versions: `=x.y.z` in `[workspace.dependencies]` and exact versions
  in `web/package.json`. Commit `Cargo.lock` and `package-lock.json`.
- Add crates to the workspace table, not to a member crate directly.
- Upgrades are deliberate, in their own PR, and run the fixture tests.
- **Render check:** after any change to `view/`, ask the user to run
  `check-render --json` on the real archive and send the counts back.
- **Count check:** after any change to the ingester (`ingest.rs`, `backup.rs`,
  `attachments.rs`, `blobs.rs`, `derive.rs`, `media/`, `archive/`, `dirs.rs`) or a crate upgrade, ask the user to re-run the count check on
  the real backup (`ingest` then `stats --json`) and compare it with
  `docs/reference/jan4-baseline.json`. Explain every difference in the PR.

## Branches and pull requests

- Never commit to `main`. Work on a feature branch (cloud agents use the
  `claude/...` or `codex/...` branch they were given), then open a PR to `main`.
- One milestone or one coherent change per PR. Keep PRs reviewable.
- The PR description lists what changed, how it was verified, and any
  deviation from the spec or roadmap.
- CI (`CI` and `Docker image` workflows) must be green before merge. Never
  skip, disable or weaken a test or guard to get green.
- Tick roadmap items in `docs/ROADMAP.md` in the PR that completes them, and
  update "Milestone in progress" above when a milestone closes.
- Commit messages: imperative subject under 72 characters, body explaining why.
