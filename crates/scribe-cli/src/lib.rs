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
}

#[derive(Debug, Clone, Subcommand)]
pub enum TrashAction {
    /// Move a note into the trash.
    Put { id: String },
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
                | Command::Trash {
                    action: Some(TrashAction::Put { .. }),
                    ..
                }
                | Command::Folders {
                    action: Some(FolderAction::New { .. })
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
    }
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
}
