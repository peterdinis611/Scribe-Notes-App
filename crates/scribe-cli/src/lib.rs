//! Local commands against the same `scribe.db` the desktop app uses.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use scribe_core::store::{open_library, ScribeStore};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Parser)]
#[command(
    name = "scribe",
    version,
    about = "Read and write the local Scribe library"
)]
struct Cli {
    /// Database file. Defaults to the desktop app's scribe.db, or SCRIBE_DB_PATH.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Show which library this process opens.
    Status,
    /// List notes in the active library, newest first.
    List {
        /// Only notes in this folder id.
        #[arg(long)]
        folder: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Print one note as plain text.
    Show {
        id: String,
        /// Include the TipTap document JSON.
        #[arg(long)]
        raw: bool,
    },
    /// Full-text search. Does not start the Local AI sidecar.
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Create a note from plain text. With no --body, a pipe supplies the text.
    New {
        #[arg(long)]
        title: String,
        /// Plain text body. Wiki links like [[Title]] resolve when the target exists.
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        folder: Option<String>,
    },
    /// Print a note, or write it to a file.
    Export {
        id: String,
        /// `md`, `plain`, `html`, `docx`, `epub`, `html-zip`, or `pages`.
        #[arg(long, default_value = "md")]
        format: String,
        /// File to write. Without it, only `md` and `plain` print to stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Append paragraphs to a note.
    Append {
        id: String,
        #[arg(long)]
        text: String,
    },
    /// List the trash, or move a note into it.
    Trash {
        #[arg(long, default_value_t = 50)]
        limit: i64,
        #[command(subcommand)]
        action: Option<TrashAction>,
    },
    /// Restore a note from the trash.
    Restore { id: String },
    /// Open today's journal. --text appends a paragraph.
    Today {
        #[arg(long)]
        text: Option<String>,
        /// YYYY-MM-DD. Defaults to today.
        #[arg(long)]
        date: Option<String>,
        /// day, morning, or evening.
        #[arg(long, default_value = "day")]
        slot: String,
    },
    /// Check, uncheck, or toggle a task whose label matches exactly.
    Task {
        id: String,
        text: String,
        /// Mark the task done.
        #[arg(long, conflicts_with = "open")]
        done: bool,
        /// Mark the task open.
        #[arg(long, conflicts_with = "done")]
        open: bool,
    },
    /// List folders, or create one.
    Folders {
        #[command(subcommand)]
        action: Option<FolderAction>,
    },
    /// List tags and how many notes use them.
    Tags,
    /// Evaluate a math expression (`scribe-math`). No DB required.
    Math {
        /// Expression or multi-line script (math.js-compatible subset).
        expression: String,
    },
    /// List favorite notes.
    Favorites {
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// List pinned notes.
    Pinned {
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// List libraries and which one is active.
    Libraries,
    /// Rename a note.
    Rename {
        id: String,
        #[arg(long)]
        title: String,
    },
    /// Mark a note as favorite (`--off` to clear).
    Favorite {
        id: String,
        #[arg(long)]
        off: bool,
    },
    /// Pin a note (`--off` to unpin).
    Pin {
        id: String,
        #[arg(long)]
        off: bool,
    },
    /// Move a note into a folder. Omit `--folder` to move to the library root.
    Move {
        id: String,
        #[arg(long)]
        folder: Option<String>,
    },
    /// Wiki backlinks (default) or outgoing `[[links]]` for a note.
    Links {
        id: String,
        /// List notes this document links TO.
        #[arg(long)]
        outgoing: bool,
    },
    /// Add, remove, or replace tags on a note.
    Tag {
        id: String,
        #[command(subcommand)]
        action: TagAction,
    },
    /// Find notes whose title matches a string (case-insensitive).
    Find {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// List notes that have an exact tag.
    Tagged {
        tag: String,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Duplicate a note (and its assets).
    Duplicate {
        id: String,
        #[arg(long)]
        title: Option<String>,
    },
    /// List revision snapshots for a note.
    Revisions {
        id: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Print one revision snapshot as plain text.
    Revision {
        id: String,
        /// Include TipTap JSON.
        #[arg(long)]
        raw: bool,
    },
    /// Restore a note to a revision snapshot.
    RestoreRevision { id: String },
    /// List comment threads on a note, or search comments across the library.
    Comments {
        /// Document id. Omit when `--search` is set.
        id: Option<String>,
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// List saved smart folders (query rules).
    SmartFolders,
    /// List manuscripts (compiled chapter sets).
    Manuscripts,
}

#[derive(Debug, Clone, Subcommand)]
pub enum TrashAction {
    /// Move a note into the trash.
    Put { id: String },
    /// Permanently delete a trashed note.
    Purge { id: String },
    /// Permanently delete every note in the trash.
    Empty,
}

#[derive(Debug, Clone, Subcommand)]
pub enum TagAction {
    /// Add a tag (keeps existing tags).
    Add { tag: String },
    /// Remove a tag.
    Remove { tag: String },
    /// Replace all tags. Repeat `--tag`.
    Set {
        #[arg(long = "tag")]
        tags: Vec<String>,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum FolderAction {
    /// Create a folder in the active library.
    New {
        #[arg(long)]
        name: String,
        #[arg(long)]
        parent: Option<String>,
    },
    /// Rename a folder.
    Rename {
        id: String,
        #[arg(long)]
        name: String,
    },
    /// Pin a folder (`--off` to unpin).
    Pin {
        id: String,
        #[arg(long)]
        off: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Request {
    pub db: Option<PathBuf>,
    pub json: bool,
    pub command: Command,
}

impl Command {
    fn needs_write(&self) -> bool {
        matches!(
            self,
            Command::New { .. }
                | Command::Append { .. }
                | Command::Restore { .. }
                | Command::Today { .. }
                | Command::Task { .. }
                | Command::Rename { .. }
                | Command::Favorite { .. }
                | Command::Pin { .. }
                | Command::Move { .. }
                | Command::Tag { .. }
                | Command::Duplicate { .. }
                | Command::RestoreRevision { .. }
                | Command::Trash {
                    action: Some(
                        TrashAction::Put { .. } | TrashAction::Purge { .. } | TrashAction::Empty
                    ),
                    ..
                }
                | Command::Folders {
                    action: Some(
                        FolderAction::New { .. }
                            | FolderAction::Rename { .. }
                            | FolderAction::Pin { .. }
                    )
                }
        )
    }
}

pub fn run() -> Result<(), String> {
    let mut cli = Cli::parse();
    if let Command::New { body, .. } = &mut cli.command {
        if body.is_none() {
            *body = read_piped_text()?;
        }
    }
    if let Command::Math { expression } = &mut cli.command {
        if expression.trim().is_empty() {
            if let Some(piped) = read_piped_text()? {
                *expression = piped;
            }
        }
        let text = render_math(expression, cli.json)?;
        print!("{text}");
        if !text.is_empty() && !text.ends_with('\n') {
            println!();
        }
        return Ok(());
    }
    let text = execute(&cli.into_request())?;
    print!("{text}");
    if !text.is_empty() && !text.ends_with('\n') {
        println!();
    }
    Ok(())
}

fn render_math(expression: &str, as_json: bool) -> Result<String, String> {
    let evaluation = scribe_math::evaluate(expression);
    if as_json {
        return serde_json::to_string_pretty(&evaluation).map_err(|e| e.to_string());
    }
    if evaluation.ok {
        Ok(evaluation
            .result
            .unwrap_or_else(|| "undefined".to_string()))
    } else {
        Err(evaluation
            .error
            .unwrap_or_else(|| "Invalid expression".to_string()))
    }
}

impl Cli {
    fn into_request(self) -> Request {
        Request {
            db: self.db,
            json: self.json,
            command: self.command,
        }
    }
}

pub fn execute(request: &Request) -> Result<String, String> {
    let opened = open_library(request.db.clone(), request.command.needs_write())?;
    dispatch(&opened.store, opened.db_path.display().to_string(), request)
}

fn dispatch(store: &ScribeStore, db_path: String, request: &Request) -> Result<String, String> {
    match &request.command {
        Command::Status => render_status(store, &db_path, request.json),
        Command::List { folder, limit } => {
            let notes = store.list_documents(folder.as_deref(), Some(*limit))?;
            if request.json {
                return to_json(&notes);
            }
            if notes.is_empty() {
                return Ok("no notes\n".to_string());
            }
            Ok(notes
                .iter()
                .map(|note| format!("{}\t{}", note.id, note.title))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n")
        }
        Command::Show { id, raw } => {
            let note = store
                .get_document(id, *raw)?
                .ok_or_else(|| format!("note not found: {id}"))?;
            if request.json {
                return to_json(&note);
            }
            let mut text = format!("{}\n{}\n", note.title, note.id);
            if !note.tags.is_empty() {
                text.push_str(&format!("tags: {}\n", note.tags.join(", ")));
            }
            text.push('\n');
            text.push_str(note.plain_text.trim_end());
            text.push('\n');
            if let Some(raw_json) = note.content_json.as_deref() {
                text.push_str("\n---\n");
                text.push_str(raw_json);
                text.push('\n');
            }
            Ok(text)
        }
        Command::Search { query, limit } => {
            let hits = store.search_documents_fts(query, *limit)?;
            if request.json {
                return to_json(&hits);
            }
            if hits.is_empty() {
                return Ok("no matches\n".to_string());
            }
            Ok(hits
                .iter()
                .map(|hit| {
                    format!(
                        "{}\t{}\n  {}",
                        hit.document_id,
                        hit.title,
                        hit.snippet.trim()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n")
        }
        Command::New {
            title,
            body,
            folder,
        } => {
            let note = store.create_note(title, body.as_deref(), folder.as_deref())?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("created {}\t{}\n", note.id, note.title))
        }
        Command::Export { id, format, out } => {
            export_note(store, id, format, out.as_deref(), request.json)
        }
        Command::Append { id, text } => {
            let note = store.append_to_note(id, text)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("appended {}\t{}\n", note.id, note.title))
        }
        Command::Trash {
            limit,
            action: None,
        } => {
            let notes = store.list_trashed_documents(*limit)?;
            if request.json {
                return to_json(&notes);
            }
            if notes.is_empty() {
                return Ok("trash is empty\n".to_string());
            }
            Ok(lines(
                notes
                    .iter()
                    .map(|note| format!("{}\t{}", note.id, note.title)),
            ))
        }
        Command::Trash {
            action: Some(TrashAction::Put { id }),
            ..
        } => {
            let note = store.trash_document(id)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("trashed {}\t{}\n", note.id, note.title))
        }
        Command::Trash {
            action: Some(TrashAction::Purge { id }),
            ..
        } => {
            let result = store.purge_document(id)?;
            if request.json {
                return to_json(&result);
            }
            Ok(format!("purged {}\n", result.id))
        }
        Command::Trash {
            action: Some(TrashAction::Empty),
            ..
        } => {
            let result = store.empty_trash()?;
            if request.json {
                return to_json(&result);
            }
            Ok(format!("emptied trash\t{}\n", result.purged))
        }
        Command::Restore { id } => {
            let note = store.restore_document(id)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("restored {}\t{}\n", note.id, note.title))
        }
        Command::Today { text, date, slot } => {
            let slot = scribe_core::store::JournalSlot::parse(Some(slot))?;
            let note = store.get_or_create_journal(slot, date.as_deref())?;
            let extra = text
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            if let Some(extra) = extra {
                store.append_to_note(&note.id, extra)?;
                if request.json {
                    return to_json(&json!({
                        "id": note.id,
                        "title": note.title,
                        "date": note.date,
                        "appended": extra,
                    }));
                }
                return Ok(format!("appended {}\t{}\n", note.id, note.title));
            }
            if request.json {
                return to_json(&note);
            }
            let verb = if note.created { "created" } else { "opened" };
            Ok(format!(
                "{verb} {}\t{}\t{}\n\n{}\n",
                note.date,
                note.id,
                note.title,
                note.plain_text.trim_end()
            ))
        }
        Command::Task {
            id,
            text,
            done,
            open,
        } => {
            let checked = match (*done, *open) {
                (true, false) => Some(true),
                (false, true) => Some(false),
                _ => None,
            };
            let task = store.toggle_task(id, text, checked)?;
            if request.json {
                return to_json(&task);
            }
            let state = if task.checked { "done" } else { "open" };
            Ok(format!("{state} {}\t{}\n", task.id, task.text))
        }
        Command::Folders { action: None } => {
            let folders = store.list_folders()?;
            if request.json {
                return to_json(&folders);
            }
            if folders.is_empty() {
                return Ok("no folders\n".to_string());
            }
            Ok(folders
                .iter()
                .map(|folder| format!("{}\t{}", folder.id, folder.name))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n")
        }
        Command::Folders {
            action: Some(FolderAction::New { name, parent }),
        } => {
            let folder = store.create_folder(name, parent.as_deref())?;
            if request.json {
                return to_json(&folder);
            }
            Ok(format!("created {}\t{}\n", folder.id, folder.name))
        }
        Command::Folders {
            action: Some(FolderAction::Rename { id, name }),
        } => {
            let folder = store.rename_folder(id, name)?;
            if request.json {
                return to_json(&folder);
            }
            Ok(format!("renamed {}\t{}\n", folder.id, folder.name))
        }
        Command::Folders {
            action: Some(FolderAction::Pin { id, off }),
        } => {
            let folder = store.set_folder_pinned(id, !*off)?;
            if request.json {
                return to_json(&folder);
            }
            let verb = if *off { "unpinned" } else { "pinned" };
            Ok(format!("{verb} {}\t{}\n", folder.id, folder.name))
        }
        Command::Tags => {
            let tags = store.list_tags()?;
            if request.json {
                return to_json(&tags);
            }
            if tags.is_empty() {
                return Ok("no tags\n".to_string());
            }
            Ok(tags
                .iter()
                .map(|tag| format!("{}\t{}", tag.count, tag.tag))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n")
        }
        Command::Math { expression } => render_math(expression, request.json),
        Command::Favorites { limit } => {
            render_summaries(&store.list_favorites(*limit)?, request.json, "no favorites")
        }
        Command::Pinned { limit } => {
            render_summaries(&store.list_pinned(*limit)?, request.json, "no pinned notes")
        }
        Command::Libraries => {
            let libraries = store.list_libraries()?;
            if request.json {
                return to_json(&libraries);
            }
            if libraries.is_empty() {
                return Ok("no libraries\n".to_string());
            }
            Ok(lines(libraries.iter().map(|lib| {
                let mark = if lib.is_active { "*" } else { " " };
                format!("{mark} {}\t{}", lib.id, lib.name)
            })))
        }
        Command::Rename { id, title } => {
            let note = store.rename_document(id, title)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("renamed {}\t{}\n", note.id, note.title))
        }
        Command::Favorite { id, off } => {
            let note = store.set_document_favorite(id, !*off)?;
            if request.json {
                return to_json(&note);
            }
            let verb = if *off { "unfavorited" } else { "favorited" };
            Ok(format!("{verb} {}\t{}\n", note.id, note.title))
        }
        Command::Pin { id, off } => {
            let note = store.set_document_pinned(id, !*off)?;
            if request.json {
                return to_json(&note);
            }
            let verb = if *off { "unpinned" } else { "pinned" };
            Ok(format!("{verb} {}\t{}\n", note.id, note.title))
        }
        Command::Move { id, folder } => {
            let moved = store.move_document_to_folder(id, folder.as_deref())?;
            if request.json {
                return to_json(&moved);
            }
            let dest = folder.as_deref().unwrap_or("root");
            Ok(format!("moved {id}\t{dest}\n"))
        }
        Command::Links { id, outgoing } => {
            let notes = if *outgoing {
                store.list_outgoing_links(id)?
            } else {
                store.list_backlinks(id)?
            };
            let empty = if *outgoing {
                "no outgoing links"
            } else {
                "no backlinks"
            };
            render_summaries(&notes, request.json, empty)
        }
        Command::Tag { id, action } => {
            let result = match action {
                TagAction::Add { tag } => store.add_document_tag(id, tag)?,
                TagAction::Remove { tag } => store.remove_document_tag(id, tag)?,
                TagAction::Set { tags } => store.set_document_tags(id, tags)?,
            };
            if request.json {
                return to_json(&result);
            }
            if result.tags.is_empty() {
                Ok(format!("tags {}\t(none)\n", result.id))
            } else {
                Ok(format!("tags {}\t{}\n", result.id, result.tags.join(", ")))
            }
        }
        Command::Find { query, limit } => {
            render_summaries(
                &store.find_documents_by_title(query, *limit)?,
                request.json,
                "no matches",
            )
        }
        Command::Tagged { tag, limit } => {
            render_summaries(
                &store.search_by_tag(tag, *limit)?,
                request.json,
                "no notes with that tag",
            )
        }
        Command::Duplicate { id, title } => {
            let copy = store.duplicate_document(id, title.as_deref())?;
            if request.json {
                return to_json(&copy);
            }
            Ok(format!("duplicated {}\t{}\n", copy.id, copy.title))
        }
        Command::Revisions { id, limit } => {
            let revisions = store.list_document_revisions(id, *limit)?;
            if request.json {
                return to_json(&revisions);
            }
            if revisions.is_empty() {
                return Ok("no revisions\n".to_string());
            }
            Ok(lines(revisions.iter().map(|rev| {
                let label = rev.label.as_deref().unwrap_or("-");
                format!("{}\t{}\t{}", rev.id, rev.title, label)
            })))
        }
        Command::Revision { id, raw } => {
            let rev = store
                .get_document_revision(id)?
                .ok_or_else(|| format!("revision not found: {id}"))?;
            if request.json {
                return to_json(&rev);
            }
            let mut text = format!("{}\n{}\n\n{}\n", rev.title, rev.id, rev.plain_text.trim_end());
            if *raw {
                text.push_str("\n---\n");
                text.push_str(&rev.content_json);
                text.push('\n');
            }
            Ok(text)
        }
        Command::RestoreRevision { id } => {
            let note = store.restore_document_revision(id)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("restored {}\t{}\n", note.id, note.title))
        }
        Command::Comments { id, search, limit } => {
            if let Some(query) = search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
                let hits = store.search_comments(query, *limit)?;
                if request.json {
                    return to_json(&hits);
                }
                if hits.is_empty() {
                    return Ok("no comments\n".to_string());
                }
                return Ok(lines(hits.iter().map(|hit| {
                    format!(
                        "{}\t{}\n  {}",
                        hit.document_id,
                        hit.document_title,
                        hit.body.trim()
                    )
                })));
            }
            let document_id = id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "comments needs a document id or --search QUERY".to_string())?;
            let threads = store.list_comment_threads(document_id)?;
            if request.json {
                return to_json(&threads);
            }
            if threads.is_empty() {
                return Ok("no comments\n".to_string());
            }
            Ok(lines(threads.iter().map(|thread| {
                let state = if thread.resolved { "resolved" } else { "open" };
                format!("{}\t{state}\t{}", thread.id, thread.quote.trim())
            })))
        }
        Command::SmartFolders => {
            let folders = store.list_smart_folders()?;
            if request.json {
                return to_json(&folders);
            }
            if folders.is_empty() {
                return Ok("no smart folders\n".to_string());
            }
            Ok(lines(folders.iter().map(|folder| {
                format!("{}\t{}\t{}", folder.id, folder.name, folder.query_rule)
            })))
        }
        Command::Manuscripts => {
            let manuscripts = store.list_manuscripts()?;
            if request.json {
                return to_json(&manuscripts);
            }
            if manuscripts.is_empty() {
                return Ok("no manuscripts\n".to_string());
            }
            Ok(lines(manuscripts.iter().map(|item| {
                format!(
                    "{}\t{}\t{} chapters",
                    item.id,
                    item.title,
                    item.chapter_ids.len()
                )
            })))
        }
    }
}

fn render_summaries(
    notes: &[scribe_core::store::DocumentSummary],
    json_out: bool,
    empty: &str,
) -> Result<String, String> {
    if json_out {
        return to_json(&notes);
    }
    if notes.is_empty() {
        return Ok(format!("{empty}\n"));
    }
    Ok(lines(
        notes
            .iter()
            .map(|note| format!("{}\t{}", note.id, note.title)),
    ))
}

fn render_status(store: &ScribeStore, db_path: &str, json_out: bool) -> Result<String, String> {
    let notes = store.list_documents(None, Some(200))?;
    let folders = store.list_folders()?;
    let note_count = if notes.len() == 200 {
        "200+".to_string()
    } else {
        notes.len().to_string()
    };
    let payload = json!({
        "db": db_path,
        "writable": store.is_writable(),
        "notes": note_count,
        "folders": folders.len(),
    });
    if json_out {
        return to_json(&payload);
    }
    Ok(format!(
        "db: {db_path}\nwritable: {}\nnotes: {note_count}\nfolders: {}\n",
        if store.is_writable() { "yes" } else { "no" },
        folders.len()
    ))
}

fn export_note(
    store: &ScribeStore,
    id: &str,
    format: &str,
    out: Option<&std::path::Path>,
    json_out: bool,
) -> Result<String, String> {
    let kind = export_kind(format)?;
    let Some(path) = out else {
        match kind {
            ExportKind::Markdown => return print_export(store, id, "markdown", json_out),
            ExportKind::Plain => return print_export(store, id, "plain", json_out),
            _ => {
                return Err(format!(
                    "{format} needs --out. stdout only prints md and plain."
                ))
            }
        }
    };

    let note = store
        .get_document(id, true)?
        .ok_or_else(|| format!("note not found: {id}"))?;
    let html = scribe_core::tiptap_to_html(
        note.content_json.as_deref().unwrap_or(""),
        &note.title,
        true,
    );
    match kind {
        ExportKind::Markdown => {
            let exported = store.export_document(id, "markdown")?;
            scribe_export::export_markdown(&exported.content, path)?;
        }
        ExportKind::Plain => {
            let exported = store.export_document(id, "plain")?;
            scribe_export::export_plain_text(&exported.content, path)?;
        }
        ExportKind::Html => scribe_export::export_html_file(&html, path)?,
        ExportKind::Docx => scribe_export::export_html_to_docx(&html, path)?,
        ExportKind::Epub => scribe_export::export_epub(&html, &note.title, path)?,
        ExportKind::HtmlZip => scribe_export::export_html_package(&html, &note.title, path)?,
        ExportKind::Pages => scribe_export::export_html_to_pages(&html, path)?,
    }
    if json_out {
        return to_json(&json!({
            "id": note.id,
            "title": note.title,
            "format": format,
            "path": path.display().to_string(),
        }));
    }
    Ok(format!("wrote {}\n", path.display()))
}

fn print_export(
    store: &ScribeStore,
    id: &str,
    format: &str,
    json_out: bool,
) -> Result<String, String> {
    let exported = store.export_document(id, format)?;
    if json_out {
        return to_json(&exported);
    }
    let mut content = exported.content;
    if !content.ends_with('\n') {
        content.push('\n');
    }
    Ok(content)
}

enum ExportKind {
    Markdown,
    Plain,
    Html,
    Docx,
    Epub,
    HtmlZip,
    Pages,
}

fn export_kind(format: &str) -> Result<ExportKind, String> {
    match format.trim().to_lowercase().as_str() {
        "md" | "markdown" => Ok(ExportKind::Markdown),
        "plain" | "txt" | "text" => Ok(ExportKind::Plain),
        "html" => Ok(ExportKind::Html),
        "docx" => Ok(ExportKind::Docx),
        "epub" => Ok(ExportKind::Epub),
        "html-zip" | "htmlzip" => Ok(ExportKind::HtmlZip),
        "pages" => Ok(ExportKind::Pages),
        other => Err(format!(
            "unknown export format: {other}. Use md, plain, html, docx, epub, html-zip, or pages."
        )),
    }
}

fn lines(rows: impl Iterator<Item = String>) -> String {
    let mut text = rows.collect::<Vec<_>>().join("\n");
    text.push('\n');
    text
}

/// `--body` wins. A pipe is used only when the flag is absent.
fn note_body(flag: Option<String>, piped: Option<String>) -> Option<String> {
    if flag.is_some() {
        return flag;
    }
    piped.filter(|text| !text.trim().is_empty())
}

fn read_piped_text() -> Result<Option<String>, String> {
    use std::io::{IsTerminal, Read};
    if std::io::stdin().is_terminal() {
        return Ok(None);
    }
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(|error| error.to_string())?;
    let text = buf.trim_end_matches(['\r', '\n']).to_string();
    Ok(note_body(None, Some(text)))
}

fn to_json(value: &impl Serialize) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("scribe-cli-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("scribe.db");
        std::fs::File::create(&path).expect("empty db file");
        path
    }

    fn request(db: PathBuf, command: Command) -> Request {
        Request {
            db: Some(db),
            json: false,
            command,
        }
    }

    #[test]
    fn missing_database_is_an_error() {
        let error = execute(&request(
            PathBuf::from("/tmp/scribe-cli-missing-library.db"),
            Command::Status,
        ))
        .expect_err("missing file");
        assert!(error.contains("not found"), "{error}");
    }

    #[test]
    fn create_list_show_search_and_append_round_trip() {
        let db = temp_db();
        let created = execute(&request(
            db.clone(),
            Command::New {
                title: "Market".into(),
                body: Some("buy oat milk".into()),
                folder: None,
            },
        ))
        .expect("create");
        let id = created
            .trim()
            .strip_prefix("created ")
            .and_then(|rest| rest.split('\t').next())
            .expect("id")
            .to_string();

        let listed = execute(&request(
            db.clone(),
            Command::List {
                folder: None,
                limit: 20,
            },
        ))
        .expect("list");
        assert!(listed.contains("Market"), "{listed}");

        let shown = execute(&request(
            db.clone(),
            Command::Show {
                id: id.clone(),
                raw: false,
            },
        ))
        .expect("show");
        assert!(shown.contains("buy oat milk"), "{shown}");

        let found = execute(&request(
            db.clone(),
            Command::Search {
                query: "oat".into(),
                limit: 10,
            },
        ))
        .expect("search");
        assert!(found.contains(&id), "{found}");

        execute(&request(
            db.clone(),
            Command::Append {
                id: id.clone(),
                text: "and bread".into(),
            },
        ))
        .expect("append");
        let shown =
            execute(&request(db.clone(), Command::Show { id, raw: false })).expect("show again");
        assert!(shown.contains("and bread"), "{shown}");

        let status = execute(&request(db, Command::Status)).expect("status");
        assert!(status.contains("writable: no"));
        assert!(status.contains("notes: 1"));
    }

    #[test]
    fn folder_create_shows_up_in_the_list() {
        let db = temp_db();
        let created = execute(&request(
            db.clone(),
            Command::Folders {
                action: Some(FolderAction::New {
                    name: "Inbox".into(),
                    parent: None,
                }),
            },
        ))
        .expect("folder");
        assert!(created.contains("Inbox"), "{created}");
        let listed = execute(&request(db, Command::Folders { action: None })).expect("folders");
        assert!(listed.contains("Inbox"), "{listed}");
    }

    #[test]
    fn flag_body_wins_over_a_pipe() {
        assert_eq!(
            note_body(Some("from flag".into()), Some("from pipe".into())).as_deref(),
            Some("from flag")
        );
        assert_eq!(note_body(None, Some("  \n".into())), None);
        assert_eq!(
            note_body(None, Some("from pipe\n".into())).as_deref(),
            Some("from pipe\n")
        );
    }

    #[test]
    fn export_prints_markdown_body() {
        let db = temp_db();
        let id = create_note(&db, "Market", "buy oat milk");
        let exported = execute(&request(
            db,
            Command::Export {
                id,
                format: "md".into(),
                out: None,
            },
        ))
        .expect("export");
        assert!(exported.contains("buy oat milk"), "{exported}");
    }

    #[test]
    fn export_epub_writes_a_file() {
        let db = temp_db();
        let id = create_note(&db, "Market", "buy oat milk");
        let out = db.parent().expect("dir").join("market.epub");
        let written = execute(&request(
            db,
            Command::Export {
                id,
                format: "epub".into(),
                out: Some(out.clone()),
            },
        ))
        .expect("epub");
        assert!(written.contains("wrote "), "{written}");
        assert!(out.is_file());
    }

    #[test]
    fn export_docx_without_a_path_is_an_error() {
        let db = temp_db();
        let id = create_note(&db, "Market", "buy oat milk");
        let error = execute(&request(
            db,
            Command::Export {
                id,
                format: "docx".into(),
                out: None,
            },
        ))
        .expect_err("needs a path");
        assert!(error.contains("--out"), "{error}");
    }

    #[test]
    fn trash_hides_a_note_until_restore() {
        let db = temp_db();
        let id = create_note(&db, "Draft", "scratch");
        execute(&request(
            db.clone(),
            Command::Trash {
                limit: 20,
                action: Some(TrashAction::Put { id: id.clone() }),
            },
        ))
        .expect("trash");
        let listed = execute(&request(
            db.clone(),
            Command::List {
                folder: None,
                limit: 20,
            },
        ))
        .expect("list");
        assert!(!listed.contains("Draft"), "{listed}");
        let trash = execute(&request(
            db.clone(),
            Command::Trash {
                limit: 20,
                action: None,
            },
        ))
        .expect("trash list");
        assert!(trash.contains(&id), "{trash}");
        execute(&request(db.clone(), Command::Restore { id: id.clone() })).expect("restore");
        let listed = execute(&request(
            db,
            Command::List {
                folder: None,
                limit: 20,
            },
        ))
        .expect("list again");
        assert!(listed.contains("Draft"), "{listed}");
    }

    #[test]
    fn today_opens_once_and_appends() {
        let db = temp_db();
        let opened = execute(&request(
            db.clone(),
            Command::Today {
                text: None,
                date: Some("2026-12-06".into()),
                slot: "day".into(),
            },
        ))
        .expect("today");
        assert!(opened.starts_with("created 2026-12-06\t"), "{opened}");
        let again = execute(&request(
            db.clone(),
            Command::Today {
                text: None,
                date: Some("2026-12-06".into()),
                slot: "day".into(),
            },
        ))
        .expect("today again");
        assert!(again.starts_with("opened 2026-12-06\t"), "{again}");
        execute(&request(
            db.clone(),
            Command::Today {
                text: Some("evening walk".into()),
                date: Some("2026-12-06".into()),
                slot: "day".into(),
            },
        ))
        .expect("append today");
        let id = opened
            .lines()
            .next()
            .and_then(|line| line.split('\t').nth(1))
            .expect("journal id")
            .to_string();
        let shown = execute(&request(db, Command::Show { id, raw: false })).expect("show journal");
        assert!(shown.contains("evening walk"), "{shown}");
    }

    #[test]
    fn task_can_be_marked_done() {
        let db = temp_db();
        let id = seed_task(&db, "buy milk");
        let done = execute(&request(
            db.clone(),
            Command::Task {
                id: id.clone(),
                text: "buy milk".into(),
                done: true,
                open: false,
            },
        ))
        .expect("done");
        assert!(done.starts_with("done "), "{done}");
        let opened = execute(&request(
            db,
            Command::Task {
                id,
                text: "buy milk".into(),
                done: false,
                open: true,
            },
        ))
        .expect("open");
        assert!(opened.starts_with("open "), "{opened}");
    }

    fn create_note(db: &std::path::Path, title: &str, body: &str) -> String {
        let created = execute(&request(
            db.to_path_buf(),
            Command::New {
                title: title.into(),
                body: Some(body.into()),
                folder: None,
            },
        ))
        .expect("create");
        created
            .trim()
            .strip_prefix("created ")
            .and_then(|rest| rest.split('\t').next())
            .expect("id")
            .to_string()
    }

    fn seed_task(db: &std::path::Path, text: &str) -> String {
        let opened = open_library(Some(db.to_path_buf()), true).expect("open");
        let json = serde_json::json!({
            "type": "doc",
            "content": [{
                "type": "taskList",
                "content": [{
                    "type": "taskItem",
                    "attrs": { "checked": false },
                    "content": [{
                        "type": "paragraph",
                        "content": [{ "type": "text", "text": text }]
                    }]
                }]
            }]
        })
        .to_string();
        opened
            .store
            .create_note_from_tiptap("Tasks", &json, None)
            .expect("seed")
            .id
    }

    #[test]
    fn math_command_evaluates_without_db() {
        assert_eq!(render_math("2 + 3 * 4", false).expect("ok"), "14");
        let json = render_math("sqrt(9)", true).expect("json");
        assert!(json.contains("\"ok\": true") || json.contains("\"ok\":true"));
        assert!(json.contains("3"));
    }

    #[test]
    fn rename_favorite_tag_and_libraries_round_trip() {
        let db = temp_db();
        let created = execute(&request(
            db.clone(),
            Command::New {
                title: "Draft".into(),
                body: Some("hello".into()),
                folder: None,
            },
        ))
        .expect("create");
        let id = created
            .trim()
            .strip_prefix("created ")
            .and_then(|rest| rest.split('\t').next())
            .expect("id")
            .to_string();

        let renamed = execute(&request(
            db.clone(),
            Command::Rename {
                id: id.clone(),
                title: "Final".into(),
            },
        ))
        .expect("rename");
        assert!(renamed.contains("Final"), "{renamed}");

        execute(&request(
            db.clone(),
            Command::Favorite {
                id: id.clone(),
                off: false,
            },
        ))
        .expect("favorite");
        let favorites = execute(&request(db.clone(), Command::Favorites { limit: 10 })).expect("list");
        assert!(favorites.contains("Final"), "{favorites}");

        execute(&request(
            db.clone(),
            Command::Tag {
                id: id.clone(),
                action: TagAction::Add {
                    tag: "work".into(),
                },
            },
        ))
        .expect("tag");
        let tags = execute(&request(db.clone(), Command::Tags)).expect("tags");
        assert!(tags.contains("work"), "{tags}");

        let libraries = execute(&request(db, Command::Libraries)).expect("libraries");
        assert!(libraries.contains('*'), "{libraries}");
    }

    #[test]
    fn duplicate_find_and_tagged_round_trip() {
        let db = temp_db();
        let created = execute(&request(
            db.clone(),
            Command::New {
                title: "Alpha".into(),
                body: Some("hello".into()),
                folder: None,
            },
        ))
        .expect("create");
        let id = created
            .trim()
            .strip_prefix("created ")
            .and_then(|rest| rest.split('\t').next())
            .expect("id")
            .to_string();

        execute(&request(
            db.clone(),
            Command::Tag {
                id: id.clone(),
                action: TagAction::Add {
                    tag: "draft".into(),
                },
            },
        ))
        .expect("tag");

        let found = execute(&request(
            db.clone(),
            Command::Find {
                query: "alph".into(),
                limit: 10,
            },
        ))
        .expect("find");
        assert!(found.contains("Alpha"), "{found}");

        let tagged = execute(&request(
            db.clone(),
            Command::Tagged {
                tag: "draft".into(),
                limit: 10,
            },
        ))
        .expect("tagged");
        assert!(tagged.contains("Alpha"), "{tagged}");

        let duplicated = execute(&request(
            db,
            Command::Duplicate {
                id,
                title: Some("Alpha copy".into()),
            },
        ))
        .expect("duplicate");
        assert!(duplicated.contains("Alpha copy"), "{duplicated}");
    }
}
