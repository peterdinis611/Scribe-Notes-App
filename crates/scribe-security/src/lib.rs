//! Shared protection primitives for Scribe.
//!
//! Path confinement, OS keychain secrets, and the loopback token / rate-limit
//! helpers from `scribe-guard`. Hosts such as Tauri resolve allowed roots and
//! then call into this crate.

mod path_access;
mod secrets;

pub use path_access::{
    canonicalize_path, is_within_allowed_roots, safe_join_under, PathAccessGate,
};
pub use scribe_guard::{
    client_key, constant_time_eq, http_content_length, redact_secrets, RateLimiter, TokenSession,
    CAPTURE_IDLE_STOP, CAPTURE_TOKEN_TTL, FILES_TOKEN_TTL, RATE_LIMIT_MAX, RATE_LIMIT_WINDOW,
    WEBSOCKET_TOKEN_TTL,
};
pub use secrets::{get_auto_backup_password, set_auto_backup_password};
