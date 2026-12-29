//! Word `.docx` → TipTap JSON.
//!
//! Reads the OOXML package (document, styles, numbering, relationships, media)
//! and keeps headings, lists, tables, marks, links and images. Broken XML falls
//! back to extracted paragraph text so import still opens.

use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use serde_json::{json, Value};
use zip::result::ZipError;
use zip::ZipArchive;

use crate::document_assets::document_assets_dir;

const EMPTY_DOC_JSON: &str = r#"{"type":"doc","content":[{"type":"paragraph"}]}"#;
const MAX_TABLE_ROWS: usize = 400;
const MAX_TABLE_COLS: usize = 40;
const MAX_IMAGES: usize = 80;
const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;
pub const DOCX_IMAGE_TOKEN_PREFIX: &str = "scribe-docx-img://";

#[derive(Debug, Clone)]
pub struct DocxImage {
    pub token: String,
    pub extension: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct DocxImport {
    pub content_json: String,
    pub images: Vec<DocxImage>,
}

/// Convert `.docx` bytes to TipTap JSON. Unresolved images become a short caption.
pub fn docx_bytes_to_tiptap(bytes: &[u8]) -> Result<String, String> {
    let imported = import_docx(bytes)?;
    Ok(strip_unresolved_images(&imported.content_json))
}

/// Convert raw `word/document.xml` (no package parts) to TipTap JSON.
pub fn docx_document_xml_to_tiptap(xml: &str) -> Result<String, String> {
    let parts = PackageParts::default();
    let blocks = parse_document_xml(xml, &parts)?;
    Ok(doc_json(blocks_to_nodes(blocks, &parts)))
}

/// Full package import, including image payloads keyed by placeholder tokens.
pub fn import_docx(bytes: &[u8]) -> Result<DocxImport, String> {
    if looks_like_ole(bytes) {
        return Err(
            "Tento Word súbor je zaheslovaný alebo v starom formáte. Otvorte ho vo Worde a uložte ako .docx."
                .into(),
        );
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("Súbor nie je platný dokument Word (.docx): {error}"))?;

    let document_xml = read_zip_text(&mut archive, "word/document.xml")?
        .or(find_zip_text_ending(&mut archive, "word/document.xml")?)
        .ok_or_else(|| "DOCX archive is missing word/document.xml".to_string())?;

    let parts = PackageParts {
        styles: read_zip_text(&mut archive, "word/styles.xml")?
            .map(|xml| parse_styles(&xml))
            .unwrap_or_default(),
        numbering: read_zip_text(&mut archive, "word/numbering.xml")?
            .map(|xml| parse_numbering(&xml))
            .unwrap_or_default(),
        rels: read_zip_text(&mut archive, "word/_rels/document.xml.rels")?
            .map(|xml| parse_rels(&xml))
            .unwrap_or_default(),
        media: HashMap::new(),
    };

    let mut parts = parts;
    parts.media = load_media(&mut archive, &parts.rels)?;

    let blocks = match parse_document_xml(&document_xml, &parts) {
        Ok(blocks) if !blocks.is_empty() => blocks,
        Ok(_) => fallback_text_blocks(&document_xml),
        Err(_) => fallback_text_blocks(&document_xml),
    };

    let mut images = Vec::new();
    let nodes = materialize_image_nodes(blocks_to_nodes(blocks, &parts), &parts, &mut images);
    Ok(DocxImport {
        content_json: doc_json(nodes),
        images,
    })
}

/// Write extracted images under `assets/{document_id}` and rewrite tokens to paths.
pub fn materialize_docx_images(
    documents_dir: &Path,
    document_id: &str,
    imported: DocxImport,
) -> Result<String, String> {
    if imported.images.is_empty() {
        return Ok(strip_unresolved_images(&imported.content_json));
    }

    let dir = document_assets_dir(documents_dir, document_id);
    fs::create_dir_all(&dir).map_err(|error| {
        format!(
            "Nepodarilo sa vytvoriť priečinok obrázkov {}: {error}",
            dir.display()
        )
    })?;

    let mut json = imported.content_json;
    for (index, image) in imported.images.into_iter().enumerate() {
        let ext = sanitize_image_ext(&image.extension);
        let path = dir.join(format!("word-import-{index}.{ext}"));
        if fs::write(&path, &image.bytes).is_err() {
            json = json.replace(&image.token, "");
            continue;
        }
        json = json.replace(&image.token, &path.to_string_lossy());
    }
    Ok(strip_unresolved_images(&json))
}

pub fn looks_like_ole(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[0] == 0xd0 && bytes[1] == 0xcf && bytes[2] == 0x11 && bytes[3] == 0xe0
}

// ---------------------------------------------------------------- package parts

#[derive(Default)]
struct PackageParts {
    styles: HashMap<String, StyleInfo>,
    numbering: HashMap<String, HashMap<i64, ListKind>>,
    rels: HashMap<String, RelTarget>,
    media: HashMap<String, MediaBlob>,
}

#[derive(Clone, Default)]
struct StyleInfo {
    heading: Option<i64>,
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bullet,
    Ordered,
}

#[derive(Clone)]
struct RelTarget {
    target: String,
    kind: RelKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RelKind {
    Image,
    Hyperlink,
    Other,
}

#[derive(Clone)]
struct MediaBlob {
    extension: String,
    bytes: Vec<u8>,
}

// ---------------------------------------------------------------- intermediate blocks

#[derive(Clone)]
enum Block {
    Paragraph(Paragraph),
    Table(Table),
    Image(ImageRef),
}

#[derive(Clone, Default)]
struct Paragraph {
    style: Option<String>,
    outline_level: Option<i64>,
    align: Option<String>,
    num_id: Option<String>,
    ilvl: i64,
    font_size: Option<i64>,
    all_bold: bool,
    inlines: Vec<Inline>,
}

#[derive(Clone)]
enum Inline {
    Text { text: String, marks: Marks },
    Break,
    Image(ImageRef),
}

#[derive(Clone, Default)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    highlight: bool,
    color: Option<String>,
    href: Option<String>,
}

#[derive(Clone)]
struct ImageRef {
    rel_id: String,
    alt: String,
}

#[derive(Clone)]
struct Table {
    rows: Vec<TableRow>,
}

#[derive(Clone)]
struct TableRow {
    header: bool,
    cells: Vec<TableCell>,
}

#[derive(Clone)]
struct TableCell {
    colspan: i64,
    blocks: Vec<Block>,
}

// ---------------------------------------------------------------- XML parse

fn parse_document_xml(xml: &str, parts: &PackageParts) -> Result<Vec<Block>, String> {
    let mut reader = new_reader(xml)?;
    let mut parser = Parser::new(parts);
    loop {
        match read_event(&mut reader, "word/document.xml")? {
            Event::Start(tag) => parser.start(&tag),
            Event::Empty(tag) => parser.empty(&tag),
            Event::End(tag) => parser.end(local_name(tag.name().as_ref())),
            Event::Text(chunk) => parser.text(&chunk.xml10_content()),
            Event::GeneralRef(entity) => parser.text(&resolve_entity(&entity)),
            Event::CData(chunk) => parser.text(&chunk.xml10_content()),
            Event::Eof => break,
            _ => {}
        }
    }
    parser.finish()
}

struct Parser<'a> {
    parts: &'a PackageParts,
    body: Vec<Block>,
    paragraph: Option<Paragraph>,
    run: Marks,
    run_size: Option<i64>,
    in_text: bool,
    skip_depth: usize,
    table_stack: Vec<Table>,
    row_stack: Vec<TableRow>,
    cell_stack: Vec<TableCell>,
    hyperlink_href: Option<String>,
    pending_image: Option<ImageRef>,
}

