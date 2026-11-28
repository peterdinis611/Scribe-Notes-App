# Screenshots

README images. Source of truth for the version string is `package.json` (currently 5.6).

Capture a **filled** screen, not an empty state:

| File | Show |
|------|------|
| `home.png` | Home with recent notes, not a blank hero |
| `editor.png` | A real note: headings, list, wiki link, library |
| `templates.png` | The template grid, not a cropped dialog |
| `graph.png` | A map with nodes and edges |
| `onboarding.png` | Step 1, “don’t show again” unchecked |
| `docs.png` | Docs with a topic open |
| `settings-*.png` | The section, cropped to the window |

```bash
# 2× of the 820px README width. Then compress in place.
sips -Z 1640 docs/screenshots/<name>.png --out docs/screenshots/<name>.png
python3 scripts/optimize_screenshots.py
```
