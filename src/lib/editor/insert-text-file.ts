import type { Editor, JSONContent } from '@tiptap/react'
import {
  convertTextFileToTiptap,
  pickAndConvertTextFiles,
  type ConvertedTextFile,
} from '@/lib/db/api'
import { requestInsertPreviewDialog } from '@/lib/insert-preview-dialog'
import { noteCaught } from '@/lib/debug'

const INSERTABLE_FILE_EXT =
  /\.(txt|md|markdown|mdx|csv|tsv|xml|xsd|xsl|xslt|rss|atom|plist|xlsx|xlsm|ods|json|jsonc|jsonl|ndjson|ya?ml|toml|html|htm|odt|rtf|rs|py|pyw|pyi|ts|tsx|js|jsx|mjs|cjs|go|java|kt|kts|swift|c|h|hh|hpp|hxx|cc|cpp|cxx|cs|fs|fsi|fsx|rb|php|lua|r|pl|pm|sql|css|scss|sass|less|sh|bash|zsh|fish|ps1|bat|cmd|svg|vue|svelte|graphql|gql|proto|diff|patch|log|dart|scala|zig|nim|nix|tf|hcl|ini|cfg|conf|env|tex|latex|astro|sol|wasm|wat|gradle|groovy|elm|hs|clj|cljs|erl|ex|exs|ml)$/i

const INSERTABLE_BASENAMES = /^(dockerfile|makefile|gnumakefile|cmakelists\.txt)(\.|$)/i

export function isInsertableTextPath(path: string): boolean {
  const name = path.trim().split(/[/\\]/).pop() ?? ''
  const lower = name.toLowerCase()
  if (lower.endsWith('.scribe.json') || lower.endsWith('.scribe')) return false
  return INSERTABLE_FILE_EXT.test(name) || INSERTABLE_BASENAMES.test(name)
}

export function filterInsertableTextPaths(paths: string[]): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const path of paths) {
    const trimmed = path.trim()
    if (!trimmed || seen.has(trimmed) || !isInsertableTextPath(trimmed)) continue
    seen.add(trimmed)
    out.push(trimmed)
  }
  return out
}

export function nodesFromConvertedTextFile(file: ConvertedTextFile): JSONContent[] {
  try {
    const doc = JSON.parse(file.contentJson) as JSONContent
    if (Array.isArray(doc.content) && doc.content.length > 0) {
      return doc.content
    }
  } catch (error) {
    noteCaught('fe', 'converted text file JSON parse failed', error)
  }
  return [{ type: 'paragraph' }]
}

export function insertConvertedTextFiles(
  editor: Editor,
  files: ConvertedTextFile[],
  pos?: number,
) {
  let insertPos = pos
  for (const file of files) {
    const nodes = nodesFromConvertedTextFile(file)
    if (insertPos !== undefined) {
      editor.chain().focus().insertContentAt(insertPos, nodes).run()
      insertPos += nodes.length
    } else {
      editor.chain().focus().insertContent(nodes).run()
    }
  }
}

async function convertInsertablePaths(paths: string[]): Promise<{
  converted: ConvertedTextFile[]
  failed: Array<{ path: string; error: string }>
}> {
  const converted: ConvertedTextFile[] = []
  const failed: Array<{ path: string; error: string }> = []
  for (const path of filterInsertableTextPaths(paths)) {
    try {
      converted.push(await convertTextFileToTiptap(path))
    } catch (error) {
      failed.push({ path, error: String(error) })
    }
  }
  return { converted, failed }
}

async function previewThenInsert(
  editor: Editor,
  converted: ConvertedTextFile[],
  pos?: number,
): Promise<number> {
  if (converted.length === 0) return 0
  const accepted = await requestInsertPreviewDialog(converted)
  if (!accepted) return 0
  insertConvertedTextFiles(editor, converted, pos)
  return converted.length
}

export async function insertTextFilesFromPaths(
  editor: Editor,
  paths: string[],
  pos?: number,
) {
  const { converted, failed } = await convertInsertablePaths(paths)
  if (converted.length === 0) {
    if (failed.length > 0) {
      throw new Error(failed.map((item) => item.error).join('\n'))
    }
    return 0
  }
  const inserted = await previewThenInsert(editor, converted, pos)
  if (failed.length > 0) {
    throw new Error(failed.map((item) => item.error).join('\n'))
  }
  return inserted
}

export async function pickAndInsertTextFiles(editor: Editor): Promise<number> {
  const files = await pickAndConvertTextFiles()
  if (!files?.length) return 0
  return previewThenInsert(editor, files)
}