impl<'a> Parser<'a> {
    fn new(parts: &'a PackageParts) -> Self {
        Self {
            parts,
            body: Vec::new(),
            paragraph: None,
            run: Marks::default(),
            run_size: None,
            in_text: false,
            skip_depth: 0,
            table_stack: Vec::new(),
            row_stack: Vec::new(),
            cell_stack: Vec::new(),
            hyperlink_href: None,
            pending_image: None,
        }
    }

    fn start(&mut self, tag: &BytesStart<'_>) {
        let name = local_name(tag.name().as_ref()).to_string();
        if self.skip_depth > 0 {
            self.skip_depth += 1;
            return;
        }
        match name.as_str() {
            "del" | "moveFrom" => self.skip_depth = 1,
            "tbl" => self.table_stack.push(Table { rows: Vec::new() }),
            "tr" => self.row_stack.push(TableRow {
                header: false,
                cells: Vec::new(),
            }),
            "tc" => self.cell_stack.push(TableCell {
                colspan: 1,
                blocks: Vec::new(),
            }),
            "p" => self.begin_paragraph(),
            "pPr" | "rPr" | "tcPr" | "trPr" | "tblPr" => {}
            "pStyle" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.style = attribute(tag, "val");
                }
            }
            "outlineLvl" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.outline_level = attribute(tag, "val").and_then(|v| v.parse().ok());
                }
            }
            "jc" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.align = attribute(tag, "val").and_then(|v| map_align(&v));
                }
            }
            "numId" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.num_id = attribute(tag, "val");
                }
            }
            "ilvl" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.ilvl = attribute(tag, "val")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                }
            }
            "tblHeader" => {
                if let Some(row) = self.row_stack.last_mut() {
                    row.header = true;
                }
            }
            "gridSpan" => {
                if let Some(cell) = self.cell_stack.last_mut() {
                    cell.colspan = attribute(tag, "val")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1)
                        .clamp(1, MAX_TABLE_COLS as i64);
                }
            }
            "hyperlink" => {
                self.hyperlink_href = attribute(tag, "id")
                    .and_then(|id| self.parts.rels.get(&id).cloned())
                    .filter(|rel| rel.kind == RelKind::Hyperlink)
                    .map(|rel| rel.target)
                    .or_else(|| attribute(tag, "anchor").map(|anchor| format!("#{anchor}")));
            }
            "r" => {
                self.run = Marks {
                    href: self.hyperlink_href.clone(),
                    ..Marks::default()
                };
                self.run_size = None;
            }
            "t" => self.in_text = true,
            "b" => self.run.bold = on_off(tag),
            "i" => self.run.italic = on_off(tag),
            "u" => {
                self.run.underline = attribute(tag, "val")
                    .map(|v| v != "none")
                    .unwrap_or(true)
            }
            "strike" | "dstrike" => self.run.strike = on_off(tag),
            "highlight" => self.run.highlight = true,
            "color" => {
                if let Some(val) = attribute(tag, "val") {
                    if val != "auto" {
                        self.run.color = Some(normalize_color(&val));
                    }
                }
            }
            "sz" => {
                self.run_size = attribute(tag, "val").and_then(|v| v.parse().ok());
            }
            "blip" | "imagedata" => {
                if let Some(rel_id) = attribute(tag, "embed").or_else(|| attribute(tag, "id")) {
                    self.pending_image = Some(ImageRef {
                        rel_id,
                        alt: String::new(),
                    });
                }
            }
            "docPr" => {
                if let Some(image) = self.pending_image.as_mut() {
                    if image.alt.is_empty() {
                        image.alt = attribute(tag, "descr")
                            .or_else(|| attribute(tag, "name"))
                            .unwrap_or_default();
                    }
                }
            }
            _ => {}
        }
    }

    fn empty(&mut self, tag: &BytesStart<'_>) {
        let name = local_name(tag.name().as_ref()).to_string();
        if self.skip_depth > 0 {
            return;
        }
        match name.as_str() {
            "p" => {
                self.begin_paragraph();
                self.end_paragraph();
            }
            "tab" => self.push_text("\t"),
            "br" | "cr" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    paragraph.inlines.push(Inline::Break);
                }
            }
            "b" | "i" | "u" | "strike" | "dstrike" | "highlight" | "color" | "sz" | "pStyle"
            | "outlineLvl" | "jc" | "numId" | "ilvl" | "tblHeader" | "gridSpan" | "blip"
            | "imagedata" | "docPr" => self.start(tag),
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        if self.skip_depth > 0 {
            self.skip_depth -= 1;
            return;
        }
        match name {
            "t" => self.in_text = false,
            "r" => {
                if let Some(paragraph) = self.paragraph.as_mut() {
                    if paragraph.font_size.is_none() {
                        paragraph.font_size = self.run_size;
                    }
                }
            }
            "hyperlink" => self.hyperlink_href = None,
            "drawing" | "pict" => {
                if let Some(image) = self.pending_image.take() {
                    if let Some(paragraph) = self.paragraph.as_mut() {
                        paragraph.inlines.push(Inline::Image(image));
                    } else {
                        self.push_block(Block::Image(image));
                    }
                }
            }
            "p" => self.end_paragraph(),
            "tc" => {
                if let Some(cell) = self.cell_stack.pop() {
                    if let Some(row) = self.row_stack.last_mut() {
                        if row.cells.len() < MAX_TABLE_COLS {
                            row.cells.push(cell);
                        }
                    }
                }
            }
            "tr" => {
                if let Some(row) = self.row_stack.pop() {
                    if let Some(table) = self.table_stack.last_mut() {
                        if table.rows.len() < MAX_TABLE_ROWS {
                            table.rows.push(row);
                        }
                    }
                }
            }
            "tbl" => {
                if let Some(table) = self.table_stack.pop() {
                    self.push_block(Block::Table(table));
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, value: &str) {
        if self.skip_depth > 0 || !self.in_text || value.is_empty() {
            return;
        }
        self.push_text(value);
    }

    fn begin_paragraph(&mut self) {
        if self.paragraph.is_some() {
            self.end_paragraph();
        }
        self.paragraph = Some(Paragraph::default());
        self.run = Marks {
            href: self.hyperlink_href.clone(),
            ..Marks::default()
        };
    }

    fn end_paragraph(&mut self) {
        let Some(mut paragraph) = self.paragraph.take() else {
            return;
        };
        paragraph.all_bold = paragraph_all_bold(&paragraph);
        self.push_block(Block::Paragraph(paragraph));
        self.in_text = false;
    }

    fn push_text(&mut self, value: &str) {
        let Some(paragraph) = self.paragraph.as_mut() else {
            return;
        };
        if let Some(Inline::Text { text, marks }) = paragraph.inlines.last_mut() {
            if marks_eq(marks, &self.run) {
                text.push_str(value);
                return;
            }
        }
        paragraph.inlines.push(Inline::Text {
            text: value.to_string(),
            marks: self.run.clone(),
        });
    }

    fn push_block(&mut self, block: Block) {
        if let Some(cell) = self.cell_stack.last_mut() {
            cell.blocks.push(block);
        } else {
            self.body.push(block);
        }
    }

    fn finish(mut self) -> Result<Vec<Block>, String> {
        if self.paragraph.is_some() {
            self.end_paragraph();
        }
        Ok(self.body)
    }
}

// ---------------------------------------------------------------- TipTap emit

fn blocks_to_nodes(blocks: Vec<Block>, parts: &PackageParts) -> Vec<Value> {
    let mut nodes = Vec::new();
    let mut index = 0;
    while index < blocks.len() {
        match &blocks[index] {
            Block::Paragraph(paragraph) if list_kind(paragraph, Some(parts)).is_some() => {
                let (list, next) = take_list(&blocks, index, Some(parts));
                nodes.push(list);
                index = next;
            }
            Block::Paragraph(paragraph) => {
                nodes.extend(paragraph_to_nodes(paragraph, Some(parts)));
                index += 1;
            }
            Block::Table(table) => {
                if let Some(node) = table_to_node(table, parts) {
                    nodes.push(node);
                    nodes.push(json!({ "type": "paragraph" }));
                }
                index += 1;
            }
            Block::Image(image) => {
                nodes.push(image_node(image));
                index += 1;
            }
        }
    }
    nodes
}

fn paragraph_to_nodes(paragraph: &Paragraph, parts: Option<&PackageParts>) -> Vec<Value> {
    let mut nodes = Vec::new();
    let mut inlines = paragraph.inlines.clone();
    strip_list_prefix(&mut inlines);

    let images: Vec<ImageRef> = inlines
        .iter()
        .filter_map(|inline| match inline {
            Inline::Image(image) => Some(image.clone()),
            _ => None,
        })
        .collect();
    inlines.retain(|inline| !matches!(inline, Inline::Image(_)));

    let content = inlines_to_content(&inlines);
    let heading = heading_level(paragraph, parts);
    if let Some(level) = heading {
        let plain = plain_from_content(&content);
        if plain.trim().is_empty() && images.is_empty() {
            nodes.push(json!({ "type": "paragraph" }));
        } else if !plain.trim().is_empty() {
            let mut node = json!({
                "type": "heading",
                "attrs": { "level": level },
                "content": content,
            });
            if let Some(align) = paragraph.align.as_deref() {
                node["attrs"]["textAlign"] = json!(align);
            }
            nodes.push(node);
        }
    } else if content.is_empty() && images.is_empty() {
        nodes.push(json!({ "type": "paragraph" }));
    } else if !content.is_empty() {
        let mut node = json!({ "type": "paragraph", "content": content });
        if let Some(align) = paragraph.align.as_deref() {
            node["attrs"] = json!({ "textAlign": align });
        }
        nodes.push(node);
    }

    for image in images {
        nodes.push(image_node(&image));
    }
    nodes
}

fn take_list(blocks: &[Block], start: usize, parts: Option<&PackageParts>) -> (Value, usize) {
    let first = match &blocks[start] {
        Block::Paragraph(paragraph) => paragraph,
        _ => unreachable!(),
    };
    let kind = list_kind(first, parts).unwrap_or(ListKind::Bullet);
    let base_level = first.ilvl;
    let num_id = first.num_id.clone();
    let mut items = Vec::new();
    let mut index = start;

    while index < blocks.len() {
        let Block::Paragraph(paragraph) = &blocks[index] else {
            break;
        };
        if list_kind(paragraph, parts) != Some(kind) {
            break;
        }
        if paragraph.num_id != num_id && paragraph.num_id.is_some() && num_id.is_some() {
            break;
        }
        if paragraph.ilvl < base_level {
            break;
        }
        if paragraph.ilvl > base_level {
            let (nested, next) = take_list(blocks, index, parts);
            if let Some(Value::Object(last)) = items.last_mut() {
                if let Some(content) = last.get_mut("content").and_then(Value::as_array_mut) {
                    content.push(nested);
                }
            } else {
                items.push(json!({
                    "type": "listItem",
                    "content": [{ "type": "paragraph" }, nested],
                }));
            }
            index = next;
            continue;
        }

        let mut item_content = paragraph_to_nodes(paragraph, parts);
        if item_content.is_empty() {
            item_content.push(json!({ "type": "paragraph" }));
        }
        if item_content[0].get("type").and_then(Value::as_str) != Some("paragraph")
            && item_content[0].get("type").and_then(Value::as_str) != Some("heading")
        {
            item_content.insert(0, json!({ "type": "paragraph" }));
        }
        if item_content[0].get("type").and_then(Value::as_str) == Some("heading") {
            // List items must start with a paragraph.
            let heading = item_content.remove(0);
            let text = heading
                .get("content")
                .cloned()
                .unwrap_or_else(|| json!([]));
            item_content.insert(
                0,
                json!({ "type": "paragraph", "content": text }),
            );
        }
        items.push(json!({ "type": "listItem", "content": item_content }));
        index += 1;
    }

    let list_type = if kind == ListKind::Ordered {
        "orderedList"
    } else {
        "bulletList"
    };
    (json!({ "type": list_type, "content": items }), index)
}

fn table_to_node(table: &Table, parts: &PackageParts) -> Option<Value> {
    if table.rows.is_empty() {
        return None;
    }
    let width = table
        .rows
        .iter()
        .map(|row| row.cells.len())
        .max()
        .unwrap_or(0)
        .min(MAX_TABLE_COLS);
    if width == 0 {
        return None;
    }

    let header_row = table.rows.first().map(|row| row.header).unwrap_or(false)
        || table.rows.first().is_some_and(|row| {
            row.cells.iter().all(|cell| {
                cell.blocks.iter().all(|block| match block {
                    Block::Paragraph(paragraph) => paragraph_all_bold(paragraph),
                    _ => false,
                })
            })
        });

    let rows: Vec<Value> = table
        .rows
        .iter()
        .take(MAX_TABLE_ROWS)
        .enumerate()
        .map(|(row_index, row)| {
        let mut cells: Vec<Value> = row
            .cells
            .iter()
            .take(MAX_TABLE_COLS)
            .map(|cell| cell_to_node(cell, (header_row && row_index == 0) || row.header, parts))
            .collect();
            while cells.len() < width {
                cells.push(cell_to_node(
                    &TableCell {
                        colspan: 1,
                        blocks: vec![Block::Paragraph(Paragraph::default())],
                    },
                    header_row && row_index == 0,
                    parts,
                ));
            }
            json!({ "type": "tableRow", "content": cells })
        })
        .collect();

    Some(json!({ "type": "table", "content": rows }))
}

fn cell_to_node(cell: &TableCell, header: bool, parts: &PackageParts) -> Value {
    let mut content = blocks_to_nodes(cell.blocks.clone(), parts);
    content.retain(|node| node.get("type").and_then(Value::as_str) != Some("table"));
    if content.is_empty() {
        content.push(json!({ "type": "paragraph" }));
    }
    json!({
        "type": if header { "tableHeader" } else { "tableCell" },
        "attrs": {
            "colspan": cell.colspan.max(1),
            "rowspan": 1,
            "colwidth": null
        },
        "content": content,
    })
}

fn inlines_to_content(inlines: &[Inline]) -> Vec<Value> {
    let mut content = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Break => content.push(json!({ "type": "hardBreak" })),
            Inline::Image(_) => {}
            Inline::Text { text, marks } => {
                if text.is_empty() {
                    continue;
                }
                let mut node = json!({ "type": "text", "text": text });
                let mark_values = marks_to_json(marks);
                if !mark_values.is_empty() {
                    node["marks"] = json!(mark_values);
                }
                content.push(node);
            }
        }
    }
    content
}

