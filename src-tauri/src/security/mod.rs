mod audit_events;
mod path_access;

pub use audit_events::log_security;
pub use path_access::{safe_join_under, PathAccessGate};
pub use scribe_security::{
    client_key, get_auto_backup_password, http_content_length, redact_secrets,
    set_auto_backup_password, RateLimiter, TokenSession, CAPTURE_IDLE_STOP, CAPTURE_TOKEN_TTL,
    FILES_TOKEN_TTL, WEBSOCKET_TOKEN_TTL,
};
