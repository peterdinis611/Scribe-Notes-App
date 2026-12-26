# scribe-cli

Command-line access to the same local Scribe library the desktop app uses (`scribe.db`). No GUI, no Local AI sidecar.

## Build / run

```bash
# from repo root
npm run cli:build          # cargo build --release -p scribe-cli
npm run cli -- status      # cargo run --release -p scribe-cli -- …
```

Binary: `target/release/scribe`

Database: `--db PATH`, or `SCRIBE_DB_PATH`, or the desktop app default.

`--json` prints structured output instead of text.

## Commands

| Command | What it does |
|---------|----------------|
| `status` | Active library path and counts |
| `list [--folder ID] [--limit N]` | Notes, newest first |
| `show ID [--raw]` | Plain text (`--raw` adds TipTap JSON) |
| `search QUERY [--limit N]` | Full-text search |
| `find QUERY [--limit N]` | Title match (case-insensitive) |
| `tagged TAG [--limit N]` | Notes with an exact tag |
| `new --title T [--body B] [--folder ID]` | Create a note (pipe body if `--body` omitted) |
| `duplicate ID [--title T]` | Duplicate a note |
| `append ID --text T` | Append paragraphs |
| `rename ID --title T` | Rename |
| `export ID [--format md\|plain\|html\|docx\|epub\|html-zip\|pages] [--out FILE]` | Export |
| `revisions ID [--limit N]` / `revision ID [--raw]` / `restore-revision ID` | Snapshots |
| `trash [--limit N]` / `trash put ID` / `trash purge ID` / `trash empty` | Trash |
| `restore ID` | Restore from trash |
| `favorites` / `pinned` | Starred / pinned notes |
| `favorite ID [--off]` / `pin ID [--off]` | Toggle star / pin |
| `move ID [--folder ID]` | Move (omit folder = library root) |
| `links ID [--outgoing]` | Backlinks or outgoing wiki links |
| `tags` | Tag counts |
| `tag ID add TAG` / `tag ID remove TAG` / `tag ID set --tag A --tag B` | Note tags |
| `folders` / `folders new --name N [--parent ID]` / `folders rename ID --name N` / `folders pin ID [--off]` | Folders |
| `libraries` | Libraries (`*` = active) |
| `comments ID` / `comments --search QUERY` | Comment threads / library search |
| `smart-folders` | Saved query-rule folders |
| `manuscripts` | Compiled chapter sets |
| `today [--text T] [--date YYYY-MM-DD] [--slot day\|morning\|evening]` | Journal |
| `task ID TEXT [--done\|--open]` | Toggle a checklist item |
| `math EXPR` | Evaluate via `scribe-math` (no DB; pipe EXPR if omitted) |

## Examples

```bash
scribe status
scribe new --title "Market" --body "buy oat milk"
scribe search oat
scribe math "2 + 3 * 4"
scribe favorite <id>
scribe tag <id> add work
scribe find Market
scribe duplicate <id> --title "Market copy"
scribe --json list --limit 5
```

MCP remains the agent surface (`crates/scribe-mcp`). This CLI is the same store for shells, scripts, and CI.
