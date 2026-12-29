# scribe-security

Shared protection for Scribe: path confinement, OS keychain secrets, and loopback tokens.

## What lives here

- `PathAccessGate` — picker grants, allowed-root checks, temp-file confinement
- `safe_join_under` — zip / archive member paths cannot escape the extract root
- Keychain helpers for the auto-backup password
- Re-exports from `scribe-guard`: bearer sessions, rate limits, secret redaction

Tauri still resolves app-specific roots (documents dir, app data) and then calls
`PathAccessGate::validate_in_roots`.