fn marks_to_json(marks: &Marks) -> Vec<Value> {
    let mut out = Vec::new();
    if marks.bold {
        out.push(json!({ "type": "bold" }));
    }
    if marks.italic {
        out.push(json!({ "type": "italic" }));
    }
    if marks.underline {
        out.push(json!({ "type": "underline" }));
    }
    if marks.strike {
        out.push(json!({ "type": "strike" }));
    }
    if marks.highlight {
        out.push(json!({ "type": "highlight" }));
    }
    if let Some(color) = &marks.color {
        out.push(json!({ "type": "textStyle", "attrs": { "color": color } }));
    }
    if let Some(href) = &marks.href {
        if !href.is_empty() {
            out.push(json!({
                "type": "link",
                "attrs": { "href": href, "target": "_blank" }
            }));
        }
    }
    out
}

fn image_node(image: &ImageRef) -> Value {
    json!({
        "type": "image",
        "attrs": {
            "src": format!("{DOCX_IMAGE_TOKEN_PREFIX}{}", image.rel_id),
            "alt": image.alt,
            "title": image.alt,
            "width": "480px",
            "align": "center"
        }
    })
}

fn materialize_image_nodes(
    nodes: Vec<Value>,
    parts: &PackageParts,
    images: &mut Vec<DocxImage>,
) -> Vec<Value> {
    nodes
        .into_iter()
        .filter_map(|node| rewrite_image_node(node, parts, images))
        .collect()
}

