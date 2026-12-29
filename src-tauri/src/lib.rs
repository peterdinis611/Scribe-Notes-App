mod commands;
mod agent_db;
mod audit_db;
mod backup;
mod capture;
mod db;
mod websockets;
mod export;
mod images;
mod math;
mod libraries;
mod nlp;
mod pdf_native;
mod security;
mod storage;
mod storage_fs_api;
mod ui_host;

use agent_db::{init_agent_db, AgentDbState};
use audit_db::{init_audit_db, AuditDbState};
use db::{init_db, DbState};
use nlp::NlpSidecar;
use security::PathAccessGate;
use storage::DiskPersistQueue;
use tauri::{Emitter, Manager, RunEvent};

#[cfg(target_os = "macos")]
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
#[cfg(target_os = "macos")]
use tauri::tray::TrayIconBuilder;

fn install_terminal_logger() -> Result<(), String> {
    // Always print to the cargo / Tauri terminal via scribe-logging.
    // (tauri-plugin-log also registers a global logger — skip it to avoid conflicts.)
    scribe_logging::init_from_env()?;
    let level = scribe_logging::resolve_level_from_env();
    let nlp_debug = scribe_logging::nlp_debug_enabled();
    log::info!(
        target: "scribe.logging",
        "Scribe terminal logger ready · level={level} · nlp_debug={nlp_debug} · set SCRIBE_RUST_LOG / SCRIBE_DEBUG"
    );
    if level >= log::LevelFilter::Debug {
        log::debug!(target: "scribe.logging", "Verbose Rust logging on — quiet targets filtered to warn");
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Install before the Tauri builder so early host logs hit the cargo terminal.
    if let Err(error) = install_terminal_logger() {
        eprintln!("scribe-logging: {error}");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        // persisted-scope must come after fs so runtime FS/asset scopes survive restarts
        .plugin(tauri_plugin_persisted_scope::init())
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            use tauri::{DragDropEvent, WindowEvent};
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                if let Some(gate) = window.try_state::<PathAccessGate>() {
                    for path in paths {
                        gate.grant_from_picker(path);
                    }
                }
            }
        })
        .setup(|app| {
            #[cfg(desktop)]
            {
                app.handle().plugin(tauri_plugin_positioner::init())?;
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new().build(),
                )?;
            }

            #[cfg(mobile)]
            {
                app.handle()
                    .plugin(tauri_plugin_barcode_scanner::init())?;
            }

            let (conn, db_path) = init_db(&app.handle())?;
            let reconcile = storage::reconcile_storage(&app.handle(), &conn);
            if let Err(error) = reconcile {
                log::warn!("Storage reconcile on startup failed: {error}");
            }

            let persist_queue = DiskPersistQueue::spawn(db_path.clone());
            app.manage(DbState {
                conn: std::sync::Mutex::new(conn),
                persist_queue,
            });
            let agent_store = init_agent_db(&app.handle())?;
            app.manage(AgentDbState {
                store: std::sync::Mutex::new(agent_store),
            });
            let audit_store = init_audit_db(&app.handle())?;
            app.manage(AuditDbState {
                store: std::sync::Mutex::new(audit_store),
                admin_unlocked: std::sync::Mutex::new(false),
            });
            app.manage(PathAccessGate::new());
            app.manage(NlpSidecar::new(nlp::resolve_script_path(app.handle())));
            app.manage(scribe_core::nlp::UnlockedVaultIndex::new());
            app.manage(capture::CaptureServerState::new());
            app.manage(websockets::WebsocketServerState::new());
            app.manage(storage_fs_api::StorageFsServerState::new());
            app.manage(ui_host::UiHostState::default());

            let docs_watcher = storage::watch::spawn(app.handle().clone());
            app.manage(docs_watcher);
            let auto_backup = backup::spawn_auto_backup_scheduler(app.handle().clone());
            app.manage(auto_backup);

            #[cfg(target_os = "macos")]
            {
                let app_menu = SubmenuBuilder::new(app, "Scribe")
                    .about(Some(tauri::menu::AboutMetadata {
                        name: Some("Scribe 2.7".into()),
                        version: Some(env!("CARGO_PKG_VERSION").into()),
                        short_version: Some("2.7".into()),
                        copyright: Some("© 2026 Peter Dinis".into()),
                        ..Default::default()
                    }))
                    .separator()
                    .services()
                    .separator()
                    .hide()
                    .hide_others()
                    .separator()
                    .quit()
                    .build()?;

                // macOS routes Cmd+C/V/X/Z/A through the app menu bar — without Edit items
                // the webview never receives copy/paste/cut/undo shortcuts.
                let edit_menu = SubmenuBuilder::new(app, "Edit")
                    .undo()
                    .redo()
                    .separator()
                    .cut()
                    .copy()
                    .paste()
                    .separator()
                    .select_all()
                    .build()?;

                let quick_note = MenuItemBuilder::with_id("tray-quick-note", "Quick Note")
                    .build(app)?;
                let today_note =
                    MenuItemBuilder::with_id("tray-today-note", "Today's journal").build(app)?;
                let capture_clipboard = MenuItemBuilder::with_id(
                    "tray-capture-clipboard",
                    "Capture from clipboard",
                )
                .build(app)?;
                let voice_note =
                    MenuItemBuilder::with_id("tray-voice-note", "Voice note").build(app)?;
                let show_app = MenuItemBuilder::with_id("tray-show", "Show Scribe").build(app)?;
                let quit = PredefinedMenuItem::quit(app, Some("Quit"))?;

                let tray_menu = MenuBuilder::new(app)
                    .item(&quick_note)
                    .item(&today_note)
                    .item(&capture_clipboard)
                    .item(&voice_note)
                    .separator()
                    .item(&show_app)
                    .item(&quit)
                    .build()?;

                let tray_icon = app.default_window_icon().cloned();
                if let Some(icon) = tray_icon {
                    let _tray = TrayIconBuilder::new()
                        .icon(icon)
                        .menu(&tray_menu)
                        .tooltip("Scribe")
                        .on_tray_icon_event(|tray, event| {
                            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
                        })
                        .on_menu_event(|app, event| match event.id.as_ref() {
                            "tray-quick-note" => {
                                let _ = app.emit("tray-quick-note", ());
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            "tray-today-note" => {
                                let _ = app.emit("tray-today-note", ());
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            "tray-capture-clipboard" => {
                                let _ = app.emit("tray-capture-clipboard", ());
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            "tray-voice-note" => {
                                let _ = app.emit("tray-voice-note", ());
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            "tray-show" => {
                                if let Some(window) = app.get_webview_window("main") {
                                    let _ = window.show();
                                    let _ = window.set_focus();
                                }
                            }
                            _ => {}
                        })
                        .build(app)?;
                }

                let menu = MenuBuilder::new(app)
                    .item(&app_menu)
                    .item(&edit_menu)
                    .build()?;
                app.set_menu(menu)?;
            }

            // Open .scribe paths passed on the command line (Open With / double-click).
            for arg in std::env::args().skip(1) {
                if arg.starts_with('-') {
                    continue;
                }
                if arg.ends_with(".scribe") || arg.ends_with(".scribe.json") {
                    let _ = app.handle().emit("open-file", arg);
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::libraries::list_libraries,
            commands::libraries::create_library,
            commands::libraries::switch_library,
            commands::libraries::list_sync_conflicts,
            commands::libraries::resolve_sync_conflict,
            commands::libraries::list_manuscripts,
            commands::libraries::upsert_manuscript,
            commands::documents::list_documents,
            commands::documents::get_document,
            commands::documents::create_document,
            commands::documents::update_document,
            commands::documents::duplicate_document,
            commands::documents::delete_document,
            commands::documents::trash_documents,
            commands::documents::restore_document,
            commands::documents::restore_documents,
            commands::documents::rename_document,
            commands::documents::list_document_tags,
            commands::documents::merge_documents,
            commands::documents::purge_document,
            commands::documents::empty_trash,
            commands::documents::list_trashed_documents,
            commands::documents::set_document_favorite,
            commands::documents::set_document_pinned,
            commands::documents::set_document_tags,
            commands::documents::add_document_tag,
            commands::documents::remove_document_tag,
            commands::documents::list_backlinks,
            commands::documents::list_outgoing_links,
            commands::documents::library_find_replace,
            commands::documents::clear_all_documents,
            commands::comments::list_comment_threads,
            commands::comments::create_comment_thread,
            commands::comments::add_comment_reply,
            commands::comments::resolve_comment_thread,
            commands::comments::delete_comment_thread,
            commands::document_chat::list_document_chat_messages,
            commands::document_chat::append_document_chat_message,
            commands::document_chat::clear_document_chat_messages,
            commands::agent::list_agent_messages,
            commands::agent::append_agent_message,
            commands::agent::clear_agent_messages,
            commands::agent::get_agent_prefs,
            commands::agent::get_agent_schema_version,
            commands::agent::set_agent_prefs,
            commands::agent::list_agent_role_states,
            commands::agent::set_agent_role_states,
            commands::agent::list_agent_teachings,
            commands::agent::add_agent_teaching,
            commands::agent::remove_agent_teaching,
            commands::agent::clear_agent_teachings,
            commands::agent::append_agent_run,
            commands::agent::list_agent_runs,
            commands::agent::get_agent_db_path,
            commands::agent::send_agent_handoff,
            commands::agent::list_agent_handoffs,
            commands::agent::set_agent_handoff_status,
            commands::agent::parse_handoff_goal,
            commands::agent::apply_agent_optimize,
            commands::agent::is_quiet_hour_now,
            commands::agent::can_run_agent_budget,
            commands::agent::should_run_digest_now,
            commands::agent::should_catch_up_digest,
            commands::audit::get_audit_schema_version,
            commands::audit::get_audit_db_path,
            commands::audit::audit_admin_status,
            commands::audit::audit_admin_setup,
            commands::audit::audit_admin_unlock,
            commands::audit::audit_admin_lock,
            commands::audit::audit_admin_change_password,
            commands::audit::list_audit_events,
            commands::audit::get_audit_stats,
            commands::audit::export_audit_events_jsonl,
            commands::audit::purge_audit_events_before,
            commands::audit::set_audit_events_keep,
            commands::audit::clear_audit_events,
            commands::audit::audit_security_event,
            commands::audit::audit_canvas_event,
            commands::ui::get_ui_manifest,
            commands::ui::get_app_version_info,
            commands::ui::list_settings_section_ids,
            commands::ui::generate_random_theme,
            commands::ui::build_ics_calendar,
            commands::ui::fuzzy_rank_strings,
            ui_host::render_ui_surface_html,
            ui_host::open_ui_surface,
            ui_host::close_ui_surface,
            ui_host::ui_surface_event,
            commands::ui::color_for_tag,
            commands::ui::sanitize_snippet,
            commands::ui::color_for_export,
            commands::ui::flashcards_to_anki_tsv,
            commands::ui::flashcards_to_markdown,
            commands::ui::move_id_before,
            commands::ui::can_nest_folder,
            commands::ui::normalize_ui_skin,
            commands::ui::is_ui_skin,
            commands::ui::default_toast_settings,
            commands::ui::normalize_toast_settings,
            commands::ui::toast_settings_from_json,
            commands::ui::resolve_toast_duration,
            commands::ui::toast_position_class,
            commands::math::evaluate_math_expression,
            commands::math::compile_math_expression,
            commands::websockets::default_websocket_settings,
            commands::websockets::normalize_websocket_settings,
            commands::websockets::websocket_settings_from_json,
            commands::websockets::websocket_url,
            commands::websockets::websocket_channel_ids,
            commands::websockets::normalize_websocket_channels,
            commands::logging::logging_status,
            commands::logging::logging_settings,
            commands::logging::normalize_logging_settings,
            commands::logging::logging_settings_from_json,
            commands::logging::logging_write,
            commands::logging::logging_ping,
            commands::logging::logging_recent,
            commands::logging::logging_clear,
            commands::logging::logging_stats,
            commands::logging::logging_set_level,
            commands::logging::logging_scopes,
            commands::apis::apis_geocode,
            commands::apis::apis_weather,
            commands::apis::apis_wikipedia_summary,
            commands::apis::apis_wikidata_entity,
            commands::apis::apis_web_instant,
            commands::apis::apis_web_search,
            commands::apis::apis_open_library,
            commands::apis::apis_crossref,
            commands::apis::apis_fx_rates,
            commands::apis::apis_fx_convert,
            commands::apis::apis_country,
            commands::apis::apis_timezone,
            commands::apis::apis_openverse,
            commands::apis::apis_wayback,
            commands::apis::apis_pubmed,
            commands::apis::apis_semantic_scholar,
            commands::apis::apis_musicbrainz,
            commands::apis::apis_musicbrainz_cover,
            commands::apis::apis_transit_plan,
            commands::apis::apis_food_product,
            commands::apis::apis_food_search,
            commands::apis::apis_inaturalist_taxa,
            commands::apis::apis_inaturalist_nearby,
            commands::apis::apis_overpass_pois,
            commands::apis::apis_sun_times,
            commands::apis::apis_tide_stations,
            commands::apis::apis_tide_predictions,
            commands::apis::apis_nager_holidays,
            commands::apis::apis_mealdb_search,
            commands::apis::apis_mealdb_random,
            commands::apis::apis_dictionary,
            commands::apis::apis_datamuse_synonyms,
            commands::apis::apis_datamuse_means_like,
            commands::apis::apis_openalex,
            commands::apis::apis_arxiv,
            commands::apis::apis_unpaywall,
            commands::apis::apis_oembed,
            commands::apis::apis_met_search,
            commands::apis::apis_osrm_route,
            commands::apis::apis_vies_check,
            commands::apis::apis_quotable,
            commands::apis::apis_photon,
            commands::apis::apis_air_quality,
            commands::apis::apis_languagetool,
            commands::apis::apis_libretranslate,
            commands::apis::apis_europeana,
            commands::apis::apis_rijksmuseum,
            commands::apis::apis_vatcomply_check,
            commands::apis::apis_vatcomply_rate,
            commands::apis::apis_opencitations,
            commands::apis::apis_freesound,
            commands::apis::apis_podcasts,
            commands::ui::document_matches_smart_filter,
            commands::ui::filter_documents_by_smart_filter_ui,
            commands::ui::clamp_sidebar_width,
            commands::ui::clamp_editor_panel_width,
            commands::ui::next_editor_panel_width_on_double_click,
            commands::ui::hotkey_to_display_keys,
            commands::ui::parse_ui_tag,
            commands::ui::document_matches_meta_filters_ui,
            commands::ui::resolve_page_layout_ui,
            commands::ui::tiptap_json_to_markdown_ui,
            commands::ui::flatten_folders_for_picker_ui,
            commands::ui::filter_diff_lines_ui,
            commands::ui::filter_side_by_side_ui,
            commands::ui::analyze_graph_density_ui,
            commands::ui::is_untitled_orphan_title_ui,
            commands::ui::to_global_shortcut_accelerator_ui,
            commands::ui::compute_journal_streak_ui,
            commands::ui::format_week_key_ui,
            commands::ui::current_week_range_ui,
            commands::ui::build_revision_compare_options_ui,
            commands::ui::normalize_compare_pair_ui,
            commands::ui::bump_semver_ui,
            commands::ui::compare_semver_ui,
            commands::ui::parse_template_pack_ui,
            commands::ui::serialize_template_pack_ui,
            commands::ui::generate_lorem_ipsum_ui,
            commands::ui::sanitize_file_name_ui,
            commands::ui::locale_section_groups_ui,
            commands::ui::ui_font_presets_ui,
            commands::ui::extract_title_from_content_ui,
            commands::ui::count_words_ui,
            commands::ui::count_characters_ui,
            commands::ui::collect_headings_from_json_ui,
            commands::ui::plain_text_to_content_json_ui,
            commands::ui::title_from_html_ui,
            commands::ui::validate_snippet_input_ui,
            commands::video::is_video_url_ui,
            commands::video::video_provider_label_ui,
            commands::video::video_export_embed_ui,
            commands::video::extract_youtube_id_ui,
            commands::video::extract_vimeo_id_ui,
            commands::video::detect_video_provider_ui,
            commands::video::normalize_video_src_ui,
            commands::video::inspect_video_ui,
            commands::video::extract_start_seconds_ui,
            commands::video::video_thumbnail_url_ui,
            commands::video::extract_provider_id_ui,
            commands::video::parse_video_fence_ui,
            commands::video::video_to_markdown_fence_ui,
            commands::video::render_video_figure_html_ui,
            commands::video::collect_videos_from_tiptap_ui,
            commands::video_library::pick_local_video,
            commands::video_library::import_local_video,
            commands::video_library::list_library_videos_cmd,
            commands::video_library::get_library_video_cmd,
            commands::video_library::delete_library_video_cmd,
            commands::video_library::probe_library_video,
            commands::video_library::generate_library_video_thumbnail,
            commands::video_library::transcribe_library_video,
            commands::video_library::library_video_playback_path,
            commands::ui::document_style_presets_ui,
            commands::ui::apply_document_style_preset_ui,
            commands::ui::parse_canvas_document_ui,
            commands::ui::serialize_canvas_document_ui,
            commands::ui::promote_markdown_special_blocks_ui,
            commands::ui::collect_markdown_heading_outline_ui,
            commands::ui::parse_map_spec_ui,
            commands::ui::import_title_from_path_ui,
            commands::ui::is_pages_path_ui,
            commands::ui::is_numbers_path_ui,
            commands::ui::is_keynote_path_ui,
            commands::ui::theme_preset_ids_ui,
            commands::ui::suggest_orphan_links_ui,
            commands::ui::resolve_color_ui,
            commands::ui::asset_kind_ui,
            commands::ui::format_bytes_ui,
            commands::ui::is_orphan_asset_ui,
            commands::ui::filter_library_assets_ui,
            commands::ui::library_asset_kind_filters_ui,
            commands::ui::merge_duplicate_content_ui,
            commands::ui::flatten_library_ui,
            commands::ui::estimate_flat_item_size_ui,
            commands::ui::parse_custom_locale_pack_ui,
            commands::ui::normalize_locale_code_ui,
            commands::ui::pdf_highlights_to_content_json_ui,
            commands::ui::map_to_tiptap_highlight_ui,
            commands::ui::create_custom_template_ui,
            commands::ui::parse_stored_custom_templates_ui,
            commands::ui::cards_to_nodes_ui,
            commands::ui::canvas_edges_to_flow_ui,
            commands::ui::flow_to_canvas_document_ui,
            commands::ui::resolve_panel_widths_ui,
            commands::ui::clamp_toc_rail_width_ui,
            commands::ui::plan_theme_application_ui,
            commands::ui::resolve_theme_colors_ui,
            commands::ui::is_dark_color_ui,
            commands::ui::build_header_footer_lines_ui,
            commands::ui::resolve_header_footer_template_ui,
            commands::ui::format_export_date_ui,
            commands::ui::build_document_ask_questions_ui,
            commands::ui::build_document_ask_actions_ui,
            commands::ui::list_agent_roles_ui,
            commands::ui::list_agent_recipes_ui,
            commands::ui::filter_tools_by_agents_ui,
            commands::ui::preferred_tools_for_role_ui,
            commands::ui::suggest_followup_recipes_ui,
            commands::ui::pick_canvas_template_id_ui,
            commands::ui::strip_answer_markdown_ui,
            commands::ui::title_from_markdown_ui,
            commands::ui::build_agent_goal_chips_ui,
            commands::ui::build_agent_tool_options_ui,
            commands::ui::build_document_content_css_ui,
            commands::ui::build_watermark_css_ui,
            commands::ui::document_tiptap_css_ui,
            commands::ui::document_highlight_css_ui,
            commands::ui::pdf_capture_css_ui,
            commands::folders::list_folders,
            commands::folders::create_folder,
            commands::folders::rename_folder,
            commands::folders::delete_folder,
            commands::folders::trash_folder_documents,
            commands::folders::move_folder,
            commands::folders::move_document_to_folder,
            commands::folders::move_documents_to_folder,
            commands::folders::set_folder_pinned,
            commands::folders::set_folder_appearance,
            commands::folders::set_folder_archived,
            commands::folders::reorder_folders,
            commands::folders::folder_stats,
            commands::folders::folder_document_counts,
            commands::folders::duplicate_folder_structure,
            commands::templates::list_custom_template_categories,
            commands::templates::create_custom_template_category,
            commands::templates::delete_custom_template_category,
            commands::templates::list_custom_templates,
            commands::templates::create_custom_template,
            commands::templates::update_custom_template,
            commands::templates::delete_custom_template,
            commands::search::search_documents,
            commands::nlp::nlp_status,
            commands::nlp::nlp_set_enabled,
            commands::nlp::nlp_semantic_search,
            commands::nlp::nlp_search,
            commands::nlp::nlp_index_document,
            commands::nlp::nlp_index_all,
            commands::nlp::nlp_cancel,
            commands::nlp::nlp_vault_index_put,
            commands::nlp::nlp_vault_index_remove,
            commands::nlp::nlp_vault_index_clear_folder,
            commands::nlp::nlp_journal_summary,
            commands::nlp::nlp_suggest_tags,
            commands::nlp::nlp_library_report,
            commands::nlp::nlp_similar_documents,
            commands::nlp::nlp_document_tasks,
            commands::nlp::nlp_journal_tasks,
            commands::nlp::nlp_list_open_tasks,
            commands::nlp::nlp_set_embed_backend,
            commands::nlp::nlp_set_answer_backend,
            commands::nlp::nlp_set_llm_prefs,
            commands::nlp::nlp_llm_status,
            commands::nlp::nlp_llm_complete,
            commands::nlp::nlp_document_analysis,
            commands::nlp::nlp_analyze_plaintext,
            commands::nlp::nlp_generate_placeholder,
            commands::nlp::nlp_find_duplicates,
            commands::nlp::nlp_suggest_title,
            commands::nlp::nlp_summarize_diff,
            commands::nlp::nlp_analyze_revision_diff,
            commands::nlp::nlp_extract_flashcards,
            commands::nlp::nlp_check_terminology,
            commands::nlp::nlp_extract_takeaways,
            commands::nlp::nlp_writing_coach,
            commands::nlp::nlp_outline_quiz,
            commands::nlp::nlp_meeting_notes_pack,
            commands::nlp::nlp_section_summaries,
            commands::nlp::nlp_extract_decisions,
            commands::nlp::nlp_extract_quotes,
            commands::nlp::nlp_detect_pii,
            commands::nlp::nlp_rank_tasks,
            commands::nlp::nlp_contradiction_hints,
            commands::nlp::nlp_extract_commitments,
            commands::nlp::nlp_forward_plan,
            commands::nlp::nlp_reading_plan,
            commands::nlp::nlp_roadmap,
            commands::nlp::nlp_note_pulse,
            commands::nlp::nlp_extract_mentions,
            commands::nlp::nlp_open_loops,
            commands::nlp::nlp_tone_pack,
            commands::nlp::nlp_render_ui_surface,
            commands::nlp::nlp_files_list,
            commands::nlp::nlp_files_read_text,
            commands::nlp::nlp_files_search,
            commands::nlp::nlp_files_summarize,
            commands::nlp::nlp_files_answer,
            commands::nlp::nlp_files_index,
            commands::nlp::nlp_summarize,
            commands::nlp::nlp_explain_selection,
            commands::nlp::nlp_code_brief,
            commands::nlp::nlp_simplify,
            commands::nlp::nlp_action_items,
            commands::nlp::nlp_glossary,
            commands::nlp::nlp_compare_notes,
            commands::nlp::nlp_plan_agent_goal,
            commands::nlp::nlp_agent_document_brief,
            commands::nlp::nlp_citation_pack,
            commands::nlp::nlp_rewrite_query,
            commands::nlp::nlp_plan_tools,
            commands::nlp::nlp_build_prompt,
            commands::nlp::nlp_check_terminology_library,
            commands::nlp::nlp_template_fill_hints,
            commands::nlp::nlp_spellcheck,
            commands::nlp::nlp_grammar_check,
            commands::nlp::nlp_library_answer,
            commands::nlp::nlp_document_answer,
            commands::nlp::nlp_suggest_wiki_links,
            commands::nlp::nlp_rewrite_selection,
            commands::nlp::nlp_suggest_continuation,
            commands::nlp::nlp_calendar_events,
            commands::ocr::extract_image_ocr,
            commands::ocr::extract_image_ocr_base64,
            commands::ocr::save_document_ocr,
            commands::smart_folders::list_smart_folders,
            commands::smart_folders::upsert_smart_folder,
            commands::smart_folders::delete_smart_folder,
            commands::smart_folders::evaluate_smart_folder,
            commands::revisions::list_document_revisions,
            commands::revisions::get_document_revision,
            commands::revisions::create_named_revision,
            commands::revisions::rename_document_revision,
            commands::revisions::restore_document_revision,
            commands::revisions::delete_document_revision,
            commands::storage::get_storage_settings,
            commands::storage::pick_documents_directory,
            commands::storage::reveal_in_finder,
            commands::storage::reveal_documents_directory,
            commands::storage::get_storage_disk_usage,
            commands::antivirus::antivirus_status,
            commands::antivirus::antivirus_self_test,
            commands::antivirus::antivirus_scan_path,
            commands::antivirus::antivirus_scan_storage_file,
            commands::antivirus::antivirus_scan_storage_tree,
            commands::antivirus::antivirus_check_storage_health,
            commands::antivirus::antivirus_quarantine_storage_file,
            commands::antivirus::antivirus_list_quarantine,
            commands::antivirus::antivirus_restore_quarantine,
            commands::antivirus::antivirus_purge_quarantine,
            commands::antivirus::antivirus_purge_all_quarantine,
            commands::antivirus::antivirus_quarantine_external_path,
            commands::antivirus::antivirus_pick_and_scan,
            commands::import_export::pick_and_grant_path,
            commands::import_export::pick_and_grant_save_path,
            commands::import_export::grant_dropped_paths,
            commands::import_export::read_text_file,
            commands::import_export::read_binary_file,
            commands::import_export::write_text_file,
            commands::import_export::pick_and_import_file,
            commands::import_export::pick_and_import_folder,
            commands::import_export::expand_import_paths,
            commands::import_export::import_file,
            commands::import_export::convert_text_file_to_tiptap,
            commands::import_export::pick_and_convert_text_files,
            commands::import_export::prepare_pages_import,
            commands::import_export::prepare_numbers_import,
            commands::import_export::prepare_keynote_import,
            commands::import_export::cleanup_temp_import_file,
            commands::import_export::export_document,
            commands::import_export::export_pdf_bytes,
            commands::native_pipeline::export_document_by_id,
            commands::native_pipeline::export_wiki_pack,
            commands::native_pipeline::publish_wiki_site,
            commands::native_pipeline::compile_documents,
            commands::native_pipeline::diff_document_revisions,
            commands::vault_crypto::vault_create_verifier,
            commands::vault_crypto::vault_verify_password,
            commands::vault_crypto::vault_encrypt_content,
            commands::vault_crypto::vault_decrypt_content,
            commands::vault_crypto::vault_is_cipher_json,
            commands::native_pipeline::diff_plain_texts,
            commands::native_pipeline::convert_tiptap,
            commands::native_pipeline::match_document_chat_intent,
            commands::native_pipeline::match_agent_intents,
            commands::native_pipeline::list_agent_slash_commands,
            commands::native_pipeline::filter_agent_slash_commands,
            commands::native_pipeline::parse_agent_slash,
            commands::native_pipeline::encode_phase_followup,
            commands::native_pipeline::decode_phase_followup,
            commands::native_pipeline::is_weak_agent_answer,
            commands::native_pipeline::normalize_plan_phases,
            commands::native_pipeline::phases_to_followups,
            commands::native_pipeline::parse_meta_tag,
            commands::native_pipeline::document_matches_meta_filters,
            commands::native_pipeline::render_document_html,
            commands::native_pipeline::render_tiptap_html,
            commands::native_pipeline::highlight_code,
            commands::native_pipeline::parse_aliases,
            commands::native_pipeline::add_alias_tag,
            commands::native_pipeline::document_matches_title_or_alias,
            commands::native_pipeline::parse_wiki_link_raw,
            commands::native_pipeline::format_wiki_link_render_text,
            commands::native_pipeline::find_wiki_ghost_match,
            commands::native_pipeline::agenda_bucket_for_due,
            commands::native_pipeline::group_tasks_by_agenda,
            commands::native_pipeline::extension_for_language,
            commands::native_pipeline::extract_first_code_block,
            pdf_native::render_html_to_pdf,
            pdf_native::print_html,
            commands::import_export::scan_scribe_files,
            commands::import_export::force_save_document,
            commands::import_export::normalize_clipboard_html,
            commands::images::save_document_image,
            commands::images::save_document_image_from_path,
            commands::images::pick_document_image_paths,
            commands::images::expand_dropped_image_paths,
            commands::images::remove_image_background,
            commands::images::convert_image_files,
            commands::images::list_library_assets,
            commands::images::delete_library_asset,
            commands::images::delete_library_asset_folder,
            commands::system::get_backend_stats,
            commands::system::flush_pending_writes,
            commands::system::reconcile_storage,
            commands::system::list_system_font_families,
            commands::links::list_link_graph,
            commands::links::list_wiki_health,
            commands::links::list_graph_hubs,
            commands::links::find_documents_by_title,
            commands::links::resolve_wiki_link,
            capture::capture_status,
            capture::capture_start,
            capture::capture_stop,
            websockets::websockets_status,
            websockets::websockets_start,
            websockets::websockets_stop,
            storage_fs_api::storage_fs_server_status,
            storage_fs_api::storage_fs_server_start,
            storage_fs_api::storage_fs_server_stop,
            storage_fs_api::storage_fs_server_rotate_token,
            storage_fs_api::storage_fs_server_refresh_token,
            backup::export_library_archive,
            backup::export_library_archive_to_dir,
            backup::get_default_auto_backup_dir,
            backup::import_library_archive,
            backup::get_auto_backup_config,
            backup::configure_auto_backup,
            backup::set_auto_backup_password,
            commands::system::set_documents_watch_enabled,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let RunEvent::Opened { urls } = event {
                for url in urls {
                    let as_str = url.to_string();
                    if as_str.starts_with("scribe://") {
                        let _ = app_handle.emit("open-deep-link", as_str);
                        continue;
                    }
                    let path = url
                        .to_file_path()
                        .ok()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| as_str.clone());
                    let lower = path.to_ascii_lowercase();
                    if lower.ends_with(".scribe")
                        || lower.ends_with(".scribe.json")
                        || lower.ends_with(".docx")
                        || lower.ends_with(".doc")
                        || lower.ends_with(".xlsx")
                        || lower.ends_with(".xlsm")
                        || lower.ends_with(".csv")
                        || lower.ends_with(".tsv")
                        || lower.ends_with(".odt")
                        || lower.ends_with(".ods")
                        || lower.ends_with(".html")
                        || lower.ends_with(".htm")
                        || lower.ends_with(".rtf")
                        || lower.ends_with(".epub")
                        || lower.ends_with(".pptx")
                        || lower.ends_with(".opml")
                        || lower.ends_with(".json")
                        || lower.ends_with(".rs")
                        || lower.ends_with(".py")
                        || lower.ends_with(".ts")
                        || lower.ends_with(".tsx")
                        || lower.ends_with(".js")
                        || lower.ends_with(".jsx")
                        || lower.ends_with(".go")
                        || lower.ends_with(".java")
                        || lower.ends_with(".toml")
                        || lower.ends_with(".yaml")
                        || lower.ends_with(".yml")
                        || lower.ends_with(".xml")
                        || lower.ends_with(".xsd")
                        || lower.ends_with(".xsl")
                        || lower.ends_with(".xslt")
                        || lower.ends_with(".rss")
                        || lower.ends_with(".atom")
                        || lower.ends_with(".plist")
                        || lower.ends_with(".pages")
                        || lower.ends_with(".numbers")
                        || lower.ends_with(".key")
                        || lower.ends_with(".md")
                        || lower.ends_with(".markdown")
                        || lower.ends_with(".txt")
                        || lower.ends_with("/dockerfile")
                        || lower.ends_with("\\dockerfile")
                        || lower == "dockerfile"
                    {
                        let _ = app_handle.emit("open-file", path);
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = (app_handle, event);
            }
        });
}
