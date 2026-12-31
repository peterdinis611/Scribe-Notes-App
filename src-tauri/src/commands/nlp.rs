use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};

use crate::db::{
    count_embeddings, count_stale_embeddings, dominant_embedding_model, document_index_text,
    extract_search_text, fuse_search_hits, get_answer_backend, get_embed_backend, get_llm_prefs,
    llm_sidecar_options, rank_document_chunks, rerank_search_hits, save_artifact,
    search_documents_for_library, semantic_search, semantic_search_filtered, set_answer_backend,
    set_embed_backend, set_llm_prefs, set_nlp_enabled, similar_documents, upsert_embedding_with_chunks,
    EmbeddingChunkInput, NlpLlmPrefs, SearchMode, is_nlp_enabled,
};
use scribe_core::{
    content_is_vault_cipher, date_key_bounds, extract_due_hint, require_document_not_vault,
    sync_sidecar_backend, ERR_VAULT_NLP,
};
use crate::db::SearchHit;
use crate::db::DbState;
use crate::nlp::{
    followups_from_sidecar, is_chat_memory_citation_title, merge_chat_memory_passages,
    normalize_rewrite_mode, parse_document_analysis, parse_rewrite_result, ChatTurn,
    NlpDocumentAnalysis, NlpRewriteResult, NlpSidecar,
};
use crate::storage_fs_api::StorageFsServerState;

fn files_api_token(files: &StorageFsServerState) -> Option<String> {
    files.current_token()
}

fn files_api_url(files: &StorageFsServerState) -> Option<String> {
    files.current_url()
}

/// Webview-supplied Files API URLs are ignored; Rust injects the live loopback endpoint.
fn files_api_target(
    files: &StorageFsServerState,
    _client_url: Option<&str>,
) -> (Option<String>, Option<String>) {
    (files_api_url(files), files_api_token(files))
}