fn rewrite_image_node(
    mut node: Value,
    parts: &PackageParts,
    images: &mut Vec<DocxImage>,
) -> Option<Value> {
    if node.get("type").and_then(Value::as_str) == Some("image") {
        let src = node
            .pointer("/attrs/src")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let rel_id = src.strip_prefix(DOCX_IMAGE_TOKEN_PREFIX).unwrap_or("");
        let Some(rel) = parts.rels.get(rel_id) else {
            return alt_paragraph(node.pointer("/attrs/alt").and_then(Value::as_str));
        };
        let Some(media) = parts.media.get(&rel.target) else {
            return alt_paragraph(node.pointer("/attrs/alt").and_then(Value::as_str));
        };
        if images.len() >= MAX_IMAGES || media.bytes.len() > MAX_IMAGE_BYTES {
            return alt_paragraph(node.pointer("/attrs/alt").and_then(Value::as_str));
        }
        if !is_web_image_ext(&media.extension) {
            return alt_paragraph(node.pointer("/attrs/alt").and_then(Value::as_str));
        }
        let token = format!("{DOCX_IMAGE_TOKEN_PREFIX}{}", images.len());
        images.push(DocxImage {
            token: token.clone(),
            extension: media.extension.clone(),
            bytes: media.bytes.clone(),
        });
        node["attrs"]["src"] = json!(token);
        return Some(node);
    }

    if let Some(children) = node.get_mut("content").and_then(Value::as_array_mut) {
        let rewritten: Vec<Value> = children
            .drain(..)
            .filter_map(|child| rewrite_image_node(child, parts, images))
            .collect();
        *children = rewritten;
    }
    Some(node)
}

