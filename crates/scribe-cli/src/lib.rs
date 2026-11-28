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
    /// Create a note from plain text.
    New {
        #[arg(long)]
        title: String,
        /// Plain text body. Wiki links like [[Title]] resolve when the target exists.
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        folder: Option<String>,
    },
    /// Append paragraphs to a note.
    Append {
        id: String,
        #[arg(long)]
        text: String,
    },
    /// List folders, or create one.
    Folders {
        #[command(subcommand)]
        action: Option<FolderAction>,
    },
    /// List tags and how many notes use them.
    Tags,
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
                | Command::Folders {
                    action: Some(FolderAction::New { .. })
                }
        )
    }
}

pub fn run() -> Result<(), String> {
    let cli = Cli::parse();
    let text = execute(&cli.into_request())?;
    print!("{text}");
    if !text.is_empty() && !text.ends_with('\n') {
        println!();
    }
    Ok(())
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
        Command::Append { id, text } => {
            let note = store.append_to_note(id, text)?;
            if request.json {
                return to_json(&note);
            }
            Ok(format!("appended {}\t{}\n", note.id, note.title))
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
}
