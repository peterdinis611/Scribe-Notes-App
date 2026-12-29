import { invoke } from '@/lib/tauri'
import type { Document } from '@/lib/db/api'
import { createDocument, updateDocument } from '@/lib/db/api'
import { cacheDocument } from '@/lib/cache/document-cache'
import {
  isOleWordDoc,
  isZipArchive,
  readScopedBinaryFile,
} from '@/lib/fs/read-scoped-binary'
import {
  EMPTY_DOC_JSON,
  normalizeDocJson,
  titleFromHtml,
} from '@/lib/import/html-content'
import { getImportExtensions } from '@/lib/import/import-extensions'
import { importTitleFromPath } from '@/lib/import/import-path'
import {
  createImportImageToken,
  materializeImportImages,
  type PendingImportImage,
} from '@/lib/import/word-images'

const DOCX_EXTENSION = /\.docx$/i
const LEGACY_DOC_EXTENSION = /\.doc$/i

export function isWordDocxPath(path: string) {
  return DOCX_EXTENSION.test(path)
}

export function isLegacyWordDocPath(path: string) {
  return LEGACY_DOC_EXTENSION.test(path) && !DOCX_EXTENSION.test(path)
}

export { importTitleFromPath, titleFromHtml as titleFromWordHtml }

function yieldToMain() {
  return new Promise<void>((resolve) => {
    window.setTimeout(resolve, 0)
  })
}

const MAMMOTH_STYLE_MAP = [
  "p[style-name='Title'] => h1:fresh",
  "p[style-name='Subtitle'] => h2:fresh",
  "p[style-name='Heading 1'] => h1:fresh",
  "p[style-name='Heading 2'] => h2:fresh",
  "p[style-name='Heading 3'] => h3:fresh",
  "p[style-name='heading 1'] => h1:fresh",
  "p[style-name='heading 2'] => h2:fresh",
  "p[style-name='heading 3'] => h3:fresh",
  "r[style-name='Strong'] => strong",
  "r[style-name='Emphasis'] => em",
]

/** Make Mammoth HTML safe for TipTap: unwrap junk, keep tables/lists/images. */
export function sanitizeWordHtml(html: string): string {
  return html
    .replace(/<\/?(?:o|w|v|m):[^>]*>/gi, '')
    .replace(/<a\b([^>]*)>\s*<\/a>/gi, '')
    .replace(/<img\b([^>]*?)\/?>/gi, (_match, attrs: string) => {
      const src = /(?:^|\s)src\s*=\s*("([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(attrs)
      const value = src?.[2] ?? src?.[3] ?? src?.[4] ?? ''
      if (!value.trim()) return ''
      return `<img${attrs}>`
    })
    .replace(/<table\b/gi, '<table')
    .trim()
}

function htmlToPlainDocJson(html: string): string {
  const text = html
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/(p|h[1-6]|li|tr|div)>/gi, '\n\n')
    .replace(/<[^>]+>/g, '')
    .replace(/&nbsp;/g, ' ')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/\n{3,}/g, '\n\n')
    .trim()

  if (!text) return EMPTY_DOC_JSON

  return JSON.stringify({
    type: 'doc',
    content: text.split(/\n{2,}/).map((paragraph) => ({
      type: 'paragraph',
      content: [{ type: 'text', text: paragraph.replace(/\s+/g, ' ').trim() }],
    })),
  })
}

export async function convertDocxBytesToContentJson(bytes: Uint8Array): Promise<{
  contentJson: string
  html: string
  pendingImages: Map<string, PendingImportImage>
}> {
  const [{ default: mammoth }, { generateJSON }] = await Promise.all([
    import('mammoth'),
    import('@tiptap/html'),
  ])

  const arrayBuffer = bytes.buffer.slice(
    bytes.byteOffset,
    bytes.byteOffset + bytes.byteLength,
  ) as ArrayBuffer

  const pendingImages = new Map<string, PendingImportImage>()
  let nextImageIndex = 0

  const result = await mammoth.convertToHtml(
    { arrayBuffer },
    {
      ignoreEmptyParagraphs: false,
      styleMap: MAMMOTH_STYLE_MAP,
      convertImage: mammoth.images.imgElement(async (image) => {
        const token = createImportImageToken(nextImageIndex)
        nextImageIndex += 1
        pendingImages.set(token, {
          buffer: Uint8Array.from(await image.read()).buffer as ArrayBuffer,
          contentType: image.contentType,
        })
        return { src: token }
      }),
    },
  )

  const html = sanitizeWordHtml(result.value)
  if (!html.trim()) {
    return {
      html: '',
      contentJson: EMPTY_DOC_JSON,
      pendingImages,
    }
  }

  await yieldToMain()

  try {
    const extensions = getImportExtensions()
    const doc = generateJSON(`<div class="document-content">${html}</div>`, extensions)
    return {
      html,
      contentJson: normalizeDocJson(doc),
      pendingImages,
    }
  } catch {
    return {
      html,
      contentJson: htmlToPlainDocJson(html),
      pendingImages,
    }
  }
}

async function importWordViaRust(path: string): Promise<Document> {
  return cacheDocument(await invoke<Document>('import_file', { path }))
}

export async function importWordDocumentFromPath(path: string): Promise<Document> {
  if (isLegacyWordDocPath(path)) {
    return importWordViaRust(path)
  }

  const bytes = await readScopedBinaryFile(path)

  if (bytes.length === 0) {
    throw new Error('Súbor sa nepodarilo prečítať alebo je prázdny.')
  }

  if (isOleWordDoc(bytes) || !isZipArchive(bytes)) {
    return importWordViaRust(path)
  }

  const fallbackTitle = importTitleFromPath(path, 'Import z Wordu')

  try {
    const { contentJson, html, pendingImages } = await convertDocxBytesToContentJson(bytes)
    const title = titleFromHtml(html, fallbackTitle)

    const created = await createDocument({
      title,
      contentJson,
    })

    if (pendingImages.size === 0) {
      return cacheDocument(created)
    }

    const materialized = await materializeImportImages(
      created.id,
      contentJson,
      pendingImages,
    )

    if (materialized === contentJson) {
      return cacheDocument(created)
    }

    return cacheDocument(
      await updateDocument({
        id: created.id,
        contentJson: materialized,
      }),
    )
  } catch {
    return importWordViaRust(path)
  }
}