fn alt_paragraph(alt: Option<&str>) -> Option<Value> {
    let text = alt.map(str::trim).filter(|value| !value.is_empty())?;
    Some(json!({
        "type": "paragraph",
        "content": [{ "type": "text", "text": text }]
    }))
}

fn strip_unresolved_images(content_json: &str) -> String {
    let Ok(mut doc) = serde_json::from_str::<Value>(content_json) else {
        return EMPTY_DOC_JSON.to_string();
    };
    strip_unresolved_in_node(&mut doc);
    serde_json::to_string(&doc).unwrap_or_else(|_| EMPTY_DOC_JSON.to_string())
}

fn strip_unresolved_in_node(node: &mut Value) {
    if let Some(children) = node.get_mut("content").and_then(Value::as_array_mut) {
        let mut next = Vec::new();
        for mut child in children.drain(..) {
            if child.get("type").and_then(Value::as_str) == Some("image") {
                let src = child
                    .pointer("/attrs/src")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if src.starts_with(DOCX_IMAGE_TOKEN_PREFIX) {
                    if let Some(paragraph) =
                        alt_paragraph(child.pointer("/attrs/alt").and_then(Value::as_str))
                    {
                        next.push(paragraph);
                    }
                    continue;
                }
            }
            strip_unresolved_in_node(&mut child);
            next.push(child);
        }
        *children = next;
    }
}

// ---------------------------------------------------------------- headings / lists

fn heading_level(paragraph: &Paragraph, parts: Option<&PackageParts>) -> Option<i64> {
    if let Some(style) = paragraph.style.as_deref() {
        if let Some(level) = heading_from_style_id(style) {
            return Some(level);
        }
        if let Some(parts) = parts {
            if let Some(info) = parts.styles.get(style) {
                if let Some(level) = info.heading {
                    return Some(level);
                }
                if let Some(level) = heading_from_style_id(&info.name) {
                    return Some(level);
                }
            }
        }
    }
    if let Some(level) = paragraph.outline_level {
        return Some((level + 1).clamp(1, 6));
    }
    heuristic_heading(paragraph)
}

fn heading_from_style_id(style: &str) -> Option<i64> {
    let normalized: String = style
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if normalized == "title" {
        return Some(1);
    }
    if normalized == "subtitle" {
        return Some(2);
    }
    let digits = normalized.strip_prefix("heading")?;
    digits.parse::<i64>().ok().map(|level| level.clamp(1, 6))
}

fn heuristic_heading(paragraph: &Paragraph) -> Option<i64> {
    if paragraph.num_id.is_some() || !paragraph.all_bold {
        return None;
    }
    let text = paragraph_plain(paragraph);
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 140 || trimmed.contains('\n') {
        return None;
    }
    let size = paragraph.font_size.unwrap_or(0);
    if size >= 44 {
        Some(1)
    } else if size >= 36 {
        Some(2)
    } else if size >= 32 {
        Some(3)
    } else {
        None
    }
}

fn list_kind(paragraph: &Paragraph, parts: Option<&PackageParts>) -> Option<ListKind> {
    if let (Some(num_id), Some(parts)) = (paragraph.num_id.as_deref(), parts) {
        if num_id != "0" {
            if let Some(levels) = parts.numbering.get(num_id) {
                if let Some(kind) = levels.get(&paragraph.ilvl).or_else(|| levels.get(&0)) {
                    return Some(*kind);
                }
            }
            return Some(ListKind::Bullet);
        }
    }
    heuristic_list_kind(paragraph)
}

fn heuristic_list_kind(paragraph: &Paragraph) -> Option<ListKind> {
    let text = paragraph_plain(paragraph);
    let trimmed = text.trim_start_matches(['\t', ' ']);
    if trimmed.starts_with('•')
        || trimmed.starts_with('·')
        || trimmed.starts_with('▪')
        || trimmed.starts_with('◦')
        || trimmed.starts_with("- ")
    {
        return Some(ListKind::Bullet);
    }
    let mut saw_digit = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            continue;
        }
        if saw_digit && (ch == '.' || ch == ')' || ch == '\t' || ch == ' ') {
            return Some(ListKind::Ordered);
        }
        break;
    }
    None
}

