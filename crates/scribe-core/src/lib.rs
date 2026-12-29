pub mod compile;
pub mod dates;
pub mod db;
pub mod db_crypto;
pub mod diff;
pub mod document_assets;
pub mod enhance;
pub mod file_antivirus;
pub mod file_import;
pub mod file_integrity;
pub mod html;
pub mod html_paste;
pub mod journal;
pub mod manuscripts;
pub mod nlp;
pub mod docx_import;
pub mod office_import;
pub mod markup_import;
pub mod pdf_import;
pub mod xml_import;
pub mod xml_safety;
pub mod config_outline;
pub mod rich_import;
pub mod source_code;
pub mod path;
pub mod plain_text;
pub mod store;
pub mod store_ext;
pub mod storage_fs;
pub mod syntax_highlight;
pub mod tags;
pub mod tasks;
pub mod tasks_agenda;
pub mod vault;
pub mod vault_crypto;
pub mod wiki;

pub use compile::merge_chapters;
pub use dates::{date_key_bounds, date_key_bounds_ms, extract_due_hint, parse_date_key};
pub use enhance::{
    decode_bytes, decode_bytes_detailed, enhance_status, fuzzy_extract, fuzzy_ratio, DecodedText,
    EnhanceStatus,
};
pub use file_antivirus::{
    decide_import_gate, detect_engine, gate_import_path, gate_import_tree, list_quarantine,
    probe_and_scan_path, purge_all_quarantine, purge_quarantine, quarantine_copy, quarantine_file,
    restore_quarantine, scan_bytes, scan_bytes_with, scan_directory, scan_path, scan_path_with,
    scan_paths, scan_tree, scan_tree_with, scanner_status, self_test, AntivirusEngine,
    AntivirusPolicy, AntivirusStatus, BatchScanReport, FileHealthReport, ImportGateAction,
    ImportGateDecision, QuarantineEntry, ScanOptions, ScanReport, ScanVerdict, SelfTestReport,
    ThreatHit, DEFAULT_SCAN_TIMEOUT_SECS, DEFAULT_TREE_SCAN_TIMEOUT_SECS, EICAR_TEST_STRING,
    QUARANTINE_DIR,
};
pub use file_import::{
    bytes_to_tiptap_note, collect_importable_files, detect_import_kind, import_title_from_path,
    CollectImportFilesOpts, ImportKind, DEFAULT_FOLDER_IMPORT_MAX_DEPTH,
    DEFAULT_FOLDER_IMPORT_MAX_FILES,
};
pub use file_integrity::{
    detect_kind, is_healthy, probe_bytes, probe_path, FileKind, IntegrityIssue, IntegrityReport,
    IntegrityStatus, MAX_PROBE_BYTES,
};
pub use diff::{
    build_side_by_side_from_lines, diff_lines, diff_words, DiffLine, DiffLineType, DiffResult,
    DiffSegment, DiffSegmentType, SideBySideCell, SideBySideCellKind, SideBySideRow,
};
pub use html::{escape_html, tiptap_to_html};
pub use syntax_highlight::{
    highlight_code_html, highlight_code_html_themed, list_syntax_names, supports_language,
};
pub use html_paste::{looks_like_dirty_html, normalize_clipboard_html, HtmlPasteResult};
pub use journal::{JournalNote, JournalSlot, JournalSummary, JournalSummaryInput};
pub use docx_import::{
    docx_bytes_to_tiptap, import_docx, looks_like_ole, materialize_docx_images, DocxImport,
};
pub use office_import::{
    csv_bytes_to_tiptap, csv_text_to_tiptap, extract_tables_from_tiptap, matrix_to_csv,
    tiptap_to_csv, xlsx_bytes_to_tiptap,
};
pub use markup_import::{
    adoc_text_to_tiptap, eml_text_to_tiptap, fountain_text_to_tiptap, ics_text_to_tiptap,
    is_markup_extension, markdown_to_tiptap, markup_bytes_to_tiptap, org_text_to_tiptap,
    rst_text_to_tiptap, wiki_text_to_tiptap,
};
pub use pdf_import::{pdf_bytes_to_tiptap, pdf_text_to_tiptap};
pub use xml_import::{
    is_xml_document_extension, xml_bytes_to_tiptap, xml_text_to_tiptap,
};
pub use config_outline::{
    json_text_to_outline_tiptap, jsonl_text_to_outline_tiptap, toml_text_to_outline_tiptap,
    yaml_text_to_outline_tiptap,
};
pub use rich_import::{
    epub_bytes_to_tiptap, html_bytes_to_tiptap, html_text_to_tiptap, json_bytes_to_tiptap,
    json_text_to_tiptap, ods_bytes_to_tiptap, odt_bytes_to_tiptap, opml_bytes_to_tiptap,
    opml_text_to_tiptap, pptx_bytes_to_tiptap, rtf_bytes_to_tiptap, rtf_text_to_tiptap,
    tiptap_to_opml, tiptap_to_structured_json,
};
pub use source_code::{
    extension_for_language, extract_first_code_block, is_source_extension, language_from_extension,
    source_bytes_to_tiptap, source_path_to_tiptap, source_text_to_tiptap,
};
pub use tasks::DocumentTask;
pub use tasks_agenda::{
    agenda_bucket_for_due, group_tasks_by_agenda, local_now_ms_and_offset_east,
    parse_due_hint_ms, start_of_local_day_ms, AgendaBucket, AgendaBucketId,
};
pub use plain_text::{tiptap_to_markdown, tiptap_to_plain_text};
pub use vault_crypto::{
    create_vault_verifier, decrypt_content_json, encrypt_content_json, is_vault_cipher_json,
    verify_vault_password, VAULT_MARKER as VAULT_CRYPTO_MARKER,
};
pub use store::{search_library, sync_sidecar_backend};
pub use tags::{
    add_document_tag, document_matches_meta_filters, make_meta_tag, parse_meta_tag,
    remove_document_tag, IdTags, MetaFilters, ParsedTag, TagKind, STATUS_TAG_VALUES,
};
pub use document_assets::{
    document_assets_dir, duplicate_document_assets, remap_document_asset_paths,
};
pub use wiki::{
    add_alias_tag, attach_link_suggestions, collect_wiki_neighborhood,
    document_matches_title_or_alias, find_documents_by_title, find_wiki_ghost_match,
    format_wiki_link_render_text, list_graph_hubs, list_orphan_documents, list_stub_documents,
    list_unresolved_wiki_links, parse_aliases, parse_wiki_link_raw, resolve_wiki_link_in_document,
    wiki_health, GraphHub, OrphanDocument, ParsedWikiLink, ResolveWikiLinkResult, StubDocument,
    TitleMatch, UnresolvedWikiLink, WikiGhostCandidate, WikiGhostMatch, WikiHealth,
    WikiNeighborhood,
};
pub use manuscripts::{list_manuscripts, upsert_manuscript, ManuscriptRecord};
pub use store_ext::{
    delete_smart_folder_in_conn, evaluate_smart_folder_in_conn, extract_plain_library_archive,
    list_smart_folders_in_conn, upsert_smart_folder_in_conn, write_library_archive, BackupExportResult,
    BackupImportResult, BackupInfo, BackupManifest, SmartFolderEval, SmartFolderMatch,
    SmartFolderRecord,
};
pub use vault::{
    content_is_vault_cipher, document_is_vault, require_document_not_vault, vault_document_ids_among,
    McpVaultScope, ERR_VAULT_DENIED, ERR_VAULT_NLP, VAULT_CONTENT_MARKER,
};
pub use nlp::{
    decode_phase_followup, encode_phase_followup, filter_agent_slash_commands,
    is_phase_followup, is_weak_agent_answer, list_agent_slash_commands, match_agent_intents,
    match_document_chat_intent, normalize_plan_phases, now_tools_from_phases, parse_agent_slash,
    phases_to_followups, AgentPhaseWhen, AgentPlanPhase, AgentSlashCommandDef, ParsedAgentSlash,
    PHASE_PREFIX,
};
