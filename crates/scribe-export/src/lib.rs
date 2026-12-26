//! Turn a note into a file: docx, pages, epub, html, markdown, and plain text.
//! PDF printing stays in the desktop shell because it needs a WebView.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn textutil_convert(input: &Path, format: &str, output: &Path) -> Result<(), String> {
    let status = Command::new("/usr/bin/textutil")
        .arg("-convert")
        .arg(format)
        .arg("-output")
        .arg(output)
        .arg(input)
        .status()
        .map_err(|e| format!("textutil zlyhal: {e}"))?;

    if !status.success() {
        return Err(format!("Konverzia do {format} zlyhala"));
    }

    Ok(())
}

/// Convert a legacy `.doc` (or other textutil-readable Word file) to a temp `.docx`.
pub fn convert_word_to_docx(input: &Path) -> Result<PathBuf, String> {
    let temp_docx =
        std::env::temp_dir().join(format!("scribe-word-import-{}.docx", uuid::Uuid::new_v4()));
    textutil_convert(input, "docx", &temp_docx)?;
    if !temp_docx.is_file() {
        return Err("Word súbor sa nepodarilo previesť do .docx.".to_string());
    }
    Ok(temp_docx)
}

pub fn textutil_to_stdout(input: &Path, format: &str) -> Result<String, String> {
    let output = Command::new("/usr/bin/textutil")
        .arg("-convert")
        .arg(format)
        .arg("-stdout")
        .arg(input)
        .output()
        .map_err(|e| format!("textutil zlyhal: {e}"))?;

    if !output.status.success() {
        return Err("Nepodarilo sa prečítať súbor cez textutil".to_string());
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub fn export_html_to_docx(html: &str, output: &Path) -> Result<(), String> {
    let temp_dir = std::env::temp_dir().join(format!("scribe-export-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let html_path = temp_dir.join("export.html");
    std::fs::write(&html_path, html).map_err(|e| e.to_string())?;
    let result = textutil_convert(&html_path, "docx", output);
    let _ = std::fs::remove_dir_all(temp_dir);
    result
}

/// Export rich HTML to Pages by converting HTML → DOCX, then opening in Pages and saving as .pages.
pub fn export_html_to_pages(html: &str, output: &Path) -> Result<(), String> {
    if !pages_app_installed() {
        return Err(
            "Na export .pages je potrebná aplikácia Apple Pages (nainštalujte z App Store)."
                .to_string(),
        );
    }

    let temp_dir = std::env::temp_dir().join(format!("scribe-pages-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let html_path = temp_dir.join("export.html");
    let docx_path = temp_dir.join("export.docx");
    std::fs::write(&html_path, html).map_err(|e| e.to_string())?;

    if let Err(error) = textutil_convert(&html_path, "docx", &docx_path) {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err(error);
    }

    let docx_str = docx_path.to_string_lossy();
    let output_str = output.to_string_lossy();
    let escaped_docx = escape_applescript_string(&docx_str);
    let escaped_out = escape_applescript_string(&output_str);

    let script = format!(
        r#"set inPath to POSIX file "{escaped_docx}"
set outPath to POSIX file "{escaped_out}"
tell application "Pages"
    set newDoc to open inPath
    save newDoc in outPath
    close newDoc saving no
end tell"#
    );

    let temp_script = temp_dir.join("export.scpt");
    if let Err(error) = std::fs::write(&temp_script, script) {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err(error.to_string());
    }

    let output_cmd = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_dir_all(&temp_dir);

    if !output_cmd.status.success() {
        let stderr = String::from_utf8_lossy(&output_cmd.stderr);
        // Fallback: plain-text Pages export if rich open fails
        return Err(format!("Export do .pages cez HTML zlyhal. {stderr}"));
    }

    if !output.exists() {
        return Err("Súbor .pages sa nepodarilo vytvoriť.".to_string());
    }

    Ok(())
}

pub fn export_plain_text(text: &str, output: &Path) -> Result<(), String> {
    std::fs::write(output, text).map_err(|e| e.to_string())
}

pub fn export_markdown(text: &str, output: &Path) -> Result<(), String> {
    std::fs::write(output, text).map_err(|e| e.to_string())
}

pub fn export_html_file(html: &str, output: &Path) -> Result<(), String> {
    std::fs::write(output, html).map_err(|e| e.to_string())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Standalone HTML package as a ZIP (`index.html` + optional assets folder placeholder).
pub fn export_html_package(html: &str, title: &str, output: &Path) -> Result<(), String> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    let file = std::fs::File::create(output).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("index.html", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(html.as_bytes()).map_err(|e| e.to_string())?;

    zip.start_file("README.txt", options)
        .map_err(|e| e.to_string())?;
    let readme = format!(
        "Scribe HTML package\nTitle: {}\nOpen index.html in a browser.\n",
        title
    );
    zip.write_all(readme.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Minimal EPUB 3 from HTML body content.
pub fn export_epub(html: &str, title: &str, output: &Path) -> Result<(), String> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    let safe_title = xml_escape(title);
    // Strip outer html/body if present — keep inner fragment for chapter.
    let body = html.trim();

    let container = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="bookid">urn:uuid:{}</dc:identifier>
    <dc:title>{}</dc:title>
    <dc:language>sk</dc:language>
    <meta property="dcterms:modified">{}</meta>
  </metadata>
  <manifest>
    <item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  </manifest>
  <spine>
    <itemref idref="chapter"/>
  </spine>
</package>
"#,
        uuid::Uuid::new_v4(),
        safe_title,
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ")
    );

    let nav = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="sk">
<head><title>{}</title><meta charset="utf-8"/></head>
<body>
  <nav epub:type="toc"><ol><li><a href="chapter.xhtml">{}</a></li></ol></nav>
</body>
</html>
"#,
        safe_title, safe_title
    );

    let chapter = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" lang="sk">
<head>
  <title>{}</title>
  <meta charset="utf-8"/>
  <style>
    body {{ font-family: Georgia, serif; line-height: 1.6; margin: 1.2em; }}
    img {{ max-width: 100%; height: auto; }}
    figure {{ margin: 1em 0; }}
    figcaption {{ font-size: 0.9em; color: #555; text-align: center; }}
  </style>
</head>
<body>
{}
</body>
</html>
"#,
        safe_title, body
    );

    let file = std::fs::File::create(output).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);

    // mimetype must be first and stored (no compression) for EPUB.
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| e.to_string())?;
    zip.write_all(b"application/epub+zip")
        .map_err(|e| e.to_string())?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("META-INF/container.xml", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(container.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("OEBPS/content.opf", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(opf.as_bytes()).map_err(|e| e.to_string())?;

    zip.start_file("OEBPS/nav.xhtml", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(nav.as_bytes()).map_err(|e| e.to_string())?;

    zip.start_file("OEBPS/chapter.xhtml", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(chapter.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn pages_app_installed() -> bool {
    Path::new("/Applications/Pages.app").exists()
}

pub fn numbers_app_installed() -> bool {
    Path::new("/Applications/Numbers.app").exists()
}

pub fn keynote_app_installed() -> bool {
    Path::new("/Applications/Keynote.app").exists()
}

/// Export Numbers → temporary .xlsx via Apple Numbers (best table fidelity).
pub fn export_numbers_to_xlsx(path: &Path) -> Result<PathBuf, String> {
    if !numbers_app_installed() {
        return Err("Apple Numbers nie je nainštalovaný.".to_string());
    }

    let temp_xlsx = std::env::temp_dir().join(format!(
        "scribe-numbers-import-{}.xlsx",
        uuid::Uuid::new_v4()
    ));
    let path_str = path.to_string_lossy();
    let out_str = temp_xlsx.to_string_lossy();
    let escaped_in = escape_applescript_string(&path_str);
    let escaped_out = escape_applescript_string(&out_str);

    let script = format!(
        r#"set inPath to POSIX file "{escaped_in}"
set outPath to POSIX file "{escaped_out}"
tell application "Numbers"
    set openedDoc to open inPath
    try
        export openedDoc to outPath as Microsoft Excel
        close openedDoc saving no
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    run_osascript(&script, "scribe-numbers-export")?;

    if !temp_xlsx.is_file() {
        return Err("Numbers neexportoval dočasný .xlsx súbor.".to_string());
    }
    Ok(temp_xlsx)
}

/// Export Keynote → temporary .pptx via Apple Keynote.
pub fn export_keynote_to_pptx(path: &Path) -> Result<PathBuf, String> {
    if !keynote_app_installed() {
        return Err("Apple Keynote nie je nainštalovaný.".to_string());
    }

    let temp_pptx = std::env::temp_dir().join(format!(
        "scribe-keynote-import-{}.pptx",
        uuid::Uuid::new_v4()
    ));
    let path_str = path.to_string_lossy();
    let out_str = temp_pptx.to_string_lossy();
    let escaped_in = escape_applescript_string(&path_str);
    let escaped_out = escape_applescript_string(&out_str);

    let script = format!(
        r#"set inPath to POSIX file "{escaped_in}"
set outPath to POSIX file "{escaped_out}"
tell application "Keynote"
    set openedDoc to open inPath
    try
        export openedDoc to outPath as Microsoft PowerPoint
        close openedDoc saving no
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    run_osascript(&script, "scribe-keynote-export")?;

    if !temp_pptx.is_file() {
        return Err("Keynote neexportoval dočasný .pptx súbor.".to_string());
    }
    Ok(temp_pptx)
}

/// Best-effort plain text from Numbers (AppleScript cell dump).
pub fn extract_numbers_text(path: &Path) -> Result<String, String> {
    if !numbers_app_installed() {
        return Err(
            "Na import .numbers je potrebná aplikácia Apple Numbers (App Store), alebo exportujte do .xlsx / .csv."
                .to_string(),
        );
    }

    let path_str = path.to_string_lossy();
    let escaped_path = escape_applescript_string(&path_str);
    let script = format!(
        r#"set inPath to POSIX file "{escaped_path}"
tell application "Numbers"
    set openedDoc to open inPath
    try
        set outText to ""
        repeat with sh in sheets of openedDoc
            repeat with t in tables of sh
                set rowCount to count of rows of t
                set colCount to count of columns of t
                repeat with r from 1 to rowCount
                    set rowBits to {{}}
                    repeat with c from 1 to colCount
                        try
                            set cellVal to value of cell c of row r of t
                            if cellVal is missing value then
                                set end of rowBits to ""
                            else
                                set end of rowBits to (cellVal as text)
                            end if
                        on error
                            set end of rowBits to ""
                        end try
                    end repeat
                    set AppleScript's text item delimiters to tab
                    set rowLine to rowBits as text
                    set AppleScript's text item delimiters to ""
                    set outText to outText & rowLine & return
                end repeat
                set outText to outText & return
            end repeat
        end repeat
        close openedDoc saving no
        return outText
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    let text = run_osascript_stdout(&script, "scribe-numbers-text")?;
    if text.trim().is_empty() {
        return Err("Numbers dokument neobsahuje žiadne tabuľky/text.".to_string());
    }
    Ok(text)
}

/// Best-effort plain text from Keynote slides.
pub fn extract_keynote_text(path: &Path) -> Result<String, String> {
    if !keynote_app_installed() {
        return Err(
            "Na import .key je potrebná aplikácia Apple Keynote (App Store), alebo exportujte do .pptx."
                .to_string(),
        );
    }

    let path_str = path.to_string_lossy();
    let escaped_path = escape_applescript_string(&path_str);
    let script = format!(
        r#"set inPath to POSIX file "{escaped_path}"
tell application "Keynote"
    set openedDoc to open inPath
    try
        set outText to ""
        set slideIndex to 0
        repeat with s in slides of openedDoc
            set slideIndex to slideIndex + 1
            set outText to outText & "Slide " & slideIndex & return
            try
                set outText to outText & (default title item of s as text) & return
            end try
            try
                set outText to outText & (default body item of s as text) & return
            end try
            repeat with ti in text items of s
                try
                    set outText to outText & (object text of ti as text) & return
                end try
            end repeat
            set outText to outText & return
        end repeat
        close openedDoc saving no
        return outText
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    let text = run_osascript_stdout(&script, "scribe-keynote-text")?;
    if text.trim().is_empty() {
        return Err("Keynote prezentácia neobsahuje žiadny text.".to_string());
    }
    Ok(text)
}

fn run_osascript(script: &str, prefix: &str) -> Result<(), String> {
    let temp_script = std::env::temp_dir().join(format!("{prefix}-{}.scpt", uuid::Uuid::new_v4()));
    std::fs::write(&temp_script, script).map_err(|e| e.to_string())?;

    let output = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_file(&temp_script);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("AppleScript zlyhal: {stderr}"));
    }
    Ok(())
}

fn run_osascript_stdout(script: &str, prefix: &str) -> Result<String, String> {
    let temp_script = std::env::temp_dir().join(format!("{prefix}-{}.scpt", uuid::Uuid::new_v4()));
    std::fs::write(&temp_script, script).map_err(|e| e.to_string())?;

    let output = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_file(&temp_script);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("AppleScript zlyhal: {stderr}"));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn escape_applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn applescript_text_literal(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();

    if lines.is_empty() {
        return "\"\"".to_string();
    }

    lines
        .iter()
        .map(|line| format!("\"{}\"", escape_applescript_string(line)))
        .collect::<Vec<_>>()
        .join(" & return & ")
}

pub fn export_text_to_pages(text: &str, output: &Path) -> Result<(), String> {
    if !pages_app_installed() {
        return Err(
            "Na export .pages je potrebná aplikácia Apple Pages (nainštalujte z App Store)."
                .to_string(),
        );
    }

    let output_str = output.to_string_lossy();
    let escaped_path = escape_applescript_string(&output_str);
    let doc_text_expr = applescript_text_literal(text);

    let script = format!(
        r#"set docText to {doc_text_expr}
set outPath to POSIX file "{escaped_path}"
tell application "Pages"
    set newDoc to make new document
    tell newDoc
        set body text to docText
    end tell
    save newDoc in outPath
    close newDoc saving no
end tell"#
    );

    let temp_script =
        std::env::temp_dir().join(format!("scribe-pages-{}.scpt", uuid::Uuid::new_v4()));
    std::fs::write(&temp_script, script).map_err(|e| e.to_string())?;

    let output_cmd = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_file(&temp_script);

    if !output_cmd.status.success() {
        let stderr = String::from_utf8_lossy(&output_cmd.stderr);
        return Err(format!(
            "Export do .pages zlyhal. Skontrolujte, či je Apple Pages nainštalovaný. {stderr}"
        ));
    }

    if !output.exists() {
        return Err("Súbor .pages sa nepodarilo vytvoriť.".to_string());
    }

    Ok(())
}

pub fn extract_pages_html(path: &Path) -> Result<String, String> {
    if let Ok(html) = textutil_to_stdout(path, "html") {
        let trimmed = html.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    Err("Nepodarilo sa získať HTML z .pages súboru.".to_string())
}

/// Export a Pages document to a temporary DOCX via Apple Pages (richest import path).
pub fn export_pages_to_docx(path: &Path) -> Result<PathBuf, String> {
    if !pages_app_installed() {
        return Err("Apple Pages nie je nainštalovaný.".to_string());
    }

    let temp_docx =
        std::env::temp_dir().join(format!("scribe-pages-import-{}.docx", uuid::Uuid::new_v4()));
    let path_str = path.to_string_lossy();
    let out_str = temp_docx.to_string_lossy();
    let escaped_in = escape_applescript_string(&path_str);
    let escaped_out = escape_applescript_string(&out_str);

    let script = format!(
        r#"set inPath to POSIX file "{escaped_in}"
set outPath to POSIX file "{escaped_out}"
tell application "Pages"
    set openedDoc to open inPath
    try
        export openedDoc to outPath as Microsoft Word
        close openedDoc saving no
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    let temp_script =
        std::env::temp_dir().join(format!("scribe-pages-export-{}.scpt", uuid::Uuid::new_v4()));
    std::fs::write(&temp_script, script).map_err(|e| e.to_string())?;

    let output = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_file(&temp_script);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let _ = std::fs::remove_file(&temp_docx);
        return Err(format!("Export Pages → DOCX zlyhal: {stderr}"));
    }

    if !temp_docx.is_file() {
        return Err("Pages neexportoval dočasný .docx súbor.".to_string());
    }

    Ok(temp_docx)
}

pub fn extract_pages_text(path: &Path) -> Result<String, String> {
    // 1) macOS textutil (works for many .pages versions, including bundles)
    if let Ok(text) = textutil_to_stdout(path, "txt") {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    // 2) Apple Pages.app — najspoľahlivejšie pre moderné .pages balíčky
    if pages_app_installed() {
        if let Ok(text) = extract_pages_text_via_pages_app(path) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
    }

    // 3) Legacy index.xml inside zip alebo bundle priečinok
    if path.is_dir() {
        if let Ok(text) = extract_from_pages_package(path) {
            if !text.trim().is_empty() {
                return Ok(text);
            }
        }
    } else if let Ok(text) = extract_from_pages_zip(path) {
        if !text.trim().is_empty() {
            return Ok(text);
        }
    }

    Err(if pages_app_installed() {
        "Tento .pages súbor sa nepodarilo načítať. Skúste ho otvoriť v Pages a exportovať do .docx alebo .txt."
            .to_string()
    } else {
        "Na import .pages je potrebná aplikácia Apple Pages (App Store), alebo exportujte dokument do .docx / .txt."
            .to_string()
    })
}

pub fn extract_pages_text_via_pages_app(path: &Path) -> Result<String, String> {
    let path_str = path.to_string_lossy();
    let escaped_path = escape_applescript_string(&path_str);

    let script = format!(
        r#"set inPath to POSIX file "{escaped_path}"
tell application "Pages"
    set openedDoc to open inPath
    try
        tell openedDoc
            if document body is false then
                error "Dokument Pages neobsahuje textový obsah."
            end if
            set docText to body text
        end tell
        close openedDoc saving no
        return docText
    on error errMsg number errNum
        try
            close openedDoc saving no
        end try
        error errMsg number errNum
    end try
end tell"#
    );

    let temp_script =
        std::env::temp_dir().join(format!("scribe-pages-import-{}.scpt", uuid::Uuid::new_v4()));
    std::fs::write(&temp_script, script).map_err(|e| e.to_string())?;

    let output = Command::new("/usr/bin/osascript")
        .arg(&temp_script)
        .output()
        .map_err(|e| format!("osascript zlyhal: {e}"))?;

    let _ = std::fs::remove_file(&temp_script);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Pages import zlyhal: {stderr}"));
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        return Err("Pages dokument neobsahuje žiadny text.".to_string());
    }

    Ok(text)
}

fn extract_from_pages_package(path: &Path) -> Result<String, String> {
    let xml_candidates = [
        path.join("index.xml"),
        path.join("Index.xml"),
        path.join("Index").join("index.xml"),
        path.join("Index").join("Index.xml"),
    ];

    for candidate in xml_candidates {
        if candidate.is_file() {
            let xml = std::fs::read_to_string(&candidate).map_err(|e| e.to_string())?;
            let text = extract_text_from_pages_xml(&xml);
            if !text.trim().is_empty() {
                return Ok(text);
            }
        }
    }

    let index_zip = path.join("Index.zip");
    if index_zip.is_file() {
        return extract_from_pages_zip(&index_zip);
    }

    Err("index.xml v .pages balíku nenájdený".to_string())
}

fn extract_from_pages_zip(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        if name.ends_with("index.xml") || name.ends_with("Index.xml") {
            let mut xml = String::new();
            entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
            return Ok(extract_text_from_pages_xml(&xml));
        }
    }

    Err("index.xml v .pages balíku nenájdený".to_string())
}

fn extract_text_from_pages_xml(xml: &str) -> String {
    let re = regex::Regex::new(r#"(?s)<text[^>]*>(.*?)</text>"#).unwrap();
    let mut parts = Vec::new();
    for cap in re.captures_iter(xml) {
        if let Some(text) = cap.get(1) {
            let value = text
                .as_str()
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'");
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
        }
    }
    parts.join("\n\n")
}

pub fn read_text_file(path: &Path) -> Result<String, String> {
    Ok(read_text_file_decoded(path)?.text)
}

pub fn read_text_file_decoded(path: &Path) -> Result<scribe_core::DecodedText, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Nepodarilo sa prečítať súbor: {e}"))?;
    Ok(scribe_core::decode_bytes_detailed(&bytes))
}

pub fn import_text_from_file(path: &Path) -> Result<String, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match extension.as_str() {
        "txt" | "md" | "markdown" => read_text_file(path),
        "docx" | "doc" | "rtf" => textutil_to_stdout(path, "txt"),
        _ => read_text_file(path),
    }
}

pub fn text_to_tiptap_json(text: &str) -> String {
    let paragraphs: Vec<_> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            serde_json::json!({
                "type": "paragraph",
                "content": [{ "type": "text", "text": p }]
            })
        })
        .collect();

    let content = if paragraphs.is_empty() {
        vec![serde_json::json!({ "type": "paragraph" })]
    } else {
        paragraphs
    };

    serde_json::json!({ "type": "doc", "content": content }).to_string()
}

pub fn sanitize_export_name(title: &str, ext: &str) -> String {
    let base = scribe_sync::sanitize_filename(title);
    format!("{base}.{ext}")
}

pub fn default_export_path(dir: &Path, title: &str, ext: &str) -> PathBuf {
    dir.join(sanitize_export_name(title, ext))
}

pub fn default_pdf_export_path(documents_dir: &Path, title: &str) -> Result<PathBuf, String> {
    let pdf_dir = scribe_sync::pdf_export_dir(documents_dir)?;
    let base = sanitize_export_name(title, "pdf");
    let path = pdf_dir.join(&base);
    if !path.exists() {
        return Ok(path);
    }

    let stem = base.strip_suffix(".pdf").unwrap_or(&base);
    for i in 2..100 {
        let candidate = pdf_dir.join(format!("{stem}-{i}.pdf"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    Ok(pdf_dir.join(format!("{stem}-{}.pdf", uuid::Uuid::new_v4())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_to_tiptap_json_splits_paragraphs() {
        let json = text_to_tiptap_json("Prvý odsek\n\nDruhý odsek");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["type"], "doc");
        assert_eq!(value["content"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn sanitize_export_name_strips_unsafe_characters() {
        assert_eq!(
            sanitize_export_name("Môj dokument / test", "pdf"),
            "Môj dokument test.pdf"
        );
    }

    #[test]
    fn default_pdf_export_path_uses_pdf_subfolder() {
        let temp = std::env::temp_dir().join(format!("scribe-pdf-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp).unwrap();

        let path = default_pdf_export_path(&temp, "Report").unwrap();
        assert_eq!(path, temp.join("pdf").join("Report.pdf"));
        assert!(path.parent().is_some_and(|parent| parent.ends_with("pdf")));

        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    fn export_epub_writes_valid_zip() {
        let temp = std::env::temp_dir().join(format!("scribe-epub-{}.epub", uuid::Uuid::new_v4()));
        export_epub("<p>Ahoj</p>", "Test", &temp).unwrap();
        assert!(temp.is_file());
        let file = std::fs::File::open(&temp).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert!(archive.by_name("mimetype").is_ok());
        assert!(archive.by_name("OEBPS/chapter.xhtml").is_ok());
        let _ = std::fs::remove_file(&temp);
    }

    #[test]
    fn export_html_package_contains_index() {
        let temp = std::env::temp_dir().join(format!("scribe-html-{}.zip", uuid::Uuid::new_v4()));
        export_html_package("<html><body>Hi</body></html>", "Hi", &temp).unwrap();
        let file = std::fs::File::open(&temp).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert!(archive.by_name("index.html").is_ok());
        let _ = std::fs::remove_file(&temp);
    }

    #[test]
    fn extract_text_from_pages_xml_pulls_text_nodes() {
        let xml = r#"<text>Prvý</text><text>Druhý</text>"#;
        let text = extract_text_from_pages_xml(xml);
        assert!(text.contains("Prvý"));
        assert!(text.contains("Druhý"));
    }

    #[test]
    fn extract_pages_html_requires_existing_file() {
        assert!(extract_pages_html(Path::new("/definitely/missing.pages")).is_err());
    }
}