fn strip_list_prefix(inlines: &mut Vec<Inline>) {
    let plain = inlines
        .iter()
        .filter_map(|inline| match inline {
            Inline::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    let trimmed = plain.trim_start_matches(['\t', ' ']);
    let prefix_len = if let Some(rest) = trimmed
        .strip_prefix('•')
        .or_else(|| trimmed.strip_prefix('·'))
        .or_else(|| trimmed.strip_prefix('▪'))
        .or_else(|| trimmed.strip_prefix('◦'))
    {
        plain.len() - rest.trim_start_matches(['\t', ' ']).len()
    } else if let Some(rest) = trimmed.strip_prefix("- ") {
        plain.len() - rest.len()
    } else {
        let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
        if digits > 0 {
            let after = &trimmed[digits..];
            if after.starts_with('.') || after.starts_with(')') || after.starts_with('\t') || after.starts_with(' ')
            {
                let skip = if after.starts_with('.') || after.starts_with(')') {
                    1
                } else {
                    0
                };
                let rest = after[skip..].trim_start_matches(['\t', ' ', '.']);
                plain.len() - rest.len()
            } else {
                0
            }
        } else {
            0
        }
    };
    if prefix_len == 0 {
        return;
    }
    let mut remaining = prefix_len;
    for inline in inlines.iter_mut() {
        if remaining == 0 {
            break;
        }
        if let Inline::Text { text, .. } = inline {
            let take = remaining.min(text.len());
            text.drain(..take);
            remaining -= take;
        }
    }
    inlines.retain(|inline| match inline {
        Inline::Text { text, .. } => !text.is_empty(),
        _ => true,
    });
}

fn paragraph_plain(paragraph: &Paragraph) -> String {
    paragraph
        .inlines
        .iter()
        .filter_map(|inline| match inline {
            Inline::Text { text, .. } => Some(text.as_str()),
            Inline::Break => Some("\n"),
            Inline::Image(_) => None,
        })
        .collect()
}

fn paragraph_all_bold(paragraph: &Paragraph) -> bool {
    let mut saw_text = false;
    for inline in &paragraph.inlines {
        if let Inline::Text { text, marks } = inline {
            if text.trim().is_empty() {
                continue;
            }
            saw_text = true;
            if !marks.bold {
                return false;
            }
        }
    }
    saw_text
}

fn plain_from_content(content: &[Value]) -> String {
    content
        .iter()
        .filter_map(|node| node.get("text").and_then(Value::as_str))
        .collect()
}

// ---------------------------------------------------------------- styles / numbering / rels

fn parse_styles(xml: &str) -> HashMap<String, StyleInfo> {
    let Ok(mut reader) = new_reader(xml) else {
        return HashMap::new();
    };
    let mut styles = HashMap::new();
    let mut current_id: Option<String> = None;
    let mut current = StyleInfo::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) | Ok(Event::Empty(tag)) => {
                match local_name(tag.name().as_ref()) {
                    "style" => {
                        current_id = attribute(&tag, "styleId");
                        current = StyleInfo::default();
                    }
                    "name" => current.name = attribute(&tag, "val").unwrap_or_default(),
                    "outlineLvl" => {
                        current.heading = attribute(&tag, "val")
                            .and_then(|v| v.parse::<i64>().ok())
                            .map(|level| (level + 1).clamp(1, 6));
                    }
                    _ => {}
                }
            }
            Ok(Event::End(tag)) if local_name(tag.name().as_ref()) == "style" => {
                if let Some(id) = current_id.take() {
                    if current.heading.is_none() {
                        current.heading = heading_from_style_id(&id)
                            .or_else(|| heading_from_style_id(&current.name));
                    }
                    styles.insert(id, current.clone());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    styles
}

fn parse_numbering(xml: &str) -> HashMap<String, HashMap<i64, ListKind>> {
    let Ok(mut reader) = new_reader(xml) else {
        return HashMap::new();
    };
    let mut abstracts: HashMap<String, HashMap<i64, ListKind>> = HashMap::new();
    let mut nums: HashMap<String, String> = HashMap::new();
    let mut current_abstract: Option<String> = None;
    let mut current_num: Option<String> = None;
    let mut current_ilvl: i64 = 0;

    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) | Ok(Event::Empty(tag)) => {
                match local_name(tag.name().as_ref()) {
                    "abstractNum" => {
                        current_abstract = attribute(&tag, "abstractNumId");
                    }
                    "lvl" => {
                        current_ilvl = attribute(&tag, "ilvl")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                    }
                    "numFmt" => {
                        if let Some(abs) = current_abstract.as_ref() {
                            let kind = match attribute(&tag, "val").as_deref() {
                                Some("bullet") => ListKind::Bullet,
                                _ => ListKind::Ordered,
                            };
                            abstracts
                                .entry(abs.clone())
                                .or_default()
                                .insert(current_ilvl, kind);
                        }
                    }
                    "num" => current_num = attribute(&tag, "numId"),
                    "abstractNumId" => {
                        if let (Some(num), Some(abs)) =
                            (current_num.as_ref(), attribute(&tag, "val"))
                        {
                            nums.insert(num.clone(), abs);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(tag)) => match local_name(tag.name().as_ref()) {
                "abstractNum" => current_abstract = None,
                "num" => current_num = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    nums.into_iter()
        .map(|(num_id, abs)| (num_id, abstracts.get(&abs).cloned().unwrap_or_default()))
        .collect()
}

fn parse_rels(xml: &str) -> HashMap<String, RelTarget> {
    let Ok(mut reader) = new_reader(xml) else {
        return HashMap::new();
    };
    let mut rels = HashMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) | Ok(Event::Empty(tag))
                if local_name(tag.name().as_ref()) == "Relationship" =>
            {
                let Some(id) = attribute(&tag, "Id") else {
                    continue;
                };
                let target = attribute(&tag, "Target").unwrap_or_default();
                let rel_type = attribute(&tag, "Type").unwrap_or_default();
                let kind = if rel_type.contains("/image") {
                    RelKind::Image
                } else if rel_type.contains("/hyperlink") {
                    RelKind::Hyperlink
                } else {
                    RelKind::Other
                };
                let target = if kind == RelKind::Image {
                    normalize_media_target(&target)
                } else {
                    target
                };
                rels.insert(id, RelTarget { target, kind });
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    rels
}

fn load_media<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    rels: &HashMap<String, RelTarget>,
) -> Result<HashMap<String, MediaBlob>, String> {
    let mut media = HashMap::new();
    for rel in rels.values() {
        if rel.kind != RelKind::Image || media.contains_key(&rel.target) {
            continue;
        }
        let Some(bytes) = read_zip_bytes(archive, &rel.target)? else {
            continue;
        };
        if bytes.len() > MAX_IMAGE_BYTES {
            continue;
        }
        media.insert(
            rel.target.clone(),
            MediaBlob {
                extension: extension_of(&rel.target),
                bytes,
            },
        );
    }
    Ok(media)
}

fn normalize_media_target(target: &str) -> String {
    let trimmed = target.trim_start_matches('/');
    if trimmed.starts_with("word/") {
        trimmed.to_string()
    } else {
        format!("word/{trimmed}")
    }
}

// ---------------------------------------------------------------- fallback / zip

fn fallback_text_blocks(xml: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let Ok(mut reader) = new_reader(xml) else {
        return blocks;
    };
    let mut in_text = false;
    let mut current = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) if local_name(tag.name().as_ref()) == "t" => in_text = true,
            Ok(Event::End(tag)) => match local_name(tag.name().as_ref()) {
                "t" => in_text = false,
                "p" => {
                    blocks.push(Block::Paragraph(Paragraph {
                        inlines: vec![Inline::Text {
                            text: std::mem::take(&mut current),
                            marks: Marks::default(),
                        }],
                        all_bold: false,
                        ..Paragraph::default()
                    }));
                }
                _ => {}
            },
            Ok(Event::Text(chunk)) if in_text => current.push_str(&chunk.xml10_content()),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if !current.trim().is_empty() {
        blocks.push(Block::Paragraph(Paragraph {
            inlines: vec![Inline::Text {
                text: current,
                marks: Marks::default(),
            }],
            ..Paragraph::default()
        }));
    }
    blocks
}

fn read_zip_text<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
) -> Result<Option<String>, String> {
    Ok(read_zip_bytes(archive, name)?.map(|bytes| crate::enhance::decode_bytes(&bytes)))
}

fn find_zip_text_ending<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    suffix: &str,
) -> Result<Option<String>, String> {
    let suffix = suffix.to_ascii_lowercase();
    let names: Vec<String> = (0..archive.len())
        .filter_map(|index| {
            archive
                .by_index(index)
                .ok()
                .and_then(|file| file.name().ok().map(|name| name.to_string()))
        })
        .collect();
    for name in names {
        if name.to_ascii_lowercase().ends_with(&suffix) {
            return read_zip_text(archive, &name);
        }
    }
    Ok(None)
}

fn read_zip_bytes<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
) -> Result<Option<Vec<u8>>, String> {
    let mut entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(format!("cannot read {name}: {error}")),
    };
    let mut buffer = Vec::new();
    entry
        .read_to_end(&mut buffer)
        .map_err(|error| format!("cannot read {name}: {error}"))?;
    Ok(Some(buffer))
}