fn now_ts() -> i64 {
    Utc::now().timestamp()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpStatus {
    pub enabled: bool,
    pub sidecar_available: bool,
    pub sidecar_ok: bool,
    pub version: Option<String>,
    pub model: Option<String>,
    pub indexed_count: i64,
    pub stored_model: Option<String>,
    pub index_stale: bool,
    pub stale_index_count: i64,
    pub embed_backend: String,
    pub answer_backend: String,
    pub llm: NlpLlmPrefs,
    pub quality_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onnx_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faiss_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hnsw_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bm25_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacy_available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argos_available: Option<bool>,
    pub extras: Option<serde_json::Map<String, serde_json::Value>>,
    pub rust_extras: scribe_core::EnhanceStatus,
    pub script_path: String,
    pub python_bin: String,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSetEnabledInput {
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSetEmbedBackendInput {
    pub backend: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentTask {
    pub text: String,
    pub checked: bool,
    pub source: String,
    pub due_hint: Option<String>,
    pub document_id: Option<String>,
    pub document_title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpJournalSummaryInput {
    pub from_date: String,
    pub to_date: String,
    pub journal_folder_id: Option<String>,
    pub document_ids: Option<Vec<String>>,
}

fn load_journal_documents(
    conn: &rusqlite::Connection,
    input: &NlpJournalSummaryInput,
) -> Result<Vec<(String, String)>, String> {
    if let Some(ids) = &input.document_ids {
        let unique = ids
            .iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect::<Vec<_>>();
        if !unique.is_empty() {
            let placeholders = std::iter::repeat("?")
                .take(unique.len())
                .collect::<Vec<_>>()
                .join(", ");
            let library_id = crate::libraries::active_library_id(conn);
            let sql = format!(
                "SELECT title, content_json FROM documents
                 WHERE deleted_at IS NULL AND library_id = ? AND id IN ({placeholders})
                 ORDER BY updated_at DESC"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut values: Vec<String> = Vec::with_capacity(unique.len() + 1);
            values.push(library_id);
            values.extend(unique);
            let rows = stmt
                .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| e.to_string())?;

            let mut docs = Vec::new();
            for row in rows {
                docs.push(row.map_err(|e| e.to_string())?);
            }
            return Ok(docs);
        }
    }

    let (start_ts, end_ts) = date_key_bounds(&input.from_date, &input.to_date)?;
    let library_id = crate::libraries::active_library_id(conn);
    let mut stmt = conn
        .prepare(
            "SELECT title, content_json FROM documents
             WHERE deleted_at IS NULL
               AND library_id = ?6
               AND updated_at BETWEEN ?1 AND ?2
               AND (
                 (?3 IS NOT NULL AND folder_id = ?3)
                 OR (
                   substr(title, 1, 10) GLOB '????-??-??'
                   AND substr(title, 1, 10) >= ?4
                   AND substr(title, 1, 10) <= ?5
                 )
               )
             ORDER BY updated_at DESC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(
            params![
                start_ts,
                end_ts,
                input.journal_folder_id,
                input.from_date,
                input.to_date,
                library_id
            ],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .map_err(|e| e.to_string())?;

    let mut docs = Vec::new();
    for row in rows {
        docs.push(row.map_err(|e| e.to_string())?);
    }
    Ok(docs)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpIndexResult {
    pub indexed: i64,
    pub model: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpJournalSummary {
    pub summary: String,
    pub bullets: Vec<String>,
    pub document_count: i64,
    pub tone: Option<String>,
    pub tone_score: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpTagSuggestions {
    pub entities: Vec<NlpEntity>,
    pub tag_suggestions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_suggestion_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpEntity {
    pub text: String,
    pub kind: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpLibraryReport {
    pub markdown: String,
    pub stats: serde_json::Value,
}

fn sidecar_status(
    sidecar: &NlpSidecar,
    enabled: bool,
    indexed_count: i64,
    stored_model: Option<String>,
    index_stale: bool,
    stale_index_count: i64,
    embed_backend: String,
    answer_backend: String,
    llm: NlpLlmPrefs,
    quality_available: bool,
    health: Option<crate::nlp::NlpHealth>,
    health_error: Option<String>,
) -> NlpStatus {
    let script_path = sidecar.script_path().to_path_buf();
    let python_bin = std::env::var("SCRIBE_NLP_PYTHON").unwrap_or_else(|_| "python3".to_string());
    let sidecar_available = sidecar.script_exists();
    let rust_extras = scribe_core::enhance_status();

    if !enabled {
        return NlpStatus {
            enabled,
            sidecar_available,
            sidecar_ok: false,
            version: None,
            model: None,
            indexed_count,
            stored_model,
            index_stale,
            stale_index_count,
            embed_backend,
            answer_backend,
            llm,
            quality_available,
            fast_available: None,
            onnx_available: None,
            faiss_available: None,
            hnsw_available: None,
            bm25_available: None,
            spacy_available: None,
            argos_available: None,
            extras: None,
            rust_extras,
            script_path: crate::nlp::script_path_label(&script_path),
            python_bin,
            error: None,
        };
    }

    match health {
        Some(health) => NlpStatus {
            enabled,
            sidecar_available,
            sidecar_ok: health.ok,
            version: Some(health.version),
            model: Some(health.model),
            indexed_count,
            stored_model,
            index_stale,
            stale_index_count,
            embed_backend: health.embed_backend.unwrap_or(embed_backend),
            answer_backend,
            llm,
            quality_available: health.quality_available.unwrap_or(quality_available),
            fast_available: health.fast_available,
            onnx_available: health.onnx_available,
            faiss_available: health.faiss_available,
            hnsw_available: health.hnsw_available,
            bm25_available: health.bm25_available,
            spacy_available: health.spacy_available,
            argos_available: health.argos_available,
            extras: health.extras,
            rust_extras,
            script_path: crate::nlp::script_path_label(&script_path),
            python_bin,
            error: None,
        },
        None => NlpStatus {
            enabled,
            sidecar_available,
            sidecar_ok: false,
            version: None,
            model: None,
            indexed_count,
            stored_model,
            index_stale,
            stale_index_count,
            embed_backend,
            answer_backend,
            llm,
            quality_available,
            fast_available: None,
            onnx_available: None,
            faiss_available: None,
            hnsw_available: None,
            bm25_available: None,
            spacy_available: None,
            argos_available: None,
            extras: None,
            rust_extras,
            script_path: crate::nlp::script_path_label(&script_path),
            python_bin,
            error: health_error,
        },
    }
}

fn extract_checkbox_tasks(content_json: &str, apply_offline_due: bool) -> Vec<DocumentTask> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(content_json) else {
        return Vec::new();
    };
    let mut tasks = Vec::new();
    collect_checkbox_tasks(&value, &mut tasks, apply_offline_due);
    tasks
}

fn collect_checkbox_tasks(
    value: &serde_json::Value,
    tasks: &mut Vec<DocumentTask>,
    apply_offline_due: bool,
) {
    if let Some(obj) = value.as_object() {
        if obj.get("type").and_then(|item| item.as_str()) == Some("taskItem") {
            let checked = obj
                .get("attrs")
                .and_then(|attrs| attrs.get("checked"))
                .and_then(|checked| checked.as_bool())
                .unwrap_or(false);
            let text = node_plain_text(value);
            if !text.trim().is_empty() {
                let due_hint = if apply_offline_due {
                    extract_due_hint(&text)
                } else {
                    None
                };
                tasks.push(DocumentTask {
                    text,
                    checked,
                    source: "checkbox".to_string(),
                    due_hint,
                    document_id: None,
                    document_title: None,
                });
            }
        }
        if let Some(content) = obj.get("content").and_then(|item| item.as_array()) {
            for child in content {
                collect_checkbox_tasks(child, tasks, apply_offline_due);
            }
        }
    }
}

fn node_plain_text(value: &serde_json::Value) -> String {
    if let Some(text) = value.get("text").and_then(|item| item.as_str()) {
        return text.to_string();
    }
    let mut parts = Vec::new();
    if let Some(content) = value.get("content").and_then(|item| item.as_array()) {
        for child in content {
            let part = node_plain_text(child);
            if !part.is_empty() {
                parts.push(part);
            }
        }
    }
    parts.join("")
}

fn collect_document_tasks(
    sidecar: &NlpSidecar,
    conn: &rusqlite::Connection,
    document_id: &str,
    title: &str,
    content_json: &str,
    nlp_enabled: bool,
) -> Result<Vec<DocumentTask>, String> {
    let mut tasks = extract_checkbox_tasks(content_json, !nlp_enabled);
    for task in &mut tasks {
        task.document_id = Some(document_id.to_string());
        task.document_title = Some(title.to_string());
    }

    if nlp_enabled {
        sync_sidecar_backend(sidecar, conn)?;
        let text = format!("{title}\n{}", extract_search_text(content_json));
        if let Ok(result) = sidecar.extract_tasks(&text) {
            if let Some(items) = result.get("tasks").and_then(|value| value.as_array()) {
                for item in items {
                    let Some(body) = item.get("text").and_then(|value| value.as_str()) else {
                        continue;
                    };
                    let raw_source = item
                        .get("source")
                        .and_then(|value| value.as_str())
                        .unwrap_or("phrase");
                    let source = match raw_source {
                        "markdown" => "checkbox",
                        other => other,
                    };
                    let due_hint = item
                        .get("dueHint")
                        .and_then(|value| value.as_str())
                        .map(str::to_string);
                    tasks.push(DocumentTask {
                        text: body.to_string(),
                        checked: item
                            .get("checked")
                            .and_then(|value| value.as_bool())
                            .unwrap_or(false),
                        source: source.to_string(),
                        due_hint,
                        document_id: Some(document_id.to_string()),
                        document_title: Some(title.to_string()),
                    });
                }
            }
        }
        let texts: Vec<String> = tasks.iter().map(|task| task.text.clone()).collect();
        if let Ok(hints) = sidecar.resolve_due_hints(&texts) {
            for (task, hint) in tasks.iter_mut().zip(hints.into_iter()) {
                if let Some(value) = hint {
                    task.due_hint = Some(value);
                } else if task.due_hint.is_none() {
                    task.due_hint = extract_due_hint(&task.text);
                }
            }
        }
    }

    Ok(merge_document_tasks(tasks))
}

fn merge_document_tasks(mut tasks: Vec<DocumentTask>) -> Vec<DocumentTask> {
    let mut index_by_key = std::collections::HashMap::<String, usize>::new();
    let mut merged: Vec<DocumentTask> = Vec::new();
    for task in tasks.drain(..) {
        let key = task.text.to_lowercase();
        if let Some(&idx) = index_by_key.get(&key) {
            if merged[idx].due_hint.is_none() && task.due_hint.is_some() {
                merged[idx].due_hint = task.due_hint;
            }
            continue;
        }
        index_by_key.insert(key, merged.len());
        merged.push(task);
    }
    merged
}

fn build_nlp_status(
    sidecar: &NlpSidecar,
    conn: &rusqlite::Connection,
    enabled: bool,
) -> Result<NlpStatus, String> {
    let indexed_count = count_embeddings(conn)?;
    let stored_model = dominant_embedding_model(conn)?;
    let embed_backend = get_embed_backend(conn)?;
    let answer_backend = get_answer_backend(conn)?;
    let llm = get_llm_prefs(conn)?;
    let (health, health_error, quality_available, current_model) = if enabled && sidecar.script_exists() {
        let _ = sync_sidecar_backend(sidecar, conn);
        match sidecar.health() {
            Ok(health) => (
                Some(health.clone()),
                None,
                health.quality_available.unwrap_or(false),
                Some(health.model),
            ),
            Err(error) => (None, Some(error), false, None),
        }
    } else {
        (None, None, false, None)
    };
    let stale_index_count = match current_model.as_deref() {
        Some(model) if indexed_count > 0 => count_stale_embeddings(conn, model)?,
        _ => 0,
    };
    let index_stale = indexed_count > 0
        && stale_index_count > 0
        && current_model.is_some();

    Ok(sidecar_status(
        sidecar,
        enabled,
        indexed_count,
        stored_model,
        index_stale,
        stale_index_count,
        embed_backend,
        answer_backend,
        llm,
        quality_available,
        health,
        health_error,
    ))
}

#[tauri::command]
pub fn nlp_status(state: State<'_, DbState>, sidecar: State<'_, NlpSidecar>) -> Result<NlpStatus, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let enabled = is_nlp_enabled(&conn)?;
    build_nlp_status(&sidecar, &conn, enabled)
}

#[tauri::command]
pub fn nlp_set_enabled(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSetEnabledInput,
) -> Result<NlpStatus, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    set_nlp_enabled(&conn, input.enabled)?;
    build_nlp_status(&sidecar, &conn, input.enabled)
}

#[tauri::command]
pub fn nlp_search(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    vault: State<'_, scribe_core::nlp::UnlockedVaultIndex>,
    query: String,
    limit: Option<i64>,
    mode: Option<String>,
    folder_id: Option<String>,
    tag: Option<String>,
    from_date: Option<String>,
    to_date: Option<String>,
    library_id: Option<String>,
) -> Result<Vec<SearchHit>, String> {
    let limit = limit.unwrap_or(12);
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }

    let (search_mode, nlp_enabled) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let enabled = is_nlp_enabled(&conn)?;
        (SearchMode::parse(mode.as_deref(), enabled), enabled)
    };

    let filter = crate::db::SearchFilter {
        folder_id,
        tag,
        from_date,
        to_date,
        library_id,
    };
    let fetch_limit = if filter.is_empty() {
        limit
    } else {
        (limit * 5).clamp(limit, 200)
    };

    let hits = match search_mode {
        SearchMode::Fts => {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            scribe_core::search_library(&conn, &sidecar, q, fetch_limit, SearchMode::Fts)?
        }
        SearchMode::Semantic => {
            if !nlp_enabled {
                let conn = state.conn.lock().map_err(|e| e.to_string())?;
                scribe_core::search_library(&conn, &sidecar, q, fetch_limit, SearchMode::Fts)?
            } else {
                {
                    let conn = state.conn.lock().map_err(|e| e.to_string())?;
                    sync_sidecar_backend(&sidecar, &conn)?;
                }
                let embed_query = rewrite_query_for_embed(&sidecar, q);
                let (vector, model) = sidecar.embed_text(&embed_query)?;
                let conn = state.conn.lock().map_err(|e| e.to_string())?;
                semantic_search(&conn, &vector, fetch_limit, Some(&model))?
            }
        }
        SearchMode::Hybrid => {
            let fts_hits = {
                let conn = state.conn.lock().map_err(|e| e.to_string())?;
                let library_id = crate::libraries::active_library_id(&conn);
                search_documents_for_library(&conn, q, fetch_limit, &library_id)?
            };
            if !nlp_enabled {
                fts_hits
                    .into_iter()
                    .map(|mut hit| {
                        hit.match_kind = Some("fts".to_string());
                        hit
                    })
                    .collect()
            } else {
                {
                    let conn = state.conn.lock().map_err(|e| e.to_string())?;
                    sync_sidecar_backend(&sidecar, &conn)?;
                }
                let embed_query = rewrite_query_for_embed(&sidecar, q);
                let semantic_hits = match sidecar.embed_text(&embed_query) {
                    Ok((vector, model)) => {
                        let conn = state.conn.lock().map_err(|e| e.to_string())?;
                        let extra: Vec<String> =
                            fts_hits.iter().map(|hit| hit.document_id.clone()).collect();
                        semantic_search_filtered(
                            &conn,
                            &vector,
                            fetch_limit,
                            Some(&model),
                            Some(&extra),
                        )
                        .unwrap_or_default()
                    }
                    Err(_) => Vec::new(),
                };
                fuse_search_hits(&fts_hits, &semantic_hits, fetch_limit)
            }
        }
    };

    let mut hits = hits;
    for vault_hit in vault.search(q, 8, filter.folder_id.as_deref()) {
        if !hits.iter().any(|hit| hit.document_id == vault_hit.document_id) {
            hits.push(vault_hit);
        }
    }
    let hits = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        crate::db::filter_search_hits(&conn, hits, &filter, limit)
    };
    Ok(hits)
}

fn rewrite_query_for_embed(sidecar: &NlpSidecar, query: &str) -> String {
    match sidecar.rewrite_query(query, 8) {
        Ok(value) => value
            .get("rewritten")
            .and_then(|item| item.as_str())
            .filter(|item| !item.trim().is_empty())
            .unwrap_or(query)
            .to_string(),
        Err(_) => {
            let rust = scribe_core::nlp::rewrite_query(query);
            if rust.rewritten.trim().is_empty() {
                query.to_string()
            } else {
                rust.rewritten
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpRewriteQueryInput {
    pub query: String,
    pub max_expansions: Option<i64>,
}

/// Expand SK/EN synonyms for search — Python sidecar preferred, Rust `scribe-ai` fallback.
#[tauri::command]
pub fn nlp_rewrite_query(
    sidecar: State<'_, NlpSidecar>,
    input: NlpRewriteQueryInput,
) -> Result<serde_json::Value, String> {
    let query = input.query.trim();
    if query.is_empty() {
        return Ok(json!({
            "query": "",
            "rewritten": "",
            "expansions": [],
            "source": "rust",
        }));
    }
    let max = input.max_expansions.unwrap_or(8).clamp(1, 16) as usize;
    if let Ok(value) = sidecar.rewrite_query(query, max as i64) {
        let mut out = value;
        if let Some(object) = out.as_object_mut() {
            object.entry("source".to_string()).or_insert(json!("python"));
        }
        return Ok(out);
    }
    let rust = scribe_core::nlp::rewrite_query(query);
    Ok(json!({
        "query": rust.query,
        "rewritten": rust.rewritten,
        "expansions": rust.expansions.into_iter().take(max).collect::<Vec<_>>(),
        "source": rust.source,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpPlanToolsInput {
    pub question: String,
    pub allowed_tools: Vec<String>,
    pub limit: Option<i64>,
}

/// Pure Rust tool planner from intents (`scribe-ai::plan_tools_from_question`).
#[tauri::command]
pub fn nlp_plan_tools(input: NlpPlanToolsInput) -> Result<serde_json::Value, String> {
    let question = input.question.trim();
    if question.is_empty() {
        return Ok(json!({ "tools": [], "source": "rust" }));
    }
    let limit = input.limit.unwrap_or(4).clamp(1, 8) as usize;
    let tools = scribe_core::nlp::plan_tools_from_question(question, &input.allowed_tools, limit);
    Ok(json!({ "tools": tools, "source": "rust" }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpBuildPromptInput {
    pub kind: String,
    pub question_or_text: String,
    pub passages: Option<Value>,
    pub language: Option<String>,
    pub char_budget: Option<i64>,
}

/// Build system+user prompts via `scribe-ai` (no sidecar).
#[tauri::command]
pub fn nlp_build_prompt(input: NlpBuildPromptInput) -> Result<serde_json::Value, String> {
    use scribe_core::nlp::PromptKind;
    let kind = match input.kind.trim().to_ascii_lowercase().as_str() {
        "document" | "documentchat" | "document_chat" => PromptKind::DocumentChat,
        "library" | "librarychat" | "library_chat" => PromptKind::LibraryChat,
        "agent" => PromptKind::Agent,
        "rewrite" => PromptKind::Rewrite,
        other => return Err(format!("unknown prompt kind: {other}")),
    };
    let language = input.language.as_deref();
    let system = scribe_core::nlp::system_prompt(kind, language);
    let user = scribe_core::nlp::user_prompt(
        kind,
        &input.question_or_text,
        input.passages,
        input.char_budget.map(|n| n.clamp(256, 100_000) as usize),
    );
    Ok(json!({
        "kind": input.kind,
        "system": system,
        "user": user,
        "source": "rust",
    }))
}

#[tauri::command]
pub fn nlp_semantic_search(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    vault: State<'_, scribe_core::nlp::UnlockedVaultIndex>,
    query: String,
    limit: Option<i64>,
) -> Result<Vec<SearchHit>, String> {
    nlp_search(
        state,
        sidecar,
        vault,
        query,
        limit,
        Some("semantic".to_string()),
        None,
        None,
        None,
        None,
        None,
    )
}

#[tauri::command]
pub fn nlp_index_document(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<NlpIndexResult, String> {
    let text = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;

        let (title, content_json, folder_vault): (String, String, i64) = conn
            .query_row(
                "SELECT d.title, d.content_json, COALESCE(f.is_vault, 0) \
                 FROM documents d LEFT JOIN folders f ON f.id = d.folder_id \
                 WHERE d.id = ?1 AND d.deleted_at IS NULL",
                params![document_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| e.to_string())?;

        if folder_vault != 0 || content_is_vault_cipher(&content_json) {
            return Err("Encrypted vault notes are not indexed".to_string());
        }

        document_index_text(&conn, &document_id, &title, &content_json)
    };

    let embedded = sidecar.embed_with_chunks(&text)?;
    let chunks: Vec<EmbeddingChunkInput> = embedded
        .chunks
        .into_iter()
        .map(|chunk| EmbeddingChunkInput {
            index: chunk.index,
            text: chunk.text,
            vector: chunk.vector,
        })
        .collect();
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        upsert_embedding_with_chunks(
            &conn,
            &document_id,
            &embedded.vector,
            &chunks,
            &embedded.model,
            now_ts(),
        )?;
    }

    Ok(NlpIndexResult {
        indexed: 1,
        model: embedded.model,
    })
}

#[tauri::command]
pub fn nlp_index_all(
    app: AppHandle,
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
) -> Result<NlpIndexResult, String> {
    let docs = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let _ = scribe_core::nlp::sync_embed_backend(&conn, &sidecar);
        let _ = scribe_core::nlp::prune_memory_artifacts(&conn);
        let library_id = crate::libraries::active_library_id(&conn);
        scribe_core::nlp::collect_index_documents(&conn, Some(&library_id), true)?
    };

    let result = scribe_core::nlp::index_collected_documents(
        &sidecar,
        docs,
        |ids, results, model| {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            scribe_core::nlp::persist_embedded_batch(&conn, ids, results, model, now_ts()).map(|_| ())
        },
        |progress| {
            let _ = app.emit("nlp-index-progress", progress);
        },
    )?;

    Ok(NlpIndexResult {
        indexed: result.indexed,
        model: result.model,
    })
}

#[tauri::command]
pub fn nlp_cancel(sidecar: State<'_, NlpSidecar>) -> Result<(), String> {
    sidecar.cancel_inflight();
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpVaultIndexPutInput {
    pub document_id: String,
    pub folder_id: String,
    pub title: String,
    pub text: String,
}

#[tauri::command]
pub fn nlp_vault_index_put(
    vault: State<'_, scribe_core::nlp::UnlockedVaultIndex>,
    input: NlpVaultIndexPutInput,
) -> Result<(), String> {
    vault.upsert(scribe_core::nlp::UnlockedVaultNote {
        document_id: input.document_id,
        folder_id: input.folder_id,
        title: input.title,
        text: input.text,
    });
    Ok(())
}

#[tauri::command]
pub fn nlp_vault_index_remove(
    vault: State<'_, scribe_core::nlp::UnlockedVaultIndex>,
    document_id: String,
) -> Result<(), String> {
    vault.remove(&document_id);
    Ok(())
}

#[tauri::command]
pub fn nlp_vault_index_clear_folder(
    vault: State<'_, scribe_core::nlp::UnlockedVaultIndex>,
    folder_id: String,
) -> Result<(), String> {
    vault.clear_folder(&folder_id);
    Ok(())
}

#[tauri::command]
pub fn nlp_journal_summary(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpJournalSummaryInput,
) -> Result<NlpJournalSummary, String> {
    let (docs, count) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }

        let docs = load_journal_documents(&conn, &input)?;
        let count = docs.len() as i64;
        (docs, count)
    };

    // Per-note extractive summaries, then merge — avoids MMR dilution on long concat.
    let mut note_summaries: Vec<String> = Vec::new();
    let mut bullet_candidates: Vec<String> = Vec::new();
    let mut combined_for_tone = String::new();
    let per_note_sentences: i64 = if docs.len() <= 2 { 3 } else { 2 };

    for (_title, content_json) in &docs {
        let text = extract_search_text(content_json);
        if text.trim().is_empty() {
            continue;
        }
        combined_for_tone.push_str(&text);
        combined_for_tone.push_str("\n\n");

        let result = match sidecar.summarize(&text, per_note_sentences, None) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if let Some(summary) = result.get("summary").and_then(|value| value.as_str()) {
            let trimmed = summary.trim();
            if !trimmed.is_empty() {
                note_summaries.push(trimmed.to_string());
            }
        }
        if let Some(items) = result.get("bullets").and_then(|value| value.as_array()) {
            for item in items {
                if let Some(bullet) = item.as_str() {
                    let trimmed = bullet.trim();
                    if !trimmed.is_empty() {
                        bullet_candidates.push(trimmed.to_string());
                    }
                }
            }
        }
    }

    if note_summaries.is_empty() && combined_for_tone.trim().is_empty() {
        return Ok(NlpJournalSummary {
            summary: String::new(),
            bullets: Vec::new(),
            document_count: 0,
            tone: None,
            tone_score: None,
        });
    }

    let summary = if note_summaries.len() <= 1 {
        note_summaries.first().cloned().unwrap_or_default()
    } else {
        let merged = note_summaries.join("\n");
        match sidecar.summarize(&merged, 5, None) {
            Ok(result) => result
                .get("summary")
                .and_then(|value| value.as_str())
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| note_summaries.join(" ")),
            Err(_) => note_summaries.join(" "),
        }
    };

    let mut seen_bullets: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut bullets: Vec<String> = Vec::new();
    for bullet in bullet_candidates {
        let key = bullet.to_lowercase();
        if seen_bullets.insert(key) {
            bullets.push(bullet);
        }
        if bullets.len() >= 8 {
            break;
        }
    }

    let (tone, tone_score) = match sidecar.analyze_sentiment(&combined_for_tone) {
        Ok(sentiment) => (
            sentiment
                .get("label")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            sentiment.get("score").and_then(|value| value.as_f64()),
        ),
        Err(_) => (None, None),
    };

    let payload = json!({
        "fromDate": input.from_date,
        "toDate": input.to_date,
        "summary": summary,
        "bullets": bullets,
        "documentCount": count,
        "tone": tone,
        "toneScore": tone_score,
    });
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        save_artifact(
            &conn,
            &format!("journal:{}:{}", input.from_date, input.to_date),
            "journal_summary",
            &payload.to_string(),
            now_ts(),
        )?;
    }

    Ok(NlpJournalSummary {
        summary,
        bullets,
        document_count: count,
        tone,
        tone_score,
    })
}

#[tauri::command]
pub fn nlp_suggest_tags(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<NlpTagSuggestions, String> {
    let (text, folder_id, tags_json, folders) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;

        let (title, content_json, folder_id, tags_json): (String, String, Option<String>, Option<String>) =
            conn
                .query_row(
                    "SELECT title, content_json, folder_id, tags FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                    params![document_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .map_err(|e| e.to_string())?;

        let library_id = crate::libraries::active_library_id(&conn);
        let mut folder_stmt = conn
            .prepare("SELECT id, name FROM folders WHERE library_id = ?1 ORDER BY name COLLATE NOCASE")
            .map_err(|e| e.to_string())?;
        let folder_rows = folder_stmt
            .query_map([library_id], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "name": row.get::<_, String>(1)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        let folders = folder_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        (
            format!("{title}\n{}", extract_search_text(&content_json)),
            folder_id,
            tags_json,
            folders,
        )
    };

    let result = sidecar.extract_entities(&text)?;

    let entities = result
        .get("entities")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(NlpEntity {
                        text: item.get("text")?.as_str()?.to_string(),
                        kind: item.get("kind")?.as_str()?.to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let tag_suggestions = result
        .get("tagSuggestions")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let existing_tags: Vec<String> = tags_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
        .unwrap_or_default();
    let mut organize_tags = existing_tags;
    organize_tags.extend(tag_suggestions.iter().cloned());

    let (folder_suggestion, folder_suggestion_id) =
        match sidecar.suggest_organize(
            &text,
            json!(folders),
            json!(organize_tags),
            folder_id.as_deref(),
            3,
        ) {
            Ok(value) => (
                value
                    .get("bestFolderName")
                    .and_then(|item| item.as_str())
                    .map(str::to_string),
                value
                    .get("bestFolderId")
                    .and_then(|item| item.as_str())
                    .map(str::to_string),
            ),
            Err(_) => (None, None),
        };

    Ok(NlpTagSuggestions {
        entities,
        tag_suggestions,
        folder_suggestion,
        folder_suggestion_id,
    })
}

#[tauri::command]
pub fn nlp_library_report(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
) -> Result<NlpLibraryReport, String> {
    let (documents, folders) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }

        let library_id = crate::libraries::active_library_id(&conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json, tags, updated_at, folder_id
                 FROM documents WHERE deleted_at IS NULL AND library_id = ?1",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([library_id.clone()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        let mut documents = Vec::new();
        for row in rows {
            let (id, title, content_json, tags_json, updated_at, folder_id) =
                row.map_err(|e| e.to_string())?;
            let tags: Vec<String> = tags_json
                .as_deref()
                .and_then(|value| serde_json::from_str(value).ok())
                .unwrap_or_default();
            documents.push(json!({
                "id": id,
                "title": title,
                "text": extract_search_text(&content_json),
                "tags": tags,
                "updatedAt": updated_at,
                "folderId": folder_id,
            }));
        }

        let mut folder_stmt = conn
            .prepare(
                "SELECT id, name, parent_id, COALESCE(is_vault, 0)
                 FROM folders WHERE library_id = ?1 ORDER BY name COLLATE NOCASE ASC",
            )
            .map_err(|e| e.to_string())?;
        let folder_rows = folder_stmt
            .query_map([library_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut folders = Vec::new();
        for row in folder_rows {
            let (id, name, parent_id, is_vault) = row.map_err(|e| e.to_string())?;
            folders.push(json!({
                "id": id,
                "name": name,
                "parentId": parent_id,
                "isVault": is_vault != 0,
            }));
        }

        (documents, folders)
    };

    let result = sidecar.library_report(json!(documents), json!(folders))?;
    let markdown = result
        .get("markdown")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let stats = result.get("stats").cloned().unwrap_or(json!({}));

    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        save_artifact(
            &conn,
            &format!("library-report:{}", now_ts()),
            "library_report",
            &result.to_string(),
            now_ts(),
        )?;
    }

    Ok(NlpLibraryReport { markdown, stats })
}

#[tauri::command]
pub fn nlp_similar_documents(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
    limit: Option<i64>,
) -> Result<Vec<SearchHit>, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Ok(Vec::new());
    }
    sync_sidecar_backend(&sidecar, &conn)?;
    drop(conn);

    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let model = crate::db::get_document_embedding(&conn, &document_id)?
        .map(|item| item.model);
    similar_documents(&conn, &document_id, limit.unwrap_or(8), model.as_deref())
}

#[tauri::command]
pub fn nlp_document_tasks(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<Vec<DocumentTask>, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let nlp_enabled = is_nlp_enabled(&conn)?;
    let (title, content_json): (String, String) = conn
        .query_row(
            "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            params![document_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    collect_document_tasks(
        &sidecar,
        &conn,
        &document_id,
        &title,
        &content_json,
        nlp_enabled,
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpJournalTasksInput {
    pub document_ids: Vec<String>,
}

#[tauri::command]
pub fn nlp_journal_tasks(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpJournalTasksInput,
) -> Result<Vec<DocumentTask>, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let nlp_enabled = is_nlp_enabled(&conn)?;
    let mut combined = Vec::new();

    for document_id in input.document_ids {
        let (title, content_json): (String, String) = match conn.query_row(
            "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            params![document_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ) {
            Ok(row) => row,
            Err(_) => continue,
        };
        combined.extend(collect_document_tasks(
            &sidecar,
            &conn,
            &document_id,
            &title,
            &content_json,
            nlp_enabled,
        )?);
    }

    Ok(merge_document_tasks(combined))
}

#[tauri::command]
pub fn nlp_list_open_tasks(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    limit: Option<i64>,
    folder_id: Option<String>,
) -> Result<Vec<DocumentTask>, String> {
    let max_docs = limit.unwrap_or(200).clamp(1, 500);
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let library_id = crate::libraries::active_library_id(&conn);
    let folder = folder_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let rows: Vec<(String, String, String)> = if let Some(folder_id) = folder {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json FROM documents
                 WHERE deleted_at IS NULL AND library_id = ?1 AND folder_id = ?2
                 ORDER BY updated_at DESC
                 LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(params![library_id, folder_id, max_docs], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json FROM documents
                 WHERE deleted_at IS NULL AND library_id = ?1
                 ORDER BY updated_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(params![library_id, max_docs], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    // Checkbox-only for speed; phrase extraction is available per-document in Insights.
    let mut open = Vec::new();
    for (document_id, title, content_json) in rows {
        if content_is_vault_cipher(&content_json) {
            continue;
        }
        let mut tasks = extract_checkbox_tasks(&content_json, true);
        for task in &mut tasks {
            task.document_id = Some(document_id.clone());
            task.document_title = Some(title.clone());
        }
        open.extend(tasks.into_iter().filter(|task| !task.checked));
    }

    let _ = sidecar;
    Ok(merge_document_tasks(open))
}

#[tauri::command]
pub fn nlp_set_embed_backend(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSetEmbedBackendInput,
) -> Result<NlpStatus, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let backend = match input.backend.trim().to_ascii_lowercase().as_str() {
        "quality" => "quality",
        "fast" => "fast",
        _ => "hash",
    };
    set_embed_backend(&conn, backend)?;
    sidecar.reset_process();
    let _ = sidecar.configure_embed_backend(backend);
    build_nlp_status(&sidecar, &conn, is_nlp_enabled(&conn)?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSetAnswerBackendInput {
    pub backend: String,
}

#[tauri::command]
pub fn nlp_set_answer_backend(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSetAnswerBackendInput,
) -> Result<NlpStatus, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    set_answer_backend(&conn, &input.backend)?;
    build_nlp_status(&sidecar, &conn, is_nlp_enabled(&conn)?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSetLlmPrefsInput {
    pub enabled: Option<bool>,
    pub provider: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub use_rewrite: Option<bool>,
    pub use_answer: Option<bool>,
    pub use_plan: Option<bool>,
    pub enhance_heuristics: Option<bool>,
}

#[tauri::command]
pub fn nlp_set_llm_prefs(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSetLlmPrefsInput,
) -> Result<NlpStatus, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    set_llm_prefs(
        &conn,
        input.enabled,
        input.provider.as_deref(),
        input.base_url.as_deref(),
        input.model.as_deref(),
        input.use_rewrite,
        input.use_answer,
        input.use_plan,
        input.enhance_heuristics,
    )?;
    build_nlp_status(&sidecar, &conn, is_nlp_enabled(&conn)?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpLlmStatus {
    pub reachable: bool,
    pub provider: String,
    pub base_url: String,
    pub model: Option<String>,
    pub models: Vec<String>,
    pub error: Option<String>,
}

#[tauri::command]
pub fn nlp_llm_status(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
) -> Result<NlpLlmStatus, String> {
    let prefs = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        get_llm_prefs(&conn)?
    };
    if !sidecar.script_exists() {
        return Err("NLP sidecar unavailable".to_string());
    }
    let raw = sidecar.llm_status(
        Some(prefs.base_url.as_str()),
        if prefs.model.is_empty() {
            None
        } else {
            Some(prefs.model.as_str())
        },
        Some(prefs.provider.as_str()),
    )?;
    Ok(NlpLlmStatus {
        reachable: raw
            .get("reachable")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
        provider: raw
            .get("provider")
            .and_then(|value| value.as_str())
            .unwrap_or("ollama")
            .to_string(),
        base_url: raw
            .get("baseUrl")
            .and_then(|value| value.as_str())
            .unwrap_or(prefs.base_url.as_str())
            .to_string(),
        model: raw
            .get("model")
            .and_then(|value| value.as_str())
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty()),
        models: raw
            .get("models")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        error: raw
            .get("error")
            .and_then(|value| value.as_str())
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty()),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpLlmCompleteInput {
    pub prompt: String,
    pub system: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<i64>,
    pub stream: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpLlmChunkEvent {
    pub request_id: String,
    pub text: String,
    pub done: bool,
}

#[tauri::command]
pub fn nlp_llm_complete(
    app: AppHandle,
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpLlmCompleteInput,
) -> Result<serde_json::Value, String> {
    let prefs = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let prefs = get_llm_prefs(&conn)?;
        if !prefs.enabled {
            return Err("Local LLM is disabled".to_string());
        }
        prefs
    };
    if !sidecar.script_exists() {
        return Err("NLP sidecar unavailable".to_string());
    }
    let stream = input.stream.unwrap_or(false);
    let request_id = format!("llm-{}", Utc::now().timestamp_millis());
    let (progress_tx, progress_rx) = if stream {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        Some((tx, rx))
    } else {
        None
    }
    .map(|(tx, rx)| (Some(tx), Some(rx)))
    .unwrap_or((None, None));

    if let Some(rx) = progress_rx {
        let app_handle = app.clone();
        let rid = request_id.clone();
        std::thread::spawn(move || {
            while let Ok(text) = rx.recv() {
                let _ = app_handle.emit(
                    "nlp-llm-chunk",
                    NlpLlmChunkEvent {
                        request_id: rid.clone(),
                        text,
                        done: false,
                    },
                );
            }
        });
    }

    let result = sidecar.llm_complete_with_progress(
        input.prompt.trim(),
        input.system.as_deref(),
        Some(prefs.base_url.as_str()),
        if prefs.model.is_empty() {
            None
        } else {
            Some(prefs.model.as_str())
        },
        Some(prefs.provider.as_str()),
        input.temperature,
        input.max_tokens,
        progress_tx,
        stream,
    )?;

    if stream {
        let _ = app.emit(
            "nlp-llm-chunk",
            NlpLlmChunkEvent {
                request_id: request_id.clone(),
                text: String::new(),
                done: true,
            },
        );
    }

    Ok(json!({
        "requestId": request_id,
        "text": result.get("text").and_then(|v| v.as_str()).unwrap_or(""),
        "model": result.get("model").and_then(|v| v.as_str()),
        "streamed": stream,
    }))
}

#[tauri::command]
pub fn nlp_document_analysis(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<NlpDocumentAnalysis, String> {
    let text = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        require_document_not_vault(&conn, &document_id)?;

        let (title, content_json): (String, String) = conn
            .query_row(
                "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                params![document_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if content_is_vault_cipher(&content_json) {
            return Err(ERR_VAULT_NLP.to_string());
        }

        format!("{title}\n{}", extract_search_text(&content_json))
    };

    run_document_analysis(&sidecar, &text)
}

/// Ephemeral Local AI analysis of plaintext (unlocked vault note in the UI).
/// Text is never written to SQLite / FTS / embeddings.
#[tauri::command]
pub fn nlp_analyze_plaintext(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    text: String,
) -> Result<NlpDocumentAnalysis, String> {
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;
    }
    let trimmed = text.trim();
    if trimmed.len() < 8 {
        return Err("text is empty".to_string());
    }
    run_document_analysis(&sidecar, trimmed)
}

fn run_document_analysis(
    sidecar: &NlpSidecar,
    text: &str,
) -> Result<NlpDocumentAnalysis, String> {
    let result = sidecar.analyze_document(text, 12, 24, 3)?;
    Ok(parse_document_analysis(&result))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpGeneratePlaceholderInput {
    pub unit: Option<String>,
    pub count: Option<u32>,
    pub language: Option<String>,
    pub start_with_classic: Option<bool>,
    pub start_with_lorem: Option<bool>,
    pub seed: Option<u64>,
    /// When true, skip the Python sidecar and use the Rust generator.
    pub prefer_rust: Option<bool>,
}

/// Generate lorem-style placeholder text for the editor.
/// Prefers the Python NLP sidecar when available; always falls back to Rust.
#[tauri::command]
pub fn nlp_generate_placeholder(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpGeneratePlaceholderInput,
) -> Result<serde_json::Value, String> {
    let unit = input.unit.as_deref().unwrap_or("paragraphs");
    let count = input.count.unwrap_or(3);
    let language = input.language.as_deref();
    let start_with_classic = input
        .start_with_classic
        .or(input.start_with_lorem)
        .unwrap_or(true);
    let prefer_rust = input.prefer_rust.unwrap_or(false);

    if !prefer_rust {
        let nlp_on = {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            let enabled = is_nlp_enabled(&conn)?;
            if enabled {
                let _ = sync_sidecar_backend(&sidecar, &conn);
            }
            enabled
        };
        if nlp_on {
            if let Ok(value) = sidecar.generate_placeholder(
                unit,
                count as i64,
                language,
                start_with_classic,
                input.seed,
            ) {
                return Ok(value);
            }
        }
    }

    let result = scribe_core::nlp::generate_placeholder(
        scribe_core::nlp::PlaceholderUnit::parse(Some(unit)),
        count,
        scribe_core::nlp::PlaceholderLanguage::parse(language),
        start_with_classic,
        input.seed,
    );
    serde_json::to_value(result).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSummarizeDiffInput {
    pub old_text: String,
    pub new_text: String,
    pub max_bullets: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpTemplateHintsInput {
    pub document_id: String,
    pub expected_sections: Option<Vec<String>>,
}

#[tauri::command]
pub fn nlp_find_duplicates(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    limit: Option<i64>,
) -> Result<serde_json::Value, String> {
    let limit = limit.unwrap_or(20);
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let stored = scribe_core::nlp::find_duplicates_from_embeddings(&conn, limit, 0.86)?;
        if stored.compared >= 2 {
            return serde_json::to_value(stored).map_err(|e| e.to_string());
        }
    }

    let documents = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json FROM documents
                 WHERE deleted_at IS NULL
                 ORDER BY updated_at DESC
                 LIMIT 80",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut pending: Vec<(String, String, String)> = Vec::new();
        for row in rows {
            pending.push(row.map_err(|e| e.to_string())?);
        }
        drop(stmt);
        let mut documents = Vec::new();
        for (id, title, content_json) in pending {
            documents.push(json!({
                "id": id,
                "title": title,
                "text": document_index_text(&conn, &id, &title, &content_json),
            }));
        }
        documents
    };

    sidecar.find_duplicates(json!(documents), limit, 0.72)
}

#[tauri::command]
pub fn nlp_suggest_title(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(
        &state,
        &NlpDocumentTextInput {
            document_id: Some(document_id),
            text: None,
            limit: None,
            include_cloze: None,
        },
    )?;
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.suggest_title(&text, 72) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::suggest_title(&text, 72)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_summarize_diff(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSummarizeDiffInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    drop(conn);
    sidecar.summarize_diff(
        &input.old_text,
        &input.new_text,
        input.max_bullets.unwrap_or(5),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpAnalyzeRevisionDiffInput {
    pub old_text: String,
    pub new_text: String,
    pub max_bullets: Option<i64>,
    pub language: Option<String>,
    /// When true, skip Python and use the Rust revision AI module.
    pub prefer_rust: Option<bool>,
}

/// Dedicated revision AI report (Python module preferred, Rust fallback always available).
#[tauri::command]
pub fn nlp_analyze_revision_diff(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpAnalyzeRevisionDiffInput,
) -> Result<serde_json::Value, String> {
    let max_bullets = input.max_bullets.unwrap_or(6).clamp(1, 12);
    let prefer_rust = input.prefer_rust.unwrap_or(false);
    let language = input.language.as_deref();

    if !prefer_rust {
        let nlp_on = {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            let enabled = is_nlp_enabled(&conn)?;
            if enabled {
                let _ = sync_sidecar_backend(&sidecar, &conn);
            }
            enabled
        };
        if nlp_on {
            if let Ok(value) = sidecar.analyze_revision_diff(
                &input.old_text,
                &input.new_text,
                max_bullets,
                language,
            ) {
                return Ok(value);
            }
        }
    }

    let report = scribe_core::nlp::analyze_revision_diff(
        &input.old_text,
        &input.new_text,
        max_bullets as usize,
        language,
    );
    serde_json::to_value(report).map_err(|e| e.to_string())
}

fn document_plain_for_nlp(
    state: &State<'_, DbState>,
    document_id: &str,
) -> Result<String, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let (title, content_json): (String, String) = conn
        .query_row(
            "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            params![document_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    Ok(format!("{title}\n{}", extract_search_text(&content_json)))
}

/// Load document plaintext without requiring Local AI to be enabled (offline fallbacks).
fn document_plain_offline(
    state: &State<'_, DbState>,
    document_id: &str,
) -> Result<String, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let (title, content_json): (String, String) = conn
        .query_row(
            "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            params![document_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    Ok(format!("{title}\n{}", extract_search_text(&content_json)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpDocumentTextInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub limit: Option<i64>,
    pub include_cloze: Option<bool>,
}

fn resolve_nlp_text(state: &State<'_, DbState>, input: &NlpDocumentTextInput) -> Result<String, String> {
    if let Some(plain) = input
        .text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(plain.to_string());
    }
    let document_id = input
        .document_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "documentId or text is required".to_string())?;
    document_plain_for_nlp(state, document_id)
}

fn resolve_text_offline_ok(
    state: &State<'_, DbState>,
    input: &NlpDocumentTextInput,
) -> Result<String, String> {
    if let Some(plain) = input
        .text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(plain.to_string());
    }
    let document_id = input
        .document_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "documentId or text is required".to_string())?;
    document_plain_offline(state, document_id)
}

fn nlp_is_enabled(state: &State<'_, DbState>) -> bool {
    state
        .conn
        .lock()
        .ok()
        .and_then(|conn| is_nlp_enabled(&conn).ok())
        .unwrap_or(false)
}

/// Study flashcards from the active document (Python sidecar).
#[tauri::command]
pub fn nlp_extract_flashcards(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    let include_cloze = input.include_cloze.unwrap_or(true);
    sidecar.extract_flashcards(&text, limit, include_cloze)
}

/// Terminology consistency issues in one document (Python sidecar).
#[tauri::command]
pub fn nlp_check_terminology(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 30);
    sidecar.check_terminology(&text, limit)
}

/// Key takeaways / executive bullets (Python sidecar).
#[tauri::command]
pub fn nlp_extract_takeaways(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(8).clamp(1, 20);
    sidecar.extract_takeaways(&text, limit)
}

/// Local writing-coach style hints (Python sidecar).
#[tauri::command]
pub fn nlp_writing_coach(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 30);
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.writing_coach(&text, limit, llm.as_ref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesListInput {
    pub path: Option<String>,
    pub recursive: Option<bool>,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_list(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesListInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_list(
        input.path.as_deref().unwrap_or(""),
        input.recursive.unwrap_or(false),
        base_url.as_deref(),
        token.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesReadTextInput {
    pub path: String,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_read_text(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesReadTextInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_read_text(input.path.trim(), base_url.as_deref(), token.as_deref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesSearchInput {
    pub query: String,
    pub path: Option<String>,
    pub glob: Option<String>,
    pub limit: Option<i64>,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_search(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesSearchInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_search(
        input.query.trim(),
        input.path.as_deref(),
        input.glob.as_deref(),
        input.limit.unwrap_or(40).clamp(1, 100),
        base_url.as_deref(),
        token.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesSummarizeInput {
    pub path: String,
    pub limit: Option<i64>,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_summarize(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesSummarizeInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_summarize(
        input.path.trim(),
        input.limit.unwrap_or(8).clamp(1, 20),
        base_url.as_deref(),
        token.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesAnswerInput {
    pub question: String,
    pub path: Option<String>,
    pub limit: Option<i64>,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_answer(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesAnswerInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_answer(
        input.question.trim(),
        input.path.as_deref(),
        input.limit.unwrap_or(6).clamp(1, 12),
        base_url.as_deref(),
        token.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpFilesIndexInput {
    pub path: Option<String>,
    pub limit_files: Option<i64>,
    pub force: Option<bool>,
    pub base_url: Option<String>,
}

#[tauri::command]
pub fn nlp_files_index(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    files: State<'_, StorageFsServerState>,
    input: NlpFilesIndexInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    drop(conn);
    let (base_url, token) = files_api_target(&files, input.base_url.as_deref());
    sidecar.files_index(
        input.path.as_deref().unwrap_or(""),
        input.limit_files.unwrap_or(40).clamp(1, 80),
        input.force.unwrap_or(false),
        base_url.as_deref(),
        token.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSummarizeInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub max_sentences: Option<i64>,
}

#[tauri::command]
pub fn nlp_summarize(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSummarizeInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id,
            text: input.text,
            limit: None,
            include_cloze: None,
        },
    )?;
    let max_sentences = input.max_sentences.unwrap_or(4).clamp(1, 12);
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.summarize(&text, max_sentences, llm.as_ref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpTextSkillInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub limit: Option<i64>,
}

#[tauri::command]
pub fn nlp_explain_selection(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTextSkillInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id,
            text: input.text,
            limit: None,
            include_cloze: None,
        },
    )?;
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.explain_selection(&text, llm.as_ref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpCodeBriefInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub language: Option<String>,
    pub path: Option<String>,
}

#[tauri::command]
pub fn nlp_code_brief(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpCodeBriefInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id,
            text: input.text,
            limit: None,
            include_cloze: None,
        },
    )?;
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.code_brief(
        &text,
        input.language.as_deref(),
        input.path.as_deref(),
        llm.as_ref(),
    )
}

#[tauri::command]
pub fn nlp_simplify(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTextSkillInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id,
            text: input.text,
            limit: None,
            include_cloze: None,
        },
    )?;
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.simplify_text(&text, llm.as_ref())
}

#[tauri::command]
pub fn nlp_action_items(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTextSkillInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id.clone(),
            text: input.text.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let limit = input.limit.unwrap_or(12).clamp(1, 30);
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.action_items(&text, limit, llm.as_ref())
}

#[tauri::command]
pub fn nlp_glossary(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTextSkillInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id.clone(),
            text: input.text.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let limit = input.limit.unwrap_or(16).clamp(1, 40);
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.glossary(&text, limit, llm.as_ref())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpCompareNotesInput {
    pub document_id_a: Option<String>,
    pub document_id_b: Option<String>,
    pub text_a: Option<String>,
    pub text_b: Option<String>,
    pub title_a: Option<String>,
    pub title_b: Option<String>,
}

#[tauri::command]
pub fn nlp_compare_notes(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpCompareNotesInput,
) -> Result<serde_json::Value, String> {
    let text_a = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id_a.clone(),
            text: input.text_a.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let text_b = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id_b.clone(),
            text: input.text_b.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        llm_sidecar_options(&conn, "enhance")?
    };
    sidecar.compare_notes(
        &text_a,
        &text_b,
        input.title_a.as_deref(),
        input.title_b.as_deref(),
        llm.as_ref(),
    )
}

#[tauri::command]
pub fn nlp_outline_quiz(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    sidecar.outline_quiz(&text, limit)
}

#[tauri::command]
pub fn nlp_meeting_notes_pack(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_nlp_text(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 30);
    sidecar.meeting_notes_pack(&text, limit)
}

#[tauri::command]
pub fn nlp_section_summaries(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.section_summaries(&text, limit, 2) {
            return serde_json::to_value(scribe_core::nlp::parse_section_summaries(&raw))
                .map_err(|e| e.to_string());
        }
    }
    serde_json::to_value(scribe_core::nlp::section_summaries(&text, limit as usize, 2))
        .map_err(|e| e.to_string())
}

/// Decision log — Python preferred, Rust offline fallback always available.
#[tauri::command]
pub fn nlp_extract_decisions(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.extract_decisions(&text, limit) {
            return serde_json::to_value(scribe_core::nlp::parse_decisions(&raw))
                .map_err(|e| e.to_string());
        }
    }
    serde_json::to_value(scribe_core::nlp::extract_decisions(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_extract_quotes(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(10).clamp(1, 30);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.extract_quotes(&text, limit) {
            return serde_json::to_value(scribe_core::nlp::parse_quotes(&raw))
                .map_err(|e| e.to_string());
        }
    }
    serde_json::to_value(scribe_core::nlp::extract_quotes(&text, limit as usize))
        .map_err(|e| e.to_string())
}

/// PII scan — Python preferred, Rust offline fallback always available.
#[tauri::command]
pub fn nlp_detect_pii(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(40).clamp(1, 100);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.detect_pii(&text, limit) {
            return serde_json::to_value(scribe_core::nlp::parse_pii_report(&raw))
                .map_err(|e| e.to_string());
        }
    }
    serde_json::to_value(scribe_core::nlp::detect_pii(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_rank_tasks(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(20).clamp(1, 50);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.rank_tasks(&text, limit) {
            return serde_json::to_value(scribe_core::nlp::parse_ranked_tasks(&raw))
                .map_err(|e| e.to_string());
        }
    }
    serde_json::to_value(scribe_core::nlp::rank_tasks(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_extract_commitments(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.extract_commitments(&text, limit) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::extract_commitments(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_forward_plan(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(12).clamp(1, 40);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.forward_plan(&text, limit) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::forward_plan(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_reading_plan(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(8).clamp(1, 20);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.reading_plan(&text, limit) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::reading_plan(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_roadmap(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(8).clamp(1, 16);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.roadmap(&text, limit) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::roadmap(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_note_pulse(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.note_pulse(&text) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::note_pulse(&text)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_extract_mentions(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.extract_mentions(&text) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::extract_mentions(&text)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_open_loops(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    let limit = input.limit.unwrap_or(16).clamp(1, 40);
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.open_loops(&text, limit) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::open_loops(&text, limit as usize))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn nlp_tone_pack(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpDocumentTextInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(&state, &input)?;
    if nlp_is_enabled(&state) {
        if let Ok(raw) = sidecar.tone_pack(&text) {
            return Ok(raw);
        }
    }
    serde_json::to_value(scribe_core::nlp::tone_pack(&text)).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpContradictionInput {
    pub document_id_a: Option<String>,
    pub document_id_b: Option<String>,
    pub text_a: Option<String>,
    pub text_b: Option<String>,
    pub title_a: Option<String>,
    pub title_b: Option<String>,
    pub limit: Option<i64>,
}

#[tauri::command]
pub fn nlp_contradiction_hints(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpContradictionInput,
) -> Result<serde_json::Value, String> {
    let text_a = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id_a.clone(),
            text: input.text_a.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let text_b = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id_b.clone(),
            text: input.text_b.clone(),
            limit: None,
            include_cloze: None,
        },
    )?;
    let limit = input.limit.unwrap_or(8).clamp(1, 20);
    let raw = sidecar.contradiction_hints(
        &text_a,
        &text_b,
        input.title_a.as_deref(),
        input.title_b.as_deref(),
        limit,
    )?;
    serde_json::to_value(scribe_core::nlp::parse_contradiction_hints(&raw)).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpPlanAgentGoalInput {
    pub goal: String,
    pub scope: Option<String>,
    pub max_tools: Option<i64>,
    pub role: Option<String>,
    pub context: Option<String>,
    pub allowed_tools: Option<Vec<String>>,
    pub handoffs: Option<Vec<String>>,
    pub feedback_tools: Option<Vec<Vec<String>>>,
}

#[tauri::command]
pub fn nlp_plan_agent_goal(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpPlanAgentGoalInput,
) -> Result<serde_json::Value, String> {
    let llm = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let _ = sync_sidecar_backend(&sidecar, &conn);
        llm_sidecar_options(&conn, "plan")?
    };
    let scope = input.scope.as_deref().unwrap_or("document");
    let max_tools = input.max_tools.unwrap_or(3).clamp(1, 6);
    sidecar.plan_agent_goal_full(
        input.goal.trim(),
        scope,
        max_tools,
        llm,
        input.role.as_deref(),
        input.context.as_deref(),
        input.allowed_tools.as_deref(),
        input.handoffs.as_deref(),
        input.feedback_tools.as_deref(),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpAgentDocumentBriefInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub goal: Option<String>,
    pub tools: Option<Vec<String>>,
    pub limit: Option<i64>,
}

#[tauri::command]
pub fn nlp_agent_document_brief(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpAgentDocumentBriefInput,
) -> Result<serde_json::Value, String> {
    let resolved = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id.clone(),
            text: input.text.clone(),
            limit: input.limit,
            include_cloze: None,
        },
    )?;
    let tools = serde_json::json!(input.tools.unwrap_or_default());
    let limit = input.limit.unwrap_or(8).clamp(1, 20);
    sidecar.agent_document_brief(
        &resolved,
        input.goal.as_deref().unwrap_or("").trim(),
        &tools,
        limit,
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpCitationPackInput {
    pub claim: String,
    pub limit: Option<i64>,
}

#[tauri::command]
pub fn nlp_citation_pack(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpCitationPackInput,
) -> Result<serde_json::Value, String> {
    let claim = input.claim.trim();
    if claim.is_empty() {
        return Err("claim is required".to_string());
    }
    let limit = input.limit.unwrap_or(8).clamp(1, 20);
    let (docs, nlp_on) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let nlp_on = is_nlp_enabled(&conn)?;
        if nlp_on {
            let _ = sync_sidecar_backend(&sidecar, &conn);
        }
        let library_id = crate::libraries::active_library_id(&conn);
        let fetch = limit.saturating_mul(3).clamp(6, 24);
        let hits = search_documents_for_library(&conn, claim, fetch, &library_id)?;
        let mut docs = Vec::new();
        for hit in hits {
            let row: Result<(String, String), _> = conn.query_row(
                "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                params![hit.document_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            );
            if let Ok((title, content_json)) = row {
                if content_is_vault_cipher(&content_json) {
                    continue;
                }
                let text = document_index_text(&conn, &hit.document_id, &title, &content_json);
                docs.push(serde_json::json!({
                    "id": hit.document_id,
                    "title": title,
                    "text": text,
                    "snippet": hit.snippet,
                }));
            }
        }
        (docs, nlp_on)
    };

    if nlp_on {
        if let Ok(value) = sidecar.citation_pack(claim, &serde_json::json!(docs), limit) {
            return Ok(value);
        }
    }

    // Offline / sidecar-down fallback — pure `scribe-ai`.
    let inputs: Vec<scribe_core::nlp::CitationDocInput> = docs
        .iter()
        .filter_map(|doc| {
            Some(scribe_core::nlp::CitationDocInput {
                id: doc.get("id")?.as_str()?.to_string(),
                title: doc
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Untitled")
                    .to_string(),
                text: doc
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                snippet: doc
                    .get("snippet")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    let pack = scribe_core::nlp::citation_pack(claim, &inputs, limit as usize);
    serde_json::to_value(pack).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpTerminologyLibraryInput {
    pub limit: Option<i64>,
    pub document_limit: Option<i64>,
}

#[tauri::command]
pub fn nlp_check_terminology_library(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTerminologyLibraryInput,
) -> Result<serde_json::Value, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let _ = sync_sidecar_backend(&sidecar, &conn);
    let library_id = crate::libraries::active_library_id(&conn);
    let doc_limit = input.document_limit.unwrap_or(40).clamp(2, 80);
    let mut stmt = conn
        .prepare(
            "SELECT id, title, content_json FROM documents
             WHERE deleted_at IS NULL AND library_id = ?1
             ORDER BY updated_at DESC
             LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![library_id, doc_limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut docs = Vec::new();
    for row in rows {
        let (id, title, content_json) = row.map_err(|e| e.to_string())?;
        if content_is_vault_cipher(&content_json) {
            continue;
        }
        let text = document_index_text(&conn, &id, &title, &content_json);
        if text.trim().chars().count() < 24 {
            continue;
        }
        docs.push(serde_json::json!({ "id": id, "title": title, "text": text }));
    }
    drop(stmt);
    drop(conn);
    let limit = input.limit.unwrap_or(16).clamp(1, 40);
    sidecar.check_terminology_library(&serde_json::json!(docs), limit)
}

#[tauri::command]
pub fn nlp_template_fill_hints(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpTemplateHintsInput,
) -> Result<serde_json::Value, String> {
    let text = resolve_text_offline_ok(
        &state,
        &NlpDocumentTextInput {
            document_id: Some(input.document_id),
            text: None,
            limit: None,
            include_cloze: None,
        },
    )?;
    let expected = input.expected_sections.clone();
    if nlp_is_enabled(&state) {
        let sections = expected
            .as_ref()
            .map(|items| json!(items))
            .unwrap_or(json!(null));
        if let Ok(raw) = sidecar.template_fill_hints(&text, sections) {
            return Ok(raw);
        }
    }
    Ok(scribe_core::nlp::template_fill_hints_value(
        &text,
        expected.as_deref(),
    ))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpellIssue {
    pub word: String,
    pub offset: i64,
    pub length: i64,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpellcheckResult {
    pub language: String,
    pub checked_language: String,
    pub issue_count: i64,
    pub issues: Vec<SpellIssue>,
    pub dictionary_size: i64,
}

#[tauri::command]
pub fn nlp_spellcheck(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
) -> Result<SpellcheckResult, String> {
    let text = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let (title, content_json): (String, String) = conn
            .query_row(
                "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                params![document_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        format!("{title}\n{}", extract_search_text(&content_json))
    };

    let result = sidecar.spellcheck(&text, None, 80)?;

    let issues = result
        .get("issues")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SpellIssue {
                        word: item.get("word")?.as_str()?.to_string(),
                        offset: item.get("offset")?.as_i64().unwrap_or(0),
                        length: item.get("length")?.as_i64().unwrap_or(0),
                        suggestions: item
                            .get("suggestions")
                            .and_then(|value| value.as_array())
                            .map(|suggestions| {
                                suggestions
                                    .iter()
                                    .filter_map(|suggestion| suggestion.as_str().map(str::to_string))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(SpellcheckResult {
        language: result
            .get("language")
            .and_then(|value| value.as_str())
            .unwrap_or("unknown")
            .to_string(),
        checked_language: result
            .get("checkedLanguage")
            .and_then(|value| value.as_str())
            .unwrap_or("both")
            .to_string(),
        issue_count: result
            .get("issueCount")
            .and_then(|value| value.as_i64())
            .unwrap_or(issues.len() as i64),
        issues,
        dictionary_size: result
            .get("dictionarySize")
            .and_then(|value| value.as_i64())
            .unwrap_or(0),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpGrammarCheckInput {
    pub document_id: Option<String>,
    pub text: Option<String>,
    pub rules: Option<Vec<String>>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrammarFinding {
    pub rule: String,
    pub kind: String,
    #[serde(rename = "match")]
    pub match_text: String,
    pub suggestion: String,
    pub offset: i64,
    pub length: i64,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrammarCheckResult {
    pub findings: Vec<GrammarFinding>,
    pub finding_count: i64,
    pub rules_applied: i64,
    pub source: String,
}

#[tauri::command]
pub fn nlp_grammar_check(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpGrammarCheckInput,
) -> Result<GrammarCheckResult, String> {
    let text = resolve_nlp_text(
        &state,
        &NlpDocumentTextInput {
            document_id: input.document_id,
            text: input.text,
            limit: None,
            include_cloze: None,
        },
    )?;
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        let _ = sync_sidecar_backend(&sidecar, &conn);
    }
    let rule_list = input.rules.unwrap_or_default();
    let limit = input.limit.unwrap_or(24).clamp(1, 40);
    let result = sidecar.grammar_check(&text, &rule_list, limit)?;

    let findings = result
        .get("findings")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(GrammarFinding {
                        rule: item.get("rule")?.as_str()?.to_string(),
                        kind: item
                            .get("kind")
                            .and_then(|value| value.as_str())
                            .unwrap_or("guidance")
                            .to_string(),
                        match_text: item
                            .get("match")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                        suggestion: item
                            .get("suggestion")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                        offset: item.get("offset").and_then(|value| value.as_i64()).unwrap_or(0),
                        length: item.get("length").and_then(|value| value.as_i64()).unwrap_or(0),
                        message: item
                            .get("message")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let finding_count = result
        .get("findingCount")
        .and_then(|value| value.as_i64())
        .unwrap_or(findings.len() as i64);

    Ok(GrammarCheckResult {
        findings,
        finding_count,
        rules_applied: result
            .get("rulesApplied")
            .and_then(|value| value.as_i64())
            .unwrap_or(0),
        source: result
            .get("source")
            .and_then(|value| value.as_str())
            .unwrap_or("python")
            .to_string(),
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryChatCitation {
    pub document_id: String,
    pub title: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_index: Option<i32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryChatResult {
    pub answer: String,
    pub citations: Vec<LibraryChatCitation>,
    pub followups: Vec<String>,
}

#[tauri::command]
pub fn nlp_library_answer(
    app: AppHandle,
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    question: String,
    limit: Option<i64>,
    folder_id: Option<String>,
    context: Option<Vec<DocumentAnswerContextMessage>>,
    stream: Option<bool>,
) -> Result<LibraryChatResult, String> {
    let trimmed = question.trim().to_string();
    if trimmed.is_empty() {
        return Err("libraryChat.emptyQuestion".to_string());
    }

    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("libraryChat.nlpDisabled".to_string());
        }
        if !sidecar.script_exists() {
            return Err("libraryChat.sidecarUnavailable".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;
    }

    let folder = folder_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string());

    let hits = {
        let limit = limit.unwrap_or(8).clamp(1, 20);
        let fetch = (limit * 2).clamp(limit, 40);
        let q = trimmed.as_str();
        let fts_hits = {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            let library_id = crate::libraries::active_library_id(&conn);
            if let Some(folder_id) = folder.as_ref() {
                crate::db::search_documents_filtered(
                    &conn,
                    q,
                    fetch,
                    Some(&library_id),
                    &crate::db::SearchFilter {
                        folder_id: Some(folder_id.clone()),
                        tag: None,
                        from_date: None,
                        to_date: None,
                        library_id: None,
                    },
                )?
            } else {
                search_documents_for_library(&conn, q, fetch, &library_id)?
            }
        };
        let embed_query = rewrite_query_for_embed(&sidecar, q);
        match sidecar.embed_text(&embed_query) {
            Ok((vector, model)) => {
                let conn = state.conn.lock().map_err(|e| e.to_string())?;
                let extra: Vec<String> =
                    fts_hits.iter().map(|hit| hit.document_id.clone()).collect();
                let mut semantic_hits = semantic_search_filtered(
                    &conn,
                    &vector,
                    fetch,
                    Some(&model),
                    Some(&extra),
                )
                .unwrap_or_default();
                if let Some(folder_id) = folder.as_ref() {
                    semantic_hits.retain(|hit| {
                        conn.query_row(
                            "SELECT folder_id FROM documents WHERE id = ?1",
                            [&hit.document_id],
                            |row| row.get::<_, Option<String>>(0),
                        )
                        .ok()
                        .flatten()
                        .as_deref()
                            == Some(folder_id.as_str())
                    });
                }
                let fused = fuse_search_hits(&fts_hits, &semantic_hits, fetch);
                rerank_search_hits(&conn, &vector, fused, Some(&model), limit)
            }
            Err(_) => fuse_search_hits(&fts_hits, &[], limit),
        }
    };

    let mut passages: Vec<Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "documentId": hit.document_id,
                "title": hit.title,
                "snippet": hit.snippet,
            })
        })
        .collect();
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        passages.extend(scribe_core::nlp::collect_library_memory_passages(
            &conn, &trimmed,
        ));
    }
    let passages = if let Some(messages) = context {
        let turns: Vec<ChatTurn> = messages
            .into_iter()
            .map(|message| ChatTurn {
                role: message.role,
                text: message.text,
            })
            .collect();
        merge_chat_memory_passages("__agent__", "Agent memory", json!(passages), &turns)
    } else {
        json!(passages)
    };
    let max_sentences = if passages.as_array().map(|items| items.len()).unwrap_or(0) > hits.len() {
        6
    } else {
        4
    };
    let (llm, want_stream) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let llm = llm_sidecar_options(&conn, "answer")?;
        let want_stream = stream.unwrap_or(false) && llm.is_some();
        (llm, want_stream)
    };
    let request_id = format!("ask-{}", Utc::now().timestamp_millis());
    let (progress_tx, progress_rx) = if want_stream {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        Some((tx, rx))
    } else {
        None
    }
    .map(|(tx, rx)| (Some(tx), Some(rx)))
    .unwrap_or((None, None));
    if let Some(rx) = progress_rx {
        let app_handle = app.clone();
        let rid = request_id.clone();
        std::thread::spawn(move || {
            while let Ok(text) = rx.recv() {
                let _ = app_handle.emit(
                    "nlp-llm-chunk",
                    NlpLlmChunkEvent {
                        request_id: rid.clone(),
                        text,
                        done: false,
                    },
                );
            }
        });
    }
    let result = sidecar.library_answer_scoped_with_options_progress(
        &trimmed,
        passages,
        max_sentences,
        "library",
        None,
        llm,
        progress_tx,
        want_stream,
    )?;
    if want_stream {
        let _ = app.emit(
            "nlp-llm-chunk",
            NlpLlmChunkEvent {
                request_id,
                text: String::new(),
                done: true,
            },
        );
    }
    let citations = result
        .get("citations")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(LibraryChatCitation {
                        document_id: item.get("documentId")?.as_str()?.to_string(),
                        title: item
                            .get("title")
                            .and_then(|value| value.as_str())
                            .unwrap_or("Untitled")
                            .to_string(),
                        snippet: item
                            .get("snippet")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                        chunk_index: item
                            .get("chunkIndex")
                            .and_then(|value| value.as_i64())
                            .map(|value| value as i32),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| {
            hits.iter()
                .map(|hit| LibraryChatCitation {
                    document_id: hit.document_id.clone(),
                    title: hit.title.clone(),
                    snippet: hit.snippet.clone(),
                    chunk_index: hit.chunk_index,
                })
                .collect()
        });

    let answer = result
        .get("answer")
        .and_then(|value| value.as_str())
        .unwrap_or("Based on your notes: No matching passages were found in your indexed library.")
        .to_string();
    {
        let mapped: Vec<scribe_core::nlp::NlpCitation> = citations
            .iter()
            .map(|item| scribe_core::nlp::NlpCitation {
                document_id: item.document_id.clone(),
                title: item.title.clone(),
                snippet: item.snippet.clone(),
                score: None,
                chunk_index: item.chunk_index,
            })
            .collect();
        if let Ok(conn) = state.conn.lock() {
            let _ = scribe_core::nlp::persist_library_memory(&conn, &trimmed, &answer, &mapped);
        }
    }

    Ok(LibraryChatResult {
        answer,
        citations,
        followups: followups_from_sidecar(&result),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentAnswerContextMessage {
    pub role: String,
    pub text: String,
}

#[tauri::command]
pub fn nlp_document_answer(
    app: AppHandle,
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
    question: String,
    context: Option<Vec<DocumentAnswerContextMessage>>,
    stream: Option<bool>,
) -> Result<LibraryChatResult, String> {
    let trimmed = question.trim().to_string();
    if trimmed.is_empty() {
        return Err("libraryChat.emptyQuestion".to_string());
    }

    let (title, text, needs_index, answer_backend, llm) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("libraryChat.nlpDisabled".to_string());
        }
        if !sidecar.script_exists() {
            return Err("libraryChat.sidecarUnavailable".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;

        let (title, content_json): (String, String) = conn
            .query_row(
                "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                params![document_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "libraryChat.documentMissing".to_string())?;

        if content_is_vault_cipher(&content_json) {
            return Err(ERR_VAULT_NLP.to_string());
        }

        let text = document_index_text(&conn, &document_id, &title, &content_json);
        if text.trim().len() < 8 {
            return Err("libraryChat.documentEmpty".to_string());
        }
        let needs_index =
            scribe_core::nlp::document_needs_reindex(&conn, &sidecar, &document_id).unwrap_or(true);
        let answer_backend =
            scribe_core::nlp::resolve_answer_embed_backend(&conn, &sidecar).unwrap_or(None);
        let llm = llm_sidecar_options(&conn, "answer")?;
        (title, text, needs_index, answer_backend, llm)
    };

    if needs_index {
        let embedded = sidecar.embed_with_chunks(&text)?;
        let chunks: Vec<EmbeddingChunkInput> = embedded
            .chunks
            .into_iter()
            .map(|chunk| EmbeddingChunkInput {
                index: chunk.index,
                text: chunk.text,
                vector: chunk.vector,
            })
            .collect();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        upsert_embedding_with_chunks(
            &conn,
            &document_id,
            &embedded.vector,
            &chunks,
            &embedded.model,
            now_ts(),
        )?;
    }

    let ranked = match sidecar.embed_text(&trimmed) {
        Ok((vector, model)) => {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            rank_document_chunks(
                &conn,
                &document_id,
                &vector,
                scribe_core::nlp::DOCUMENT_EMBED_RANK_LIMIT,
                Some(&model),
            )
            .unwrap_or_default()
        }
        Err(_) => Vec::new(),
    };
    let passages = scribe_core::nlp::build_document_answer_passages(
        &document_id,
        &title,
        &text,
        &trimmed,
        &ranked,
    );

    let passages = if let Some(messages) = context {
        let turns: Vec<ChatTurn> = messages
            .into_iter()
            .map(|message| ChatTurn {
                role: message.role,
                text: message.text,
            })
            .collect();
        merge_chat_memory_passages(&document_id, &title, passages, &turns)
    } else {
        passages
    };
    let mut combined: Vec<Value> = passages.as_array().cloned().unwrap_or_default();
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        combined.extend(scribe_core::nlp::collect_document_memory_passages(
            &conn,
            &document_id,
        ));
    }
    let passages = json!(combined);

    let want_stream = stream.unwrap_or(false) && llm.is_some();
    let request_id = format!("ask-{}", Utc::now().timestamp_millis());
    let (progress_tx, progress_rx) = if want_stream {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        Some((tx, rx))
    } else {
        None
    }
    .map(|(tx, rx)| (Some(tx), Some(rx)))
    .unwrap_or((None, None));
    if let Some(rx) = progress_rx {
        let app_handle = app.clone();
        let rid = request_id.clone();
        std::thread::spawn(move || {
            while let Ok(text) = rx.recv() {
                let _ = app_handle.emit(
                    "nlp-llm-chunk",
                    NlpLlmChunkEvent {
                        request_id: rid.clone(),
                        text,
                        done: false,
                    },
                );
            }
        });
    }
    let result = sidecar.library_answer_scoped_with_options_progress(
        &trimmed,
        passages.clone(),
        8,
        "document",
        answer_backend.as_deref(),
        llm,
        progress_tx,
        want_stream,
    )?;
    if want_stream {
        let _ = app.emit(
            "nlp-llm-chunk",
            NlpLlmChunkEvent {
                request_id,
                text: String::new(),
                done: true,
            },
        );
    }
    let fallback_title = title.clone();
    let citations = result
        .get("citations")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let title = item
                        .get("title")
                        .and_then(|value| value.as_str())
                        .unwrap_or(fallback_title.as_str())
                        .to_string();
                    if is_chat_memory_citation_title(&title) {
                        return None;
                    }
                    Some(LibraryChatCitation {
                        document_id: item.get("documentId")?.as_str()?.to_string(),
                        title,
                        snippet: item
                            .get("snippet")
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_string(),
                        chunk_index: item
                            .get("chunkIndex")
                            .and_then(|value| value.as_i64())
                            .map(|value| value as i32),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| {
            passages
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let title = item
                        .get("title")
                        .and_then(|value| value.as_str())
                        .unwrap_or(title.as_str())
                        .to_string();
                    if is_chat_memory_citation_title(&title) {
                        return None;
                    }
                    Some(LibraryChatCitation {
                        document_id: document_id.clone(),
                        title,
                        snippet: item.get("snippet")?.as_str()?.to_string(),
                        chunk_index: item
                            .get("chunkIndex")
                            .and_then(|value| value.as_i64())
                            .map(|value| value as i32),
                    })
                })
                .take(4)
                .collect()
        });

    let answer = result
        .get("answer")
        .and_then(|value| value.as_str())
        .unwrap_or("Based on this document: No matching passages were found.")
        .to_string();
    if let Ok(conn) = state.conn.lock() {
        let _ = scribe_core::nlp::persist_document_memory(&conn, &document_id, &trimmed, &answer);
    }

    Ok(LibraryChatResult {
        answer,
        citations,
        followups: followups_from_sidecar(&result),
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiLinkSuggestion {
    pub phrase: String,
    pub document_id: String,
    pub title: String,
    pub score: f64,
    pub reason: String,
}

#[tauri::command]
pub fn nlp_suggest_wiki_links(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    document_id: String,
    limit: Option<i64>,
) -> Result<Vec<WikiLinkSuggestion>, String> {
    let (text, documents) = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;

        let (title, content_json): (String, String) = conn
            .query_row(
                "SELECT title, content_json FROM documents WHERE id = ?1 AND deleted_at IS NULL",
                params![document_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare(
                "SELECT id, title FROM documents
                 WHERE deleted_at IS NULL AND id != ?1
                 ORDER BY updated_at DESC
                 LIMIT 800",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![document_id], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        let documents = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        (
            format!("{title}\n{}", extract_search_text(&content_json)),
            documents,
        )
    };

    let result = sidecar.suggest_wiki_links(
        &text,
        json!(documents),
        limit.unwrap_or(8),
        Some(&document_id),
    )?;

    Ok(result
        .get("suggestions")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(WikiLinkSuggestion {
                        phrase: item.get("phrase")?.as_str()?.to_string(),
                        document_id: item.get("documentId")?.as_str()?.to_string(),
                        title: item.get("title")?.as_str()?.to_string(),
                        score: item.get("score")?.as_f64().unwrap_or(0.0),
                        reason: item
                            .get("reason")
                            .and_then(|value| value.as_str())
                            .unwrap_or("title_match")
                            .to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub document_id: Option<String>,
    pub document_title: Option<String>,
    pub text: String,
    pub kind: String,
    pub resolved_date: Option<String>,
}

#[tauri::command]
pub fn nlp_calendar_events(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    limit: Option<i64>,
    from_date: Option<String>,
    to_date: Option<String>,
) -> Result<Vec<CalendarEvent>, String> {
    let max_docs = limit.unwrap_or(80).clamp(1, 200);
    let documents = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if !is_nlp_enabled(&conn)? {
            return Err("NLP is disabled".to_string());
        }
        sync_sidecar_backend(&sidecar, &conn)?;

        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json FROM documents
                 WHERE deleted_at IS NULL
                 ORDER BY updated_at DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![max_docs], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        let mut docs = Vec::new();
        for row in rows {
            let (id, title, content_json) = row.map_err(|e| e.to_string())?;
            if content_is_vault_cipher(&content_json) {
                continue;
            }
            let text = extract_search_text(&content_json);
            if text.trim().is_empty() && title.trim().is_empty() {
                continue;
            }
            docs.push(json!({
                "id": id,
                "title": title,
                "text": text.chars().take(8_000).collect::<String>(),
            }));
        }
        docs
    };

    let result = sidecar.extract_dates_batch(json!(documents), 10)?;
    let from = from_date.as_deref().filter(|value| !value.is_empty());
    let to = to_date.as_deref().filter(|value| !value.is_empty());

    Ok(result
        .get("events")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let resolved = item
                        .get("resolvedDate")
                        .and_then(|value| value.as_str())
                        .map(str::to_string);
                    if let (Some(from), Some(day)) = (from, resolved.as_deref()) {
                        if day < from {
                            return None;
                        }
                    }
                    if let (Some(to), Some(day)) = (to, resolved.as_deref()) {
                        if day > to {
                            return None;
                        }
                    }
                    Some(CalendarEvent {
                        document_id: item
                            .get("documentId")
                            .and_then(|value| value.as_str())
                            .map(str::to_string),
                        document_title: item
                            .get("documentTitle")
                            .and_then(|value| value.as_str())
                            .map(str::to_string),
                        text: item.get("text")?.as_str()?.to_string(),
                        kind: item
                            .get("kind")
                            .and_then(|value| value.as_str())
                            .unwrap_or("absolute")
                            .to_string(),
                        resolved_date: resolved,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default())
}

#[tauri::command]
pub fn nlp_rewrite_selection(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    text: String,
    mode: Option<String>,
    custom_instruction: Option<String>,
) -> Result<NlpRewriteResult, String> {
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !is_nlp_enabled(&conn)? {
        return Err("NLP is disabled".to_string());
    }
    let mode = normalize_rewrite_mode(mode.as_deref());
    let llm = llm_sidecar_options(&conn, "rewrite")?;
    drop(conn);
    let res = sidecar.rewrite_selection_with_llm(
        &text,
        &mode,
        custom_instruction.as_deref(),
        llm,
    )?;
    Ok(parse_rewrite_result(&res, &mode, &text))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpSuggestContinuationInput {
    pub prefix: String,
    pub max_suggestions: Option<u32>,
    pub max_tokens: Option<u32>,
    pub prefer_rust: Option<bool>,
    pub exclude_document_id: Option<String>,
}

/// Suggest continuation phrases from the local library corpus (Python n-grams, Rust fallback).
#[tauri::command]
pub fn nlp_suggest_continuation(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpSuggestContinuationInput,
) -> Result<serde_json::Value, String> {
    let prefix = input.prefix;
    let max_suggestions = input.max_suggestions.unwrap_or(3).clamp(1, 5);
    let max_tokens = input.max_tokens.unwrap_or(16).clamp(1, 32);
    let prefer_rust = input.prefer_rust.unwrap_or(false);
    let exclude = input
        .exclude_document_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let corpus = {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let library_id = crate::libraries::active_library_id(&conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content_json FROM documents
                 WHERE deleted_at IS NULL AND library_id = ?1
                 ORDER BY updated_at DESC
                 LIMIT 48",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![library_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut texts = Vec::new();
        for row in rows {
            let (id, title, content_json) = row.map_err(|e| e.to_string())?;
            if exclude.is_some_and(|ex| ex == id) {
                continue;
            }
            if content_is_vault_cipher(&content_json) {
                continue;
            }
            let text = document_index_text(&conn, &id, &title, &content_json);
            if text.trim().chars().count() >= 24 {
                texts.push(text);
            }
        }
        texts
    };

    if !prefer_rust {
        let nlp_on = {
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            let enabled = is_nlp_enabled(&conn)?;
            if enabled {
                let _ = sync_sidecar_backend(&sidecar, &conn);
            }
            enabled
        };
        if nlp_on {
            if let Ok(value) = sidecar.suggest_continuation(
                &prefix,
                &corpus,
                max_suggestions as i64,
                max_tokens as i64,
            ) {
                return Ok(value);
            }
        }
    }

    let result = scribe_core::nlp::suggest_continuation(
        &prefix,
        &corpus,
        max_suggestions as usize,
        max_tokens as usize,
    );
    serde_json::to_value(result).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlpRenderUiSurfaceInput {
    pub surface: String,
    #[serde(default)]
    pub strings: Option<std::collections::HashMap<String, String>>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub short_version: Option<String>,
    #[serde(default)]
    pub recent: Option<Value>,
    #[serde(default)]
    pub fragment: Option<bool>,
    #[serde(default)]
    pub full_document: Option<bool>,
}

/// Render Scribe chrome HTML via the Python `python-ui` package (Local AI sidecar).
#[tauri::command]
pub fn nlp_render_ui_surface(
    state: State<'_, DbState>,
    sidecar: State<'_, NlpSidecar>,
    input: NlpRenderUiSurfaceInput,
) -> Result<Value, String> {
    if !nlp_is_enabled(&state) {
        return Err("Local AI is disabled — enable it to render Python UI surfaces".into());
    }
    let mut params = json!({
        "surface": input.surface,
        "version": input.version.unwrap_or_else(|| "5.5.3".into()),
    });
    if let Some(strings) = input.strings {
        params["strings"] = json!(strings);
    }
    if let Some(short) = input.short_version {
        params["shortVersion"] = json!(short);
    }
    if let Some(recent) = input.recent {
        params["recent"] = recent;
    }
    if let Some(fragment) = input.fragment {
        params["fragment"] = json!(fragment);
    }
    if let Some(full) = input.full_document {
        params["fullDocument"] = json!(full);
    }
    {
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let _ = sync_sidecar_backend(&sidecar, &conn);
    }
    sidecar.render_ui_surface(params)
}

