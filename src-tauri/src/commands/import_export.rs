use crate::commands::storage::persist_document;
use crate::db::DbState;
use crate::export;
use crate::security::PathAccessGate;
use crate::storage;
use rusqlite::{params, OptionalExtension};
use scribe_core::file_antivirus::{self, AntivirusPolicy};
use scribe_core::storage_fs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use super::documents::{Document, map_document, DOCUMENT_SELECT};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportHtmlInput {
    pub html: String,
    pub plain_text: String,
    pub title: String,
    pub format: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
}

/// Native open dialog; grants the picked path. Rejects arbitrary JS path strings.
#[tauri::command]
pub fn pick_and_grant_path(
    app: AppHandle,
    gate: State<'_, PathAccessGate>,
    title: Option<String>,
    directory: Option<bool>,
) -> Result<Option<String>, String> {
    let mut dialog = app.dialog().file();
    if let Some(title) = title.as_deref() {
        dialog = dialog.set_title(title);
    }
    let picked = if directory.unwrap_or(false) {
        dialog
            .blocking_pick_folder()
            .map(|p| p.into_path().map_err(|_| "Neplatná cesta priečinka.".to_string()))
            .transpose()?
    } else {
        dialog
            .blocking_pick_file()
            .map(|p| p.into_path().map_err(|_| "Neplatná cesta súboru.".to_string()))
            .transpose()?
    };
    let Some(path) = picked else {
        return Ok(None);
    };
    gate.grant_from_picker(&path);
    crate::security::log_security(
        &app,
        "path_grant",
        "Granted path from native picker",
        Some(serde_json::json!({ "kind": "open" })),
        "ok",
    );
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// Native save dialog; grants the chosen path (and parent) for a subsequent write.
#[tauri::command]
pub fn pick_and_grant_save_path(
    app: AppHandle,
    gate: State<'_, PathAccessGate>,
    title: Option<String>,
    default_path: Option<String>,
    filters: Option<Vec<SaveDialogFilter>>,
) -> Result<Option<String>, String> {
    let mut dialog = app.dialog().file();
    if let Some(title) = title.as_deref() {
        dialog = dialog.set_title(title);
    }
    if let Some(default_path) = default_path.as_deref() {
        // Prefer basename — full paths confuse macOS save panels.
        let name = Path::new(default_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(default_path);
        dialog = dialog.set_file_name(name);
    }
    if let Some(filters) = filters.as_ref() {
        for filter in filters {
            let exts: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
            if !exts.is_empty() {
                dialog = dialog.add_filter(&filter.name, &exts);
            }
        }
    }
    let Some(path) = dialog.blocking_save_file() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|_| "Neplatná cesta na uloženie.".to_string())?;
    gate.grant_from_picker(&path);
    crate::security::log_security(
        &app,
        "path_grant",
        "Granted path from native save dialog",
        Some(serde_json::json!({ "kind": "save" })),
        "ok",
    );
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Grant paths from a native window drag-and-drop (Rust-side event). Not for arbitrary JS strings.
#[tauri::command]
pub fn grant_dropped_paths(
    gate: State<'_, PathAccessGate>,
    paths: Vec<String>,
) -> Result<(), String> {
    if paths.len() > 64 {
        return Err("Príliš veľa súborov naraz.".into());
    }
    for path in paths {
        let path = PathBuf::from(path);
        if !path.exists() {
            continue;
        }
        gate.grant_from_picker(&path);
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadTextFileResult {
    pub text: String,
    pub encoding: String,
    pub converted: bool,
}

#[tauri::command]
pub fn read_text_file(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
) -> Result<ReadTextFileResult, String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let validated = gate.validate_read(&app, &conn, &path)?;
    drop(conn);
    let decoded = export::read_text_file_decoded(&validated)?;
    Ok(ReadTextFileResult {
        text: decoded.text,
        encoding: decoded.encoding,
        converted: decoded.converted,
    })
}

#[tauri::command]
pub fn read_binary_file(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
) -> Result<Vec<u8>, String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let validated = gate.validate_read(&app, &conn, &path)?;
    drop(conn);
    std::fs::read(&validated).map_err(|e| format!("Nepodarilo sa prečítať súbor: {e}"))
}

#[tauri::command]
pub fn write_text_file(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
    contents: String,
) -> Result<(), String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let validated = gate.validate_read(&app, &conn, &path)?;
    drop(conn);
    if let Some(parent) = validated.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Nepodarilo sa vytvoriť priečinok: {e}"))?;
    }
    std::fs::write(&validated, contents)
        .map_err(|e| format!("Nepodarilo sa zapísať súbor: {e}"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickAndImportResult {
    pub imported: Vec<Document>,
    pub failed: Vec<PickAndImportFailure>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickAndImportFailure {
    pub path: String,
    pub error: String,
}

/// Multi-file picker + import. Returns `None` when the user cancels.
#[tauri::command]
pub fn pick_and_import_file(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<Option<PickAndImportResult>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Importovať dokumenty")
        .add_filter(
            "Podporované dokumenty",
            &[
                "scribe",
                "pages",
                "numbers",
                "key",
                "md",
                "markdown",
                "txt",
                "docx",
                "rtf",
                "doc",
                "xlsx",
                "xlsm",
                "csv",
                "tsv",
                "xls",
                "odt",
                "ods",
                "html",
                "htm",
                "epub",
                "pptx",
                "opml",
                "json",
                "jsonc",
                "jsonl",
                "rs",
                "py",
                "ts",
                "tsx",
                "js",
                "jsx",
                "go",
                "java",
                "kt",
                "swift",
                "c",
                "h",
                "cpp",
                "cc",
                "cs",
                "rb",
                "php",
                "lua",
                "r",
                "sql",
                "toml",
                "yaml",
                "yml",
                "xml",
                "xsd",
                "xsl",
                "xslt",
                "rss",
                "atom",
                "plist",
                "css",
                "scss",
                "sh",
                "bash",
                "zsh",
                "ps1",
                "dockerfile",
                "makefile",
                "graphql",
                "proto",
                "vue",
                "svelte",
                "dart",
                "scala",
                "ex",
                "exs",
                "hs",
                "clj",
                "zig",
                "nim",
                "nix",
                "tf",
                "sol",
                "diff",
                "patch",
                "pdf",
                "org",
                "rst",
                "adoc",
                "asciidoc",
                "fountain",
                "wiki",
                "mediawiki",
                "ics",
                "ical",
                "eml",
            ],
        )
        .blocking_pick_files();

    let Some(paths) = picked else {
        return Ok(None);
    };
    if paths.is_empty() {
        return Ok(None);
    }

    let mut imported = Vec::new();
    let mut failed = Vec::new();
    for path in paths {
        let path = path
            .into_path()
            .map_err(|_| "Neplatná cesta zo súborového dialógu.".to_string())?;
        gate.grant_from_picker(&path);
        match import_file_at_path(&app, &state, &gate, &path, antivirus_policy.as_ref(), None) {
            Ok(doc) => imported.push(doc),
            Err(error) => failed.push(PickAndImportFailure {
                path: path.to_string_lossy().to_string(),
                error,
            }),
        }
    }

    Ok(Some(PickAndImportResult { imported, failed }))
}

/// Folder picker → walk supported files → import each (same converters as multi-file pick).
/// Mirrors the on-disk folder tree into Scribe folders under a root named after the pick.
///
/// Runs off the UI thread: blocking dialog + walk + AV tree scan + per-file import.
#[tauri::command]
pub async fn pick_and_import_folder(
    app: AppHandle,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<Option<PickAndImportResult>, String> {
    let dialog_app = app.clone();
    let folder = tauri::async_runtime::spawn_blocking(move || {
        let picked = dialog_app
            .dialog()
            .file()
            .set_title("Importovať priečinok")
            .blocking_pick_folder();
        match picked {
            None => Ok::<Option<PathBuf>, String>(None),
            Some(path) => path
                .into_path()
                .map(Some)
                .map_err(|_| "Neplatná cesta priečinka zo súborového dialógu.".to_string()),
        }
    })
    .await
    .map_err(|e| format!("Folder picker worker zlyhal: {e}"))??;

    let Some(folder) = folder else {
        return Ok(None);
    };

    let work_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        run_folder_import(&work_app, &folder, antivirus_policy)
    })
    .await
    .map_err(|e| format!("Folder import worker zlyhal: {e}"))?
}

fn run_folder_import(
    app: &AppHandle,
    folder: &Path,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<Option<PickAndImportResult>, String> {
    let state = app.state::<DbState>();
    let gate = app.state::<PathAccessGate>();
    gate.grant_from_picker(folder);

    let files = scribe_core::collect_importable_files(
        folder,
        scribe_core::CollectImportFilesOpts {
            include_apple_packages: true,
            ..Default::default()
        },
    )?;
    if files.is_empty() {
        return Ok(Some(PickAndImportResult {
            imported: Vec::new(),
            failed: vec![PickAndImportFailure {
                path: folder.to_string_lossy().into_owned(),
                error: "V priečinku nie sú žiadne podporované súbory na import.".into(),
            }],
        }));
    }

    let base_policy = antivirus_policy.unwrap_or_else(AntivirusPolicy::default);
    // One recursive ClamAV pass for the whole tree, then skip per-file scans.
    let mut per_file_policy = base_policy.clone();
    if base_policy.enabled && base_policy.scan_on_import {
        let docs = {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            storage::get_documents_dir(app, &conn)?
        };
        let files_root = storage_fs::ensure_files_root(&docs).ok();
        file_antivirus::gate_import_tree(folder, &base_policy, files_root.as_deref())?;
        per_file_policy.scan_on_import = false;
    }

    let root_name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Import")
        .to_string();

    let mut folder_cache: std::collections::HashMap<PathBuf, String> =
        std::collections::HashMap::new();
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let root_id = crate::commands::folders::find_or_create_folder(&conn, &root_name, None)?;
        folder_cache.insert(PathBuf::new(), root_id);
    }

    let mut imported = Vec::new();
    let mut failed = Vec::new();
    for path in files {
        gate.grant_from_picker(&path);
        let folder_id = match ensure_import_folder_id(&state, folder, &path, &mut folder_cache) {
            Ok(id) => Some(id),
            Err(error) => {
                failed.push(PickAndImportFailure {
                    path: path.to_string_lossy().to_string(),
                    error,
                });
                continue;
            }
        };
        match import_file_at_path(
            app,
            &state,
            &gate,
            &path,
            Some(&per_file_policy),
            folder_id.as_deref(),
        ) {
            Ok(doc) => imported.push(doc),
            Err(error) => failed.push(PickAndImportFailure {
                path: path.to_string_lossy().to_string(),
                error,
            }),
        }
    }

    Ok(Some(PickAndImportResult { imported, failed }))
}

/// Resolve (and cache) the Scribe folder id for `file`'s parent relative to `root`.
fn ensure_import_folder_id(
    state: &DbState,
    root: &Path,
    file: &Path,
    cache: &mut std::collections::HashMap<PathBuf, String>,
) -> Result<String, String> {
    let rel_parent = file
        .strip_prefix(root)
        .map_err(|_| format!("Súbor mimo vybraného priečinka: {}", file.display()))?
        .parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_default();

    if let Some(id) = cache.get(&rel_parent) {
        return Ok(id.clone());
    }

    let mut current = PathBuf::new();
    let mut parent_id = cache
        .get(&PathBuf::new())
        .cloned()
        .ok_or_else(|| "Chýba koreňový priečinok importu.".to_string())?;

    for segment in rel_parent.components() {
        let std::path::Component::Normal(os) = segment else {
            continue;
        };
        let name = os.to_string_lossy();
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        current.push(trimmed);
        if let Some(id) = cache.get(&current) {
            parent_id = id.clone();
            continue;
        }
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let id = crate::commands::folders::find_or_create_folder(&conn, trimmed, Some(&parent_id))?;
        cache.insert(current.clone(), id.clone());
        parent_id = id;
    }

    Ok(parent_id)
}

/// Expand dropped paths: directories become all importable files underneath (files stay as-is).
#[tauri::command]
pub fn expand_import_paths(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for raw in paths {
        let path = PathBuf::from(raw.trim());
        if path.as_os_str().is_empty() {
            continue;
        }
        // Drag-drop / picker paths: grant first so validate_read accepts them.
        gate.grant_from_picker(&path);
        let validated = gate.validate_read(&app, &conn, &path)?;

        let collected = if validated.is_dir() {
            scribe_core::collect_importable_files(
                &validated,
                scribe_core::CollectImportFilesOpts {
                    include_apple_packages: true,
                    ..Default::default()
                },
            )?
        } else {
            vec![validated]
        };

        for file in collected {
            let key = file.to_string_lossy().into_owned();
            if seen.insert(key.clone()) {
                gate.grant_from_picker(&file);
                out.push(key);
            }
        }
    }

    Ok(out)
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PagesImportPrepared {
    Docx { path: String },
    Html { html: String },
    Text { text: String },
}

#[tauri::command]
pub fn prepare_pages_import(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
) -> Result<PagesImportPrepared, String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    gate.validate_read(&app, &conn, &path)?;
    drop(conn);

    if export::pages_app_installed() {
        if let Ok(docx_path) = export::export_pages_to_docx(&path) {
            return Ok(PagesImportPrepared::Docx {
                path: docx_path.to_string_lossy().to_string(),
            });
        }
    }

    if let Ok(html) = export::extract_pages_html(&path) {
        if !html.trim().is_empty() {
            return Ok(PagesImportPrepared::Html { html });
        }
    }

    let text = export::extract_pages_text(&path)?;
    Ok(PagesImportPrepared::Text { text })
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NumbersImportPrepared {
    Xlsx { path: String },
    Text { text: String },
}

#[tauri::command]
pub fn prepare_numbers_import(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
) -> Result<NumbersImportPrepared, String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    gate.validate_read(&app, &conn, &path)?;
    drop(conn);

    if export::numbers_app_installed() {
        if let Ok(xlsx_path) = export::export_numbers_to_xlsx(&path) {
            return Ok(NumbersImportPrepared::Xlsx {
                path: xlsx_path.to_string_lossy().to_string(),
            });
        }
    }

    let text = export::extract_numbers_text(&path)?;
    Ok(NumbersImportPrepared::Text { text })
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeynoteImportPrepared {
    Pptx { path: String },
    Text { text: String },
}

#[tauri::command]
pub fn prepare_keynote_import(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
) -> Result<KeynoteImportPrepared, String> {
    let path = PathBuf::from(path);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    gate.validate_read(&app, &conn, &path)?;
    drop(conn);

    if export::keynote_app_installed() {
        if let Ok(pptx_path) = export::export_keynote_to_pptx(&path) {
            return Ok(KeynoteImportPrepared::Pptx {
                path: pptx_path.to_string_lossy().to_string(),
            });
        }
    }

    let text = export::extract_keynote_text(&path)?;
    Ok(KeynoteImportPrepared::Text { text })
}

#[tauri::command]
pub fn cleanup_temp_import_file(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    let validated = PathAccessGate::validate_temp_file(&path)?;

    if validated.is_file() {
        std::fs::remove_file(validated).map_err(|e| e.to_string())?;
    }

    Ok(())
}

const MAX_INSERT_TEXT_BYTES: u64 = 12 * 1024 * 1024;
const MAX_INSERT_OFFICE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_INSERT_SOURCE_BYTES: u64 = 2 * 1024 * 1024;
const INSERT_TEXT_CHAR_LIMIT: usize = 800_000;
const INSERT_CSV_ROW_LIMIT: usize = 400;
const INSERT_UNSUPPORTED: &str =
    "Podporované súbory na vloženie: text, Markdown, tabuľky, JSON/YAML/TOML, HTML/ODT/RTF a zdrojový kód.";

const INSERT_PICKER_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "csv", "tsv", "xml", "xsd", "xsl", "xslt", "rss", "atom", "plist",
    "xlsx", "xlsm", "ods", "json", "jsonc", "jsonl", "ndjson", "yaml", "yml", "toml", "html", "htm",
    "odt", "rtf", "rs", "py", "ts", "tsx", "js", "jsx", "go", "java", "kt", "swift", "c", "h", "cpp",
    "cs", "rb", "php", "lua", "sql", "css", "scss", "sh", "svg",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedTextFile {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub content_json: String,
    pub preview: String,
    pub encoding: String,
    pub converted_encoding: bool,
    pub truncated: bool,
    pub warning: Option<String>,
    pub byte_size: u64,
}

fn insertable_text_format(path: &Path) -> Option<String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.ends_with(".scribe.json") || file_name.ends_with(".scribe") {
        return None;
    }
    if file_name == "dockerfile"
        || file_name.starts_with("dockerfile.")
        || file_name == "makefile"
        || file_name == "gnumakefile"
        || file_name == "cmakelists.txt"
    {
        return Some("code".into());
    }

    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext.is_empty() {
        return None;
    }
    if matches!(ext.as_str(), "txt") {
        return Some("txt".into());
    }
    if matches!(ext.as_str(), "md" | "markdown") {
        return Some("markdown".into());
    }
    if matches!(ext.as_str(), "csv" | "tsv") {
        return Some("csv".into());
    }
    if scribe_core::is_xml_document_extension(&ext) {
        return Some("xml".into());
    }
    if matches!(ext.as_str(), "xlsx" | "xlsm") {
        return Some("xlsx".into());
    }
    if ext == "ods" {
        return Some("ods".into());
    }
    if matches!(ext.as_str(), "json" | "jsonc") {
        return Some("json".into());
    }
    if matches!(ext.as_str(), "jsonl" | "ndjson") {
        return Some("jsonl".into());
    }
    if matches!(ext.as_str(), "yaml" | "yml") {
        return Some("yaml".into());
    }
    if ext == "toml" {
        return Some("toml".into());
    }
    if matches!(ext.as_str(), "html" | "htm") {
        return Some("html".into());
    }
    if ext == "odt" {
        return Some("odt".into());
    }
    if ext == "rtf" {
        return Some("rtf".into());
    }
    if scribe_core::is_source_extension(&ext) {
        return Some("code".into());
    }
    None
}

fn insert_size_limit(format: &str) -> u64 {
    match format {
        "xlsx" | "ods" | "odt" => MAX_INSERT_OFFICE_BYTES,
        "code" => MAX_INSERT_SOURCE_BYTES,
        _ => MAX_INSERT_TEXT_BYTES,
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn too_large_error(path: &Path, size: u64, limit: u64) -> String {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("súbor");
    format!(
        "{name} má {}. Limit na vloženie do stránky je {}.",
        format_bytes(size),
        format_bytes(limit)
    )
}

fn preview_from_tiptap(content_json: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(content_json) else {
        return String::new();
    };
    let mut parts = Vec::new();
    collect_preview_text(&value, &mut parts);
    let joined = parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() > 700 {
        joined.chars().take(700).collect::<String>() + "…"
    } else {
        joined
    }
}

fn collect_preview_text(node: &serde_json::Value, parts: &mut Vec<String>) {
    if let Some(text) = node.get("text").and_then(|value| value.as_str()) {
        if !text.trim().is_empty() {
            parts.push(text.trim().to_string());
        }
    }
    if let Some(children) = node.get("content").and_then(|value| value.as_array()) {
        for child in children {
            collect_preview_text(child, parts);
            if parts.len() > 80 {
                break;
            }
        }
    }
}

fn decoded_text(bytes: &[u8]) -> scribe_core::DecodedText {
    scribe_core::decode_bytes_detailed(bytes)
}

fn clip_chars(text: &str, max_chars: usize) -> &str {
    if text.chars().count() <= max_chars {
        return text;
    }
    let end = text
        .char_indices()
        .nth(max_chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    &text[..end]
}

fn convert_insertable_text_bytes(path: &Path, bytes: &[u8]) -> Result<ConvertedTextFile, String> {
    let format = insertable_text_format(path).ok_or_else(|| INSERT_UNSUPPORTED.to_string())?;
    let limit = insert_size_limit(&format);
    if bytes.len() as u64 > limit {
        return Err(too_large_error(path, bytes.len() as u64, limit));
    }

    let mut encoding = "utf-8".to_string();
    let mut converted_encoding = false;
    let mut truncated = false;
    let mut warnings: Vec<String> = Vec::new();

    let content_json = match format.as_str() {
        "txt" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            if decoded.text.chars().count() > INSERT_TEXT_CHAR_LIMIT {
                truncated = true;
                warnings.push("Text bol skrátený pred vložením.".into());
                export::text_to_tiptap_json(clip_chars(&decoded.text, INSERT_TEXT_CHAR_LIMIT))
            } else {
                export::text_to_tiptap_json(&decoded.text)
            }
        }
        "markdown" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            if decoded.text.chars().count() > INSERT_TEXT_CHAR_LIMIT {
                truncated = true;
                warnings.push("Markdown bol skrátený na 800 000 znakov.".into());
            }
            scribe_core::markdown_to_tiptap(&decoded.text)
        }
        "csv" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            let rows = decoded
                .text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
            if rows > INSERT_CSV_ROW_LIMIT {
                truncated = true;
                warnings.push(format!(
                    "CSV má {rows} riadkov — vložených bude prvých {INSERT_CSV_ROW_LIMIT}."
                ));
            }
            scribe_core::csv_bytes_to_tiptap(bytes)?
        }
        "xml" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            if decoded.text.chars().count() > INSERT_TEXT_CHAR_LIMIT {
                truncated = true;
                warnings.push("XML bolo skrátené na 800 000 znakov.".into());
            }
            scribe_core::xml_bytes_to_tiptap(bytes)?
        }
        "xlsx" => scribe_core::xlsx_bytes_to_tiptap(bytes)?,
        "ods" => scribe_core::ods_bytes_to_tiptap(bytes)?,
        "json" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            scribe_core::json_text_to_outline_tiptap(&decoded.text)
        }
        "jsonl" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            scribe_core::jsonl_text_to_outline_tiptap(&decoded.text)
        }
        "yaml" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            scribe_core::yaml_text_to_outline_tiptap(&decoded.text)
        }
        "toml" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            scribe_core::toml_text_to_outline_tiptap(&decoded.text)
        }
        "html" => scribe_core::html_bytes_to_tiptap(bytes)?,
        "odt" => scribe_core::odt_bytes_to_tiptap(bytes)?,
        "rtf" => scribe_core::rtf_bytes_to_tiptap(bytes)?,
        "code" => {
            let decoded = decoded_text(bytes);
            encoding = decoded.encoding;
            converted_encoding = decoded.converted;
            scribe_core::source_path_to_tiptap(&path.to_string_lossy(), bytes)?
                .ok_or_else(|| "Nepodporovaný programovací formát".to_string())?
        }
        _ => return Err(INSERT_UNSUPPORTED.into()),
    };

    if converted_encoding {
        warnings.push(format!("Text bol skonvertovaný z {encoding}."));
    }

    Ok(ConvertedTextFile {
        path: path.to_string_lossy().into_owned(),
        file_name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file")
            .to_string(),
        format,
        preview: preview_from_tiptap(&content_json),
        encoding,
        converted_encoding,
        truncated,
        warning: if warnings.is_empty() {
            None
        } else {
            Some(warnings.join(" "))
        },
        byte_size: bytes.len() as u64,
        content_json,
    })
}