fn doc_json(nodes: Vec<Value>) -> String {
    let content = if nodes.is_empty() {
        vec![json!({ "type": "paragraph" })]
    } else {
        nodes
    };
    serde_json::to_string(&json!({ "type": "doc", "content": content }))
        .unwrap_or_else(|_| EMPTY_DOC_JSON.to_string())
}

fn new_reader(xml: &str) -> Result<Reader<&[u8]>, String> {
    crate::xml_safety::reject_xml_dtd(xml)?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    Ok(reader)
}

fn read_event<'a>(reader: &mut Reader<&'a [u8]>, part: &str) -> Result<Event<'a>, String> {
    reader
        .read_event()
        .map_err(|error| format!("invalid XML in {part}: {error}"))
}

fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(index) => &name[index + 1..],
        None => name,
    }
}

fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    tag.attributes().flatten().find_map(|attr| {
        if local_name(attr.key.as_ref()) == name {
            attr.normalized_value(XmlVersion::Implicit1_0)
                .ok()
                .map(|value| value.into_owned())
        } else {
            None
        }
    })
}

fn resolve_entity(entity: &BytesRef<'_>) -> String {
    if let Ok(Some(ch)) = entity.resolve_char_ref() {
        return ch.to_string();
    }
    match entity.as_ref() {
        "lt" => "<".into(),
        "gt" => ">".into(),
        "amp" => "&".into(),
        "apos" => "'".into(),
        "quot" => "\"".into(),
        other => format!("&{other};"),
    }
}

fn on_off(tag: &BytesStart<'_>) -> bool {
    !matches!(
        attribute(tag, "val").as_deref(),
        Some("0" | "false" | "off" | "none")
    )
}

fn map_align(value: &str) -> Option<String> {
    match value {
        "center" => Some("center".into()),
        "right" | "end" => Some("right".into()),
        "both" | "justify" => Some("justify".into()),
        "left" | "start" => Some("left".into()),
        _ => None,
    }
}

fn normalize_color(value: &str) -> String {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        format!("#{hex}")
    } else {
        value.to_string()
    }
}

fn marks_eq(left: &Marks, right: &Marks) -> bool {
    left.bold == right.bold
        && left.italic == right.italic
        && left.underline == right.underline
        && left.strike == right.strike
        && left.highlight == right.highlight
        && left.color == right.color
        && left.href == right.href
}

fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase()
}

fn sanitize_image_ext(ext: &str) -> &str {
    match ext {
        "jpg" | "jpeg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "svg" => "svg",
        _ => "png",
    }
}

