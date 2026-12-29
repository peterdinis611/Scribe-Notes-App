use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use crate::storage;

pub use scribe_security::safe_join_under;

pub struct PathAccessGate {
    inner: scribe_security::PathAccessGate,
}

impl PathAccessGate {
    pub fn new() -> Self {
        Self {
            inner: scribe_security::PathAccessGate::new(),
        }
    }

    /// Grant access after a native file/folder picker (or other trusted Rust path).
    /// Do not call with untrusted strings from the webview.
    pub fn grant_from_picker(&self, path: &Path) {
        self.inner.grant_from_picker(path);
    }

    pub fn validate_read(
        &self,
        app: &AppHandle,
        conn: &Connection,
        path: &Path,
    ) -> Result<PathBuf, String> {
        let roots = allowed_roots(app, conn)?;
        self.inner.validate_in_roots(path, &roots)
    }

    pub fn validate_reveal(
        &self,
        app: &AppHandle,
        conn: &Connection,
        path: &Path,
    ) -> Result<PathBuf, String> {
        self.validate_read(app, conn, path)
    }

    pub fn validate_temp_file(path: &Path) -> Result<PathBuf, String> {
        scribe_security::PathAccessGate::validate_temp_file(path)
    }
}

fn allowed_roots(app: &AppHandle, conn: &Connection) -> Result<Vec<PathBuf>, String> {
    let mut roots = Vec::new();

    roots.push(scribe_security::canonicalize_path(&std::env::temp_dir())?);

    if let Ok(app_data) = app.path().app_data_dir() {
        if app_data.exists() {
            roots.push(scribe_security::canonicalize_path(&app_data)?);
        } else {
            roots.push(app_data);
        }
    }

    if let Ok(documents_dir) = storage::get_documents_dir(app, conn) {
        if documents_dir.exists() {
            roots.push(scribe_security::canonicalize_path(&documents_dir)?);
        } else {
            roots.push(documents_dir);
        }
    }

    Ok(roots)
}