fn convert_insertable_text_path(
    app: &AppHandle,
    state: &DbState,
    gate: &PathAccessGate,
    path: &Path,
    antivirus_policy: Option<&AntivirusPolicy>,
) -> Result<ConvertedTextFile, String> {
    let Some(format) = insertable_text_format(path) else {
        return Err(INSERT_UNSUPPORTED.into());
    };
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let validated = gate.validate_read(app, &conn, path)?;
    let docs = storage::get_documents_dir(app, &conn)?;
    drop(conn);

    let policy = antivirus_policy
        .cloned()
        .unwrap_or_else(AntivirusPolicy::default);
    if policy.enabled && policy.scan_on_import {
        let files_root = storage_fs::ensure_files_root(&docs).ok();
        file_antivirus::gate_import_path(&validated, &policy, files_root.as_deref())?;
    }

    let meta = std::fs::metadata(&validated).map_err(|e| e.to_string())?;
    let limit = insert_size_limit(&format);
    if meta.len() > limit {
        return Err(too_large_error(&validated, meta.len(), limit));
    }
    let bytes = std::fs::read(&validated).map_err(|e| format!("Nepodarilo sa prečítať súbor: {e}"))?;
    convert_insertable_text_bytes(&validated, &bytes)
}

/// Convert a granted insertable path into TipTap JSON for in-page insert.
#[tauri::command]
pub fn convert_text_file_to_tiptap(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<ConvertedTextFile, String> {
    let path = PathBuf::from(path);
    if path.exists() {
        gate.grant_from_picker(&path);
    }
    convert_insertable_text_path(
        &app,
        &state,
        &gate,
        &path,
        antivirus_policy.as_ref(),
    )
}

/// Native picker → convert insertable files for insertion into the open page.
#[tauri::command]
pub fn pick_and_convert_text_files(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<Option<Vec<ConvertedTextFile>>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Vložiť súbor do stránky")
        .add_filter("Súbory na vloženie", INSERT_PICKER_EXTENSIONS)
        .blocking_pick_files();
    let Some(paths) = picked else {
        return Ok(None);
    };
    if paths.is_empty() {
        return Ok(None);
    }

    let mut converted = Vec::new();
    let mut failed = Vec::new();
    for path in paths {
        let path = path
            .into_path()
            .map_err(|_| "Neplatná cesta zo súborového dialógu.".to_string())?;
        gate.grant_from_picker(&path);
        match convert_insertable_text_path(
            &app,
            &state,
            &gate,
            &path,
            antivirus_policy.as_ref(),
        ) {
            Ok(file) => converted.push(file),
            Err(error) => failed.push(error),
        }
    }
    if converted.is_empty() {
        return Err(if failed.is_empty() {
            INSERT_UNSUPPORTED.to_string()
        } else {
            failed.join("\n")
        });
    }
    Ok(Some(converted))
}

#[tauri::command]
pub fn import_file(
    app: AppHandle,
    state: State<'_, DbState>,
    gate: State<'_, PathAccessGate>,
    path: String,
    antivirus_policy: Option<AntivirusPolicy>,
) -> Result<Document, String> {
    let path = Path::new(&path);
    import_file_at_path(&app, &state, &gate, path, antivirus_policy.as_ref(), None)
}

fn import_file_at_path(
    app: &AppHandle,
    state: &DbState,
    gate: &PathAccessGate,
    path: &Path,
    antivirus_policy: Option<&AntivirusPolicy>,
    folder_id: Option<&str>,
) -> Result<Document, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let validated = gate.validate_read(app, &conn, path)?;
    let docs = storage::get_documents_dir(app, &conn)?;
    drop(conn);

    // Always enforce policy in Rust. `None` uses secure defaults (scan on import) so
    // a forgotten FE argument cannot skip the gate. Callers that already scanned
    // should pass an explicit policy with `scan_on_import: false` / `enabled: false`.
    let policy = antivirus_policy
        .cloned()
        .unwrap_or_else(AntivirusPolicy::default);
    if policy.enabled && policy.scan_on_import {
        let files_root = storage_fs::ensure_files_root(&docs).ok();
        file_antivirus::gate_import_path(&validated, &policy, files_root.as_deref())?;
    }

    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp();

    let (id, title, content_json, created_at) = match detect_import_format(&validated)? {
        ImportFormat::Scribe => {
            let disk = storage::read_scribe_file(&validated)?;
            let created_at = if disk.created_at > 0 {
                disk.created_at
            } else {
                now
            };
            (
                disk.id,
                disk.title,
                disk.content_json,
                created_at,
            )
        }
        ImportFormat::Pages => {
            let text = export::extract_pages_text(&validated)?;
            let title = import_title_from_path(&validated, "Import z Pages");
            (
                Uuid::new_v4().to_string(),
                title,
                export::text_to_tiptap_json(&text),
                now,
            )
        }
        ImportFormat::Numbers => {
            let title = import_title_from_path(&validated, "Import z Numbers");
            let content_json = if export::numbers_app_installed() {
                match export::export_numbers_to_xlsx(&validated) {
                    Ok(xlsx_path) => {
                        let bytes = std::fs::read(&xlsx_path).map_err(|e| e.to_string())?;
                        let _ = std::fs::remove_file(&xlsx_path);
                        scribe_core::xlsx_bytes_to_tiptap(&bytes)?
                    }
                    Err(_) => {
                        export::text_to_tiptap_json(&export::extract_numbers_text(&validated)?)
                    }
                }
            } else {
                export::text_to_tiptap_json(&export::extract_numbers_text(&validated)?)
            };
            (Uuid::new_v4().to_string(), title, content_json, now)
        }
        ImportFormat::Keynote => {
            let title = import_title_from_path(&validated, "Import z Keynote");
            let content_json = if export::keynote_app_installed() {
                match export::export_keynote_to_pptx(&validated) {
                    Ok(pptx_path) => {
                        let bytes = std::fs::read(&pptx_path).map_err(|e| e.to_string())?;
                        let _ = std::fs::remove_file(&pptx_path);
                        scribe_core::pptx_bytes_to_tiptap(&bytes)?
                    }
                    Err(_) => {
                        export::text_to_tiptap_json(&export::extract_keynote_text(&validated)?)
                    }
                }
            } else {
                export::text_to_tiptap_json(&export::extract_keynote_text(&validated)?)
            };
            (Uuid::new_v4().to_string(), title, content_json, now)
        }
        ImportFormat::Text => {
            let text = export::import_text_from_file(&validated)?;
            let title = import_title_from_path(&validated, "Importovaný dokument");
            (
                Uuid::new_v4().to_string(),
                title,
                export::text_to_tiptap_json(&text),
                now,
            )
        }
        ImportFormat::Markdown => {
            let text = export::import_text_from_file(&validated)?;
            let title = import_title_from_path(&validated, "Importovaný dokument");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::markdown_to_tiptap(&text),
                now,
            )
        }
        ImportFormat::Docx | ImportFormat::Doc => {
            let title = import_title_from_path(&validated, "Importovaný dokument");
            let id = Uuid::new_v4().to_string();
            let content_json = import_word_content(&validated, &docs, &id)?;
            (id, title, content_json, now)
        }
        ImportFormat::Xlsx => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný zošit");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::xlsx_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Csv => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaná tabuľka");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::csv_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Odt => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný dokument");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::odt_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Ods => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný zošit");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::ods_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Html => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaná stránka");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::html_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Rtf => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný dokument");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::rtf_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Epub => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaná kniha");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::epub_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Pptx => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaná prezentácia");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::pptx_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Opml => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaná osnova");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::opml_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Json => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný JSON");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::json_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::SourceCode => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Importovaný kód");
            let path_str = validated.to_string_lossy();
            let content_json = scribe_core::source_path_to_tiptap(&path_str, &bytes)?
                .ok_or_else(|| "Nepodporovaný programovací formát".to_string())?;
            (Uuid::new_v4().to_string(), title, content_json, now)
        }
        ImportFormat::Markup => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let ext = validated
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("org");
            let title = import_title_from_path(&validated, "Importovaný dokument");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::markup_bytes_to_tiptap(ext, &bytes)?,
                now,
            )
        }
        ImportFormat::Xml => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Import z XML");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::xml_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
        ImportFormat::Pdf => {
            let bytes = std::fs::read(&validated).map_err(|e| e.to_string())?;
            let title = import_title_from_path(&validated, "Import z PDF");
            (
                Uuid::new_v4().to_string(),
                title,
                scribe_core::pdf_bytes_to_tiptap(&bytes)?,
                now,
            )
        }
    };

    let existing: Option<String> = conn
        .query_row("SELECT id FROM documents WHERE id = ?1", params![id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| e.to_string())?;

    let library_id = crate::libraries::active_library_id(&conn);
    let folder_id = folder_id.map(|value| value.to_string());

    if existing.is_some() {
        conn.execute(
            "UPDATE documents SET title = ?1, content_json = ?2, updated_at = ?3 WHERE id = ?4",
            params![title, content_json, now, id],
        )
        .map_err(|e| e.to_string())?;
    } else {
        conn.execute(
            "INSERT INTO documents \
             (id, title, content_json, folder_id, file_path, created_at, updated_at, library_id) \
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7)",
            params![id, title, content_json, folder_id, created_at, now, library_id],
        )
        .map_err(|e| e.to_string())?;
    }

    let file_path = persist_document(app, &conn, &id, &title, &content_json, created_at, now)?;

    crate::db::sync_document_fts(&conn, &id, &title, &content_json)?;

    Ok(Document {
        id,
        title,
        content_json,
        folder_id,
        file_path: Some(file_path),
        created_at,
        updated_at: now,
        vault_verifier: None,
        tags: Vec::new(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportFormat {
    Scribe,
    Pages,
    Numbers,
    Keynote,
    Text,
    Markdown,
    Docx,
    Doc,
    Xlsx,
    Csv,
    Odt,
    Ods,
    Html,
    Rtf,
    Epub,
    Pptx,
    Opml,
    Json,
    SourceCode,
    Markup,
    Xml,
    Pdf,
}

fn import_word_content(path: &Path, documents_dir: &Path, document_id: &str) -> Result<String, String> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (bytes, temp_docx) = if extension == "doc" {
        match export::convert_word_to_docx(path) {
            Ok(temp) => {
                let bytes = std::fs::read(&temp).map_err(|e| e.to_string())?;
                (bytes, Some(temp))
            }
            Err(_) => {
                let text = export::import_text_from_file(path)?;
                return Ok(export::text_to_tiptap_json(&text));
            }
        }
    } else {
        (std::fs::read(path).map_err(|e| e.to_string())?, None)
    };

    let result = match scribe_core::import_docx(&bytes) {
        Ok(imported) => scribe_core::materialize_docx_images(documents_dir, document_id, imported),
        Err(error) => {
            if scribe_core::looks_like_ole(&bytes) {
                export::import_text_from_file(path).map(|text| export::text_to_tiptap_json(&text))
            } else {
                Err(error)
            }
        }
    };

    if let Some(temp) = temp_docx {
        let _ = std::fs::remove_file(temp);
    }
    result
}

fn import_title_from_path(path: &Path, fallback: &str) -> String {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback);

    let without_ext = if file_name.to_ascii_lowercase().ends_with(".scribe.json") {
        file_name.trim_end_matches(".scribe.json")
    } else {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(file_name)
    };

    let trimmed = without_ext.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn detect_import_format(path: &Path) -> Result<ImportFormat, String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if file_name.ends_with(".scribe.json") {
        return Ok(ImportFormat::Scribe);
    }

    if file_name.ends_with(".pages") {
        return Ok(ImportFormat::Pages);
    }
    if file_name.ends_with(".numbers") {
        return Ok(ImportFormat::Numbers);
    }
    if file_name.ends_with(".key") {
        return Ok(ImportFormat::Keynote);
    }

    // Extensionless / special build files.
    if file_name == "dockerfile"
        || file_name.starts_with("dockerfile.")
        || file_name == "makefile"
        || file_name == "gnumakefile"
        || file_name == "cmakelists.txt"
    {
        return Ok(ImportFormat::SourceCode);
    }

    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match extension.as_str() {
        "scribe" => Ok(ImportFormat::Scribe),
        "pages" => Ok(ImportFormat::Pages),
        "numbers" => Ok(ImportFormat::Numbers),
        "key" => Ok(ImportFormat::Keynote),
        "docx" => Ok(ImportFormat::Docx),
        "doc" => Ok(ImportFormat::Doc),
        "xlsx" | "xlsm" => Ok(ImportFormat::Xlsx),
        "csv" | "tsv" => Ok(ImportFormat::Csv),
        "odt" => Ok(ImportFormat::Odt),
        "ods" => Ok(ImportFormat::Ods),
        "html" | "htm" => Ok(ImportFormat::Html),
        "rtf" => Ok(ImportFormat::Rtf),
        "epub" => Ok(ImportFormat::Epub),
        "pptx" => Ok(ImportFormat::Pptx),
        "opml" => Ok(ImportFormat::Opml),
        // Structured Scribe JSON when shape matches; otherwise code block.
        "json" => Ok(ImportFormat::Json),
        "md" | "markdown" => Ok(ImportFormat::Markdown),
        "txt" => Ok(ImportFormat::Text),
        "pdf" => Ok(ImportFormat::Pdf),
        ext if scribe_core::is_xml_document_extension(ext) => Ok(ImportFormat::Xml),
        ext if scribe_core::is_markup_extension(ext) => Ok(ImportFormat::Markup),
        ext if scribe_core::is_source_extension(ext) => Ok(ImportFormat::SourceCode),
        _ => Err(
            "Podporované formáty: dokumenty (docx, odt, md, pdf, org, xml, …), tabuľky (xlsx, ods, csv), \
             EPUB/PPTX/OPML/JSON/ICS/EML a zdrojový kód (rs, ts, py, go, …)"
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_import_format_supports_common_extensions() {
        assert_eq!(
            detect_import_format(Path::new("/tmp/note.scribe")).unwrap(),
            ImportFormat::Scribe
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/legacy.scribe.json")).unwrap(),
            ImportFormat::Scribe
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/report.pages")).unwrap(),
            ImportFormat::Pages
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/My Doc.pages/")).unwrap(),
            ImportFormat::Pages
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/budget.numbers")).unwrap(),
            ImportFormat::Numbers
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/Talk.key")).unwrap(),
            ImportFormat::Keynote
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/readme.md")).unwrap(),
            ImportFormat::Markdown
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/notes.docx")).unwrap(),
            ImportFormat::Docx
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/legacy.doc")).unwrap(),
            ImportFormat::Doc
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/budget.xlsx")).unwrap(),
            ImportFormat::Xlsx
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/people.csv")).unwrap(),
            ImportFormat::Csv
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/people.tsv")).unwrap(),
            ImportFormat::Csv
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/notes.pdf")).unwrap(),
            ImportFormat::Pdf
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/todo.org")).unwrap(),
            ImportFormat::Markup
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/calendar.ics")).unwrap(),
            ImportFormat::Markup
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/mail.eml")).unwrap(),
            ImportFormat::Markup
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/note.odt")).unwrap(),
            ImportFormat::Odt
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/sheet.ods")).unwrap(),
            ImportFormat::Ods
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/page.html")).unwrap(),
            ImportFormat::Html
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/memo.rtf")).unwrap(),
            ImportFormat::Rtf
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/book.epub")).unwrap(),
            ImportFormat::Epub
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/deck.pptx")).unwrap(),
            ImportFormat::Pptx
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/outline.opml")).unwrap(),
            ImportFormat::Opml
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/note.json")).unwrap(),
            ImportFormat::Json
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/main.rs")).unwrap(),
            ImportFormat::SourceCode
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/app.tsx")).unwrap(),
            ImportFormat::SourceCode
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/Dockerfile")).unwrap(),
            ImportFormat::SourceCode
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/config.xml")).unwrap(),
            ImportFormat::Xml
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/feed.rss")).unwrap(),
            ImportFormat::Xml
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/Info.plist")).unwrap(),
            ImportFormat::Xml
        );
        assert_eq!(
            detect_import_format(Path::new("/tmp/icon.svg")).unwrap(),
            ImportFormat::SourceCode
        );
        assert!(detect_import_format(Path::new("/tmp/image.png")).is_err());
    }

    #[test]
    fn convert_insertable_txt_csv_xml() {
        let txt = convert_insertable_text_bytes(Path::new("/tmp/notes.txt"), b"Hello\n\nWorld").unwrap();
        assert_eq!(txt.format, "txt");
        assert!(txt.content_json.contains("Hello"));
        assert!(txt.preview.contains("Hello"));

        let csv = convert_insertable_text_bytes(Path::new("/tmp/table.csv"), b"a,b\n1,2\n").unwrap();
        assert_eq!(csv.format, "csv");
        assert!(csv.content_json.contains("table"));

        let xml = convert_insertable_text_bytes(
            Path::new("/tmp/feed.xml"),
            b"<root><item>Hi</item></root>",
        )
        .unwrap();
        assert_eq!(xml.format, "xml");
        assert!(xml.content_json.contains("Hi") || xml.content_json.contains("item"));

        assert!(convert_insertable_text_bytes(Path::new("/tmp/photo.png"), b"x").is_err());
        assert!(insertable_text_format(Path::new("/tmp/note.scribe.json")).is_none());
        assert!(insertable_text_format(Path::new("/tmp/note.scribe")).is_none());
        let blocked = convert_insertable_text_bytes(
            Path::new("/tmp/bad.xml"),
            b"<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><root>&xxe;</root>",
        )
        .unwrap();
        assert!(blocked.content_json.contains("codeBlock"));
        assert!(!blocked.content_json.contains("root:"));
    }

    #[test]
    fn convert_insertable_markdown_json_yaml_and_code() {
        let md = convert_insertable_text_bytes(Path::new("/tmp/readme.md"), b"# Title\n\nBody").unwrap();
        assert_eq!(md.format, "markdown");
        assert!(md.content_json.contains("Title"));

        let json = convert_insertable_text_bytes(
            Path::new("/tmp/config.json"),
            br#"{"name":"scribe","port":8787}"#,
        )
        .unwrap();
        assert_eq!(json.format, "json");
        assert!(json.content_json.contains("scribe"));
        assert!(!json.content_json.contains("codeBlock"));

        let yaml = convert_insertable_text_bytes(Path::new("/tmp/app.yaml"), b"name: Scribe\nport: 1\n")
            .unwrap();
        assert_eq!(yaml.format, "yaml");
        assert!(yaml.content_json.contains("Scribe") || yaml.content_json.contains("name"));

        let code = convert_insertable_text_bytes(Path::new("/tmp/main.rs"), b"fn main() {}").unwrap();
        assert_eq!(code.format, "code");
        assert!(code.content_json.contains("codeBlock"));
        assert!(code.content_json.contains("fn main"));

        let html = convert_insertable_text_bytes(
            Path::new("/tmp/page.html"),
            b"<h1>Hello</h1><p>World</p>",
        )
        .unwrap();
        assert_eq!(html.format, "html");
        assert!(html.content_json.contains("Hello") || html.content_json.contains("World"));
    }

    #[test]
    fn convert_insertable_windows_1250_csv() {
        // "Mesto" with š in Windows-1250 is 0x9A.
        let bytes = b"Meno,Mesto\nZofia,Ko\x9aice\n";
        let csv = convert_insertable_text_bytes(Path::new("/tmp/mesta.csv"), bytes).unwrap();
        assert!(
            csv.content_json.contains("Košice"),
            "{}",
            csv.content_json
        );
        assert!(csv.converted_encoding);
        assert!(csv.warning.as_deref().unwrap_or("").contains("skonvertovaný"));
    }

    #[test]
    fn import_title_from_path_strips_extension() {
        assert_eq!(
            import_title_from_path(Path::new("/tmp/Môj dokument.docx"), "fallback"),
            "Môj dokument"
        );
        assert_eq!(
            import_title_from_path(Path::new("/tmp/legacy.scribe.json"), "fallback"),
            "legacy"
        );
    }
}

#[tauri::command]
pub async fn export_document(
    app: AppHandle,
    state: State<'_, DbState>,
    input: ExportHtmlInput,
) -> Result<Option<ExportResult>, String> {
    let format = input.format.to_lowercase();
    if format != "docx"
        && format != "txt"
        && format != "pages"
        && format != "md"
        && format != "markdown"
        && format != "html"
        && format != "html-zip"
        && format != "epub"
    {
        return Err("Podporované exporty: docx, txt, pages, md, html, html-zip, epub".to_string());
    }

    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let dir = storage::get_documents_dir(&app, &conn)?;
    drop(conn);

    let ext = match format.as_str() {
        "html-zip" => "zip",
        "markdown" => "md",
        other => other,
    };
    let default_path = export::default_export_path(&dir, &input.title, ext);

    let picked = app
        .dialog()
        .file()
        .set_title(format!("Exportovať ako {}", format.to_uppercase()))
        .set_file_name(default_path.file_name().unwrap().to_string_lossy().as_ref())
        .blocking_save_file();

    let Some(path) = picked else {
        return Ok(None);
    };

    let output = PathBuf::from(path.to_string());

    match format.as_str() {
        "docx" => export::export_html_to_docx(&input.html, &output)?,
        "txt" => export::export_plain_text(&input.plain_text, &output)?,
        "pages" => {
            if let Err(html_error) = export::export_html_to_pages(&input.html, &output) {
                // Fallback to plain text if rich HTML→Pages path fails.
                export::export_text_to_pages(&input.plain_text, &output).map_err(|text_error| {
                    format!("{html_error} | fallback: {text_error}")
                })?;
            }
        }
        "md" | "markdown" => export::export_markdown(&input.plain_text, &output)?,
        "html" => export::export_html_file(&input.html, &output)?,
        "html-zip" => export::export_html_package(&input.html, &input.title, &output)?,
        "epub" => export::export_epub(&input.html, &input.title, &output)?,
        _ => unreachable!(),
    }

    Ok(Some(ExportResult {
        path: output.to_string_lossy().to_string(),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPdfBytesInput {
    pub title: String,
    pub data_base64: String,
}

#[tauri::command]
pub async fn export_pdf_bytes(
    app: AppHandle,
    state: State<'_, DbState>,
    input: ExportPdfBytesInput,
) -> Result<Option<ExportResult>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let bytes = STANDARD
        .decode(&input.data_base64)
        .map_err(|e| format!("Neplatné PDF dáta: {e}"))?;

    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let dir = storage::get_documents_dir(&app, &conn)?;
    drop(conn);

    let output = export::default_pdf_export_path(&dir, &input.title)?;
    std::fs::write(&output, bytes).map_err(|e| format!("Nepodarilo sa uložiť PDF: {e}"))?;

    Ok(Some(ExportResult {
        path: output.to_string_lossy().to_string(),
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanScribeResult {
    pub scanned_count: u32,
    pub imported_count: u32,
    pub updated_count: u32,
}

#[tauri::command]
pub fn scan_scribe_files(
    app: AppHandle,
    state: State<'_, DbState>,
) -> Result<ScanScribeResult, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let dir = storage::get_documents_dir(&app, &conn)?;
    drop(conn);

    let mut paths = Vec::new();
    storage::collect_scribe_files(&dir, &mut paths)?;

    let mut scanned_count = 0u32;
    let mut imported_count = 0u32;
    let mut updated_count = 0u32;

    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    conn.execute("BEGIN IMMEDIATE", [])
        .map_err(|e| e.to_string())?;

    let result = (|| -> Result<(), String> {
        for path in paths {
            scanned_count += 1;

            let Ok(disk) = storage::read_scribe_file(&path) else {
                continue;
            };

            let path_str = path.to_string_lossy().to_string();
            let existing: Option<(String, i64)> = conn
                .query_row(
                    "SELECT id, updated_at FROM documents WHERE id = ?1",
                    params![disk.id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            match existing {
                None => {
                    let library_id = crate::libraries::active_library_id(&conn);
                    conn.execute(
                        "INSERT INTO documents \
                         (id, title, content_json, folder_id, file_path, created_at, updated_at, library_id) \
                         VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7)",
                        rusqlite::params![
                            disk.id,
                            disk.title,
                            disk.content_json,
                            path_str,
                            disk.created_at,
                            disk.updated_at,
                            library_id
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    crate::db::sync_document_fts(&conn, &disk.id, &disk.title, &disk.content_json)?;
                    imported_count += 1;
                }
                Some((_, db_updated_at)) if disk.updated_at > db_updated_at => {
                    conn.execute(
                        "UPDATE documents SET title = ?1, content_json = ?2, updated_at = ?3, file_path = ?4 WHERE id = ?5",
                        params![
                            disk.title,
                            disk.content_json,
                            disk.updated_at,
                            path_str,
                            disk.id
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    crate::db::sync_document_fts(&conn, &disk.id, &disk.title, &disk.content_json)?;
                    updated_count += 1;
                }
                Some((_, _)) => {
                    conn.execute(
                        "UPDATE documents SET file_path = ?1 WHERE id = ?2 AND (file_path IS NULL OR file_path = '')",
                        params![path_str, disk.id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }

        Ok(())
    })();

    if result.is_err() {
        let _ = conn.execute("ROLLBACK", []);
        return Err(result.err().unwrap());
    }

    conn.execute("COMMIT", [])
        .map_err(|e| e.to_string())?;

    Ok(ScanScribeResult {
        scanned_count,
        imported_count,
        updated_count,
    })
}

#[tauri::command]
pub fn force_save_document(
    app: AppHandle,
    state: State<'_, DbState>,
    id: String,
) -> Result<Document, String> {
    let _ = crate::commands::storage::flush_document_persist(&state.persist_queue, Some(&id));

    let conn = state.conn.lock().map_err(|e| e.to_string())?;

    let doc = conn
        .query_row(
            &format!("{DOCUMENT_SELECT} WHERE id = ?1"),
            params![id],
            map_document,
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Document not found: {id}"))?;

    let file_path = persist_document(
        &app,
        &conn,
        &doc.id,
        &doc.title,
        &doc.content_json,
        doc.created_at,
        doc.updated_at,
    )?;

    Ok(Document {
        file_path: Some(file_path),
        ..doc
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizeClipboardHtmlInput {
    pub html: String,
}

/// Clean Word / Pages / web clipboard HTML into TipTap-friendly markup.
#[tauri::command]
pub fn normalize_clipboard_html(
    input: NormalizeClipboardHtmlInput,
) -> Result<scribe_core::HtmlPasteResult, String> {
    Ok(scribe_core::normalize_clipboard_html(&input.html))
}