fn is_web_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, body) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn zip_xml(entries: &[(&str, &str)]) -> Vec<u8> {
        let owned: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(name, body)| (*name, body.as_bytes()))
            .collect();
        zip_with(&owned)
    }

    const DOCUMENT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Prvá kapitola</w:t></w:r></w:p>
    <w:p><w:r><w:t xml:space="preserve">Ahoj </w:t></w:r><w:r><w:t>svet &amp; spol.</w:t></w:r></w:p>
    <w:p/>
    <w:p><w:r><w:t>Riadok</w:t><w:br/><w:t>druhý</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

    #[test]
    fn docx_paragraphs_and_headings() {
        let json = docx_bytes_to_tiptap(&zip_xml(&[("word/document.xml", DOCUMENT_XML)])).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        let nodes = doc["content"].as_array().unwrap();

        assert_eq!(nodes[0]["type"], "heading");
        assert_eq!(nodes[0]["attrs"]["level"], 1);
        assert_eq!(nodes[0]["content"][0]["text"], "Prvá kapitola");

        assert_eq!(nodes[1]["type"], "paragraph");
        assert_eq!(nodes[1]["content"][0]["text"], "Ahoj svet & spol.");

        assert_eq!(nodes[2]["type"], "paragraph");

        let breaks = nodes[3]["content"].as_array().unwrap();
        assert_eq!(breaks[0]["text"], "Riadok");
        assert_eq!(breaks[1]["type"], "hardBreak");
        assert_eq!(breaks[2]["text"], "druhý");
    }

    #[test]
    fn keeps_marks_lists_tables_and_links() {
        let xml = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p>
      <w:r><w:rPr><w:b/></w:rPr><w:t>tučný</w:t></w:r>
      <w:r><w:t xml:space="preserve"> a </w:t></w:r>
      <w:r><w:rPr><w:i/></w:rPr><w:t>šikmý</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>
      <w:r><w:t>Položka</w:t></w:r>
    </w:p>
    <w:p>
      <w:hyperlink r:id="rId9"><w:r><w:t>Odkaz</w:t></w:r></w:hyperlink>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:trPr><w:tblHeader/></w:trPr>
        <w:tc><w:p><w:r><w:t>Meno</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Suma</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Anna</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>12</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
        let numbering = r#"<?xml version="1.0"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum>
  <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
</w:numbering>"#;
        let rels = r#"<?xml version="1.0"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com" TargetMode="External"/>
</Relationships>"#;
        let json = docx_bytes_to_tiptap(&zip_xml(&[
            ("word/document.xml", xml),
            ("word/numbering.xml", numbering),
            ("word/_rels/document.xml.rels", rels),
        ]))
        .unwrap();
        assert!(json.contains("\"bold\""));
        assert!(json.contains("\"italic\""));
        assert!(json.contains("bulletList"));
        assert!(json.contains("Položka"));
        assert!(json.contains("https://example.com"));
        assert!(json.contains("\"table\""));
        assert!(json.contains("Anna"));
        assert!(json.contains("tableHeader"));
    }

    #[test]
    fn extracts_embedded_images() {
        let xml = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <w:body>
    <w:p><w:r><w:drawing><a:blip r:embed="rId4"/></w:drawing></w:r></w:p>
  </w:body>
</w:document>"#;
        let rels = r#"<?xml version="1.0"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
</Relationships>"#;
        let png = [0x89, b'P', b'N', b'G', 0, 1, 2, 3];
        let imported = import_docx(&zip_with(&[
            ("word/document.xml", xml.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/image1.png", &png),
        ]))
        .unwrap();
        assert_eq!(imported.images.len(), 1);
        assert!(imported.content_json.contains("scribe-docx-img://0"));
        let stripped = docx_bytes_to_tiptap(&zip_with(&[
            ("word/document.xml", xml.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/image1.png", &png),
        ]))
        .unwrap();
        assert!(!stripped.contains("scribe-docx-img://"));
    }

    #[test]
    fn textutil_like_lists_become_lists() {
        let xml = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:rPr><w:b/><w:sz w:val="48"/></w:rPr><w:t>Projekt Alpha</w:t></w:r></w:p>
    <w:p><w:r><w:t>•</w:t><w:tab/><w:t>Prvá položka</w:t></w:r></w:p>
    <w:p><w:r><w:t>1</w:t><w:tab/><w:t>Krok jedna</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let json = docx_bytes_to_tiptap(&zip_xml(&[("word/document.xml", xml)])).unwrap();
        assert!(json.contains("heading"));
        assert!(json.contains("bulletList"));
        assert!(json.contains("Prvá položka"));
        assert!(json.contains("orderedList"));
        assert!(json.contains("Krok jedna"));
    }

    #[test]
    fn docx_without_document_part_fails() {
        let error = docx_bytes_to_tiptap(&zip_xml(&[("word/styles.xml", "<x/>")])).unwrap_err();
        assert!(error.contains("word/document.xml"));
    }

    #[test]
    fn non_zip_bytes_fail() {
        assert!(docx_bytes_to_tiptap(b"plain text").is_err());
    }

    #[test]
    fn empty_docx_body_yields_empty_doc() {
        let json = docx_bytes_to_tiptap(&zip_xml(&[(
            "word/document.xml",
            "<w:document><w:body/></w:document>",
        )]))
        .unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        let empty: Value = serde_json::from_str(EMPTY_DOC_JSON).unwrap();
        assert_eq!(doc, empty);
    }

    #[test]
    fn ole_package_is_rejected() {
        let error = import_docx(&[0xd0, 0xcf, 0x11, 0xe0, 0, 0]).unwrap_err();
        assert!(error.contains(".docx"));
    }

    #[test]
    fn heading_styles_map_to_levels() {
        let xml = |style: &str| {
            format!(
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>Nadpis</w:t></w:r></w:p></w:body></w:document>"#
            )
        };
        let level = |style: &str| {
            let json = docx_document_xml_to_tiptap(&xml(style)).unwrap();
            let doc: Value = serde_json::from_str(&json).unwrap();
            doc["content"][0]["attrs"]["level"].as_i64()
        };
        assert_eq!(level("Heading1"), Some(1));
        assert_eq!(level("heading 3"), Some(3));
        assert_eq!(level("Heading9"), Some(6));
        assert_eq!(level("Title"), Some(1));
        let body = docx_document_xml_to_tiptap(&xml("BodyText")).unwrap();
        assert!(body.contains("\"paragraph\""));
        assert!(!body.contains("\"heading\""));
    }
}
