//! imessage-ap: a self-hosted archive and viewer for iMessage history.
//!
//! See `docs/ROADMAP.md` for what is built so far.

pub mod address;
pub mod archive;
pub mod attachments;
pub mod auth;
pub mod backup;
pub mod blobs;
pub mod derive;
pub mod dirs;
pub mod files;
pub mod ingest;
pub mod inspect;
pub mod media;
pub mod server;
pub mod stats;
pub mod userdb;
pub mod view;

/// Crate version, reported by `/api/health` and recorded with each import.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
