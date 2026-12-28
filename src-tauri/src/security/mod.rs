mod audit_events;
mod path_access;
mod secrets;

pub use audit_events::log_security;
pub use path_access::{safe_join_under, PathAccessGate};
pub use scribe_guard::{
    client_key, constant_time_eq, http_content_length, redact_secrets, RateLimiter, TokenSession,
    CAPTURE_IDLE_STOP, CAPTURE_TOKEN_TTL, FILES_TOKEN_TTL, WEBSOCKET_TOKEN_TTL,
};
pub use secrets::{get_auto_backup_password, set_auto_backup_password};
