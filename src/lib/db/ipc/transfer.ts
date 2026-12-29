import { noteCaught } from '@/lib/debug'
import { invoke } from '@/lib/tauri'
import { cacheDocument, clearDocumentCache } from '@/lib/cache/document-cache'
import type { Document, ExportResult, StorageDiskUsage, StorageSettings } from '@/lib/db/ipc/documents'

export const clearAllDocuments = async () => {
  const count = await invoke<number>('clear_all_documents')
  clearDocumentCache()
  return count
}

export const getStorageSettings = () =>
  invoke<StorageSettings>('get_storage_settings')

export const pickDocumentsDirectory = () =>
  invoke<StorageSettings | null>('pick_documents_directory')

export const revealInFinder = (path: string) =>
  invoke<void>('reveal_in_finder', { path })

export const revealDocumentsDirectory = () =>
  invoke<void>('reveal_documents_directory')

export const getStorageDiskUsage = (path?: string | null) =>
  invoke<StorageDiskUsage>('get_storage_disk_usage', { path: path ?? null })

/** Local ClamAV CLI status (`clamscan` / `clamdscan` on PATH). */
export type AntivirusEngine = 'none' | 'clamscan' | 'clamdscan'
export type ScanVerdict = 'clean' | 'infected' | 'unavailable' | 'skipped'

export type AntivirusStatus = {
  engine: AntivirusEngine
  available: boolean
  binaryPath?: string | null
  version?: string | null
  detail: string
  installHint: string
}

export type ThreatHit = {
  name: string
  path: string
}

export type AntivirusScanReport = {
  engine: AntivirusEngine
  verdict: ScanVerdict
  path: string
  threats: ThreatHit[]
  rawSummary: string
  durationMs: number
}

export type AntivirusBatchReport = {
  scanned: number
  clean: number
  infected: number
  unavailable: number
  skipped: number
  reports: AntivirusScanReport[]
  durationMs: number
}

export type AntivirusSelfTestReport = {
  engine: AntivirusEngine
  passed: boolean
  detail: string
  scan: AntivirusScanReport
}

export type QuarantineEntry = {
  id: string
  originalPath: string
  quarantinedPath: string
  threatName?: string | null
  reason: string
  quarantinedAt: number
  sizeBytes: number
}

export type FileHealthReport = {
  integrity: {
    kind: string
    status: 'ok' | 'suspect' | 'corrupt'
    sizeBytes: number
    issues: Array<{ code: string; message: string }>
    checks: string[]
  }
  antivirus: AntivirusScanReport
}

export const antivirusStatus = () => invoke<AntivirusStatus>('antivirus_status')

export const antivirusSelfTest = () => invoke<AntivirusSelfTestReport>('antivirus_self_test')

export const antivirusScanPath = (path: string, timeoutSecs?: number | null) =>
  invoke<AntivirusScanReport>('antivirus_scan_path', {
    path,
    timeoutSecs: timeoutSecs ?? null,
  })

export const antivirusScanStorageFile = (path: string, timeoutSecs?: number | null) =>
  invoke<AntivirusScanReport>('antivirus_scan_storage_file', {
    path,
    timeoutSecs: timeoutSecs ?? null,
  })

export const antivirusScanStorageTree = (options?: {
  path?: string | null
  recursive?: boolean
  maxFiles?: number
}) =>
  invoke<AntivirusBatchReport>('antivirus_scan_storage_tree', {
    path: options?.path ?? null,
    recursive: options?.recursive ?? true,
    maxFiles: options?.maxFiles ?? 200,
  })

export const antivirusCheckStorageHealth = (path: string) =>
  invoke<FileHealthReport>('antivirus_check_storage_health', { path })

export const antivirusQuarantineStorageFile = (
  path: string,
  reason?: string | null,
  threatName?: string | null,
) =>
  invoke<QuarantineEntry>('antivirus_quarantine_storage_file', {
    path,
    reason: reason ?? null,
    threatName: threatName ?? null,
  })

export const antivirusQuarantineExternalPath = (
  path: string,
  reason?: string | null,
  threatName?: string | null,
) =>
  invoke<QuarantineEntry>('antivirus_quarantine_external_path', {
    path,
    reason: reason ?? null,
    threatName: threatName ?? null,
  })

export const antivirusListQuarantine = () =>
  invoke<QuarantineEntry[]>('antivirus_list_quarantine')

export const antivirusRestoreQuarantine = (id: string) =>
  invoke<string>('antivirus_restore_quarantine', { id })

export const antivirusPurgeQuarantine = (id: string) =>
  invoke<void>('antivirus_purge_quarantine', { id })

export const antivirusPurgeAllQuarantine = () =>
  invoke<number>('antivirus_purge_all_quarantine')

export const antivirusPickAndScan = (timeoutSecs?: number | null) =>
  invoke<AntivirusScanReport | null>('antivirus_pick_and_scan', {
    timeoutSecs: timeoutSecs ?? null,
  })

/** Native open dialog that grants the path in Rust (never pass arbitrary JS paths to grant). */
export const pickAndGrantPath = (options?: { title?: string; directory?: boolean }) =>
  invoke<string | null>('pick_and_grant_path', {
    title: options?.title ?? null,
    directory: options?.directory ?? null,
  })

/** Native save dialog that grants the chosen path for a subsequent write. */
export const pickAndGrantSavePath = (options?: {
  title?: string
  defaultPath?: string
  filters?: Array<{ name: string; extensions: string[] }>
}) =>
  invoke<string | null>('pick_and_grant_save_path', {
    title: options?.title ?? null,
    defaultPath: options?.defaultPath ?? null,
    filters: options?.filters ?? null,
  })

/** Grant paths after a native window drop (also handled in Rust on_window_event). */
export const grantDroppedPaths = (paths: string[]) =>
  invoke<void>('grant_dropped_paths', { paths })

export const readTextFile = async (path: string) => {
  const result = await readTextFileDecoded(path)
  return result.text
}

export type ReadTextFileResult = {
  text: string
  encoding: string
  converted: boolean
}

export const readTextFileDecoded = async (path: string) =>
  invoke<ReadTextFileResult>('read_text_file', { path })

export const readBinaryFile = async (path: string) =>
  invoke<number[]>('read_binary_file', { path })

export const writeTextFile = async (path: string, contents: string) =>
  invoke<void>('write_text_file', { path, contents })

export const saveDocumentOcr = (documentId: string, imagePath: string, text: string) =>
  invoke<void>('save_document_ocr', { documentId, imagePath, text })

export type PickAndImportFailure = { path: string; error: string }
export type PickAndImportResult = {
  imported: Document[]
  failed: PickAndImportFailure[]
}

/** Multi-file import via native Rust picker (grants PathAccessGate). */
export const pickAndImportFiles = async () => {
  const { readAntivirusPolicy } = await import('@/lib/antivirus/prefs')
  return invoke<PickAndImportResult | null>('pick_and_import_file', {
    antivirusPolicy: readAntivirusPolicy(),
  })
}

/** Folder picker → import every supported file under the tree. */
export const pickAndImportFolder = async () => {
  const { readAntivirusPolicy } = await import('@/lib/antivirus/prefs')
  return invoke<PickAndImportResult | null>('pick_and_import_folder', {
    antivirusPolicy: readAntivirusPolicy(),
  })
}

/** Expand directories in a drop/open path list to importable file paths. */
export const expandImportPaths = (paths: string[]) =>
  invoke<string[]>('expand_import_paths', { paths })

export type ConvertedTextFile = {
  path: string
  fileName: string
  format: string
  contentJson: string
  preview?: string
  encoding?: string
  convertedEncoding?: boolean
  truncated?: boolean
  warning?: string | null
  byteSize?: number
}

export const convertTextFileToTiptap = async (path: string) => {
  const { readAntivirusPolicy } = await import('@/lib/antivirus/prefs')
  return invoke<ConvertedTextFile>('convert_text_file_to_tiptap', {
    path,
    antivirusPolicy: readAntivirusPolicy(),
  })
}

export const pickAndConvertTextFiles = async () => {
  const { readAntivirusPolicy } = await import('@/lib/antivirus/prefs')
  return invoke<ConvertedTextFile[] | null>('pick_and_convert_text_files', {
    antivirusPolicy: readAntivirusPolicy(),
  })
}

export const importFile = async (path: string) => {
  const [
    { isPagesPath, importPagesDocumentFromPath },
    { isNumbersPath, importNumbersDocumentFromPath },
    { isKeynotePath, importKeynoteDocumentFromPath },
    { isLegacyExcelPath },
    { isWordDocxPath, isLegacyWordDocPath, importWordDocumentFromPath },
    { readAntivirusPolicy },
  ] = await Promise.all([
    import('@/lib/import/pages'),
    import('@/lib/import/numbers'),
    import('@/lib/import/keynote'),
    import('@/lib/import/excel-xlsx'),
    import('@/lib/import/word-docx'),
    import('@/lib/antivirus/prefs'),
  ])

  const antivirusPolicy = readAntivirusPolicy()

  // Legacy .xls is unsupported (convert to .xlsx). Modern xlsx/csv go through Rust.
  if (isLegacyExcelPath(path)) {
    throw new Error(
      'Toto je starý formát Excel (.xls). Uložte ho v Exceli ako .xlsx a skúste znova.',
    )
  }

  if (isPagesPath(path)) {
    return importPagesDocumentFromPath(path)
  }

  if (isNumbersPath(path)) {
    return importNumbersDocumentFromPath(path)
  }

  if (isKeynotePath(path)) {
    return importKeynoteDocumentFromPath(path)
  }

  if (isWordDocxPath(path) || isLegacyWordDocPath(path)) {
    const { assertImportAllowedByAntivirus } = await import('@/lib/antivirus/scan-import')
    await assertImportAllowedByAntivirus(path)
    return importWordDocumentFromPath(path)
  }

  return cacheDocument(
    await invoke<Document>('import_file', { path, antivirusPolicy }),
  )
}

const NATIVE_EXPORT_FORMATS = new Set([
  'md',
  'txt',
  'html',
  'html-zip',
  'epub',
  'csv',
  'json',
  'opml',
])

/** Export from SQLite by document id — TipTap blob never crosses IPC. */
export const exportDocumentById = (
  documentId: string,
  format: 'md' | 'txt' | 'html' | 'html-zip' | 'epub' | 'csv' | 'json' | 'opml',
) =>
  invoke<ExportResult | null>('export_document_by_id', {
    input: { documentId, format },
  })

export const compileDocuments = (title: string, chapterIds: string[]) =>
  invoke<Document>('compile_documents', {
    input: { title, chapterIds },
  }).then(cacheDocument)

export type DiffDocumentRevisionsResult = {
  lines: Array<{ type: 'unchanged' | 'added' | 'removed'; text: string }>
  added: number
  removed: number
  oldText: string
  newText: string
  sideBySideRows: import('@/lib/revisions/diff-text').SideBySideRow[]
}

export const diffDocumentRevisions = (
  documentId: string,
  oldRevisionId: string,
  newRevisionId: string,
  currentPlainText?: string,
  options?: { changesOnly?: boolean; contextLines?: number },
) =>
  invoke<DiffDocumentRevisionsResult>('diff_document_revisions', {
    input: {
      documentId,
      oldRevisionId,
      newRevisionId,
      currentPlainText: currentPlainText ?? null,
      changesOnly: options?.changesOnly ?? null,
      contextLines: options?.contextLines ?? null,
    },
  })

export type DiffPlainTextsResult = {
  lines: Array<{ type: 'unchanged' | 'added' | 'removed'; text: string }>
  added: number
  removed: number
  sideBySideRows: import('@/lib/revisions/diff-text').SideBySideRow[]
}

export const diffPlainTexts = (oldText: string, newText: string) =>
  invoke<DiffPlainTextsResult>('diff_plain_texts', { oldText, newText })

export const convertTiptap = (contentJson: string, format: 'plain' | 'markdown') =>
  invoke<string>('convert_tiptap', { contentJson, format })

export const invokeMatchDocumentChatIntent = (question: string) =>
  invoke<string | null>('match_document_chat_intent', { question })

export const invokeParseMetaTag = (raw: string) =>
  invoke<{ raw: string; kind: string; value: string }>('parse_meta_tag', { raw })

export const invokeDocumentMatchesMetaFilters = (
  tags: string[],
  filters: { status?: string | null; project?: string | null; year?: string | null },
) =>
  invoke<boolean>('document_matches_meta_filters', {
    tags,
    filters: {
      status: filters.status ?? null,
      project: filters.project ?? null,
      year: filters.year ?? null,
    },
  })

export const invokeParseAliases = (tags: string[]) =>
  invoke<string[]>('parse_aliases', { tags })

export const invokeAddAliasTag = (tags: string[], alias: string) =>
  invoke<string[]>('add_alias_tag', { tags, alias })

export const invokeDocumentMatchesTitleOrAlias = (
  title: string,
  tags: string[],
  query: string,
) => invoke<boolean>('document_matches_title_or_alias', { title, tags, query })

export type ParsedWikiLinkDto = {
  title: string
  heading: string | null
  alias: string | null
  displayLabel: string
}

export const invokeParseWikiLinkRaw = (raw: string) =>
  invoke<ParsedWikiLinkDto>('parse_wiki_link_raw', { raw })

export const invokeFormatWikiLinkRenderText = (input: {
  label: string
  linkTitle?: string | null
  heading?: string | null
}) =>
  invoke<string>('format_wiki_link_render_text', {
    input: {
      label: input.label,
      linkTitle: input.linkTitle ?? null,
      heading: input.heading ?? null,
    },
  })

export type WikiGhostCandidateDto = { id: string; title: string; phrase: string }
export type WikiGhostMatchDto = WikiGhostCandidateDto & { start: number; end: number }

export const invokeFindWikiGhostMatch = (
  paragraph: string,
  candidates: WikiGhostCandidateDto[],
  minLength?: number,
) =>
  invoke<WikiGhostMatchDto | null>('find_wiki_ghost_match', {
    paragraph,
    candidates,
    minLength: minLength ?? null,
  })

export type AgendaBucketIdDto = 'overdue' | 'today' | 'upcoming' | 'later'

export const invokeAgendaBucketForDue = (
  dueHint: string | null | undefined,
  nowMs: number,
  offsetMinutesEast = -new Date().getTimezoneOffset(),
) =>
  invoke<AgendaBucketIdDto>('agenda_bucket_for_due', {
    dueHint: dueHint ?? null,
    nowMs,
    offsetMinutesEast,
  })

export const invokeGroupTasksByAgenda = (
  tasks: import('@/lib/db/nlp-api').DocumentTask[],
  nowMs: number,
  offsetMinutesEast = -new Date().getTimezoneOffset(),
) =>
  invoke<Array<{ id: AgendaBucketIdDto; items: import('@/lib/db/nlp-api').DocumentTask[] }>>(
    'group_tasks_by_agenda',
    { tasks, nowMs, offsetMinutesEast },
  )

export const invokeExtensionForLanguage = (language: string | null | undefined) =>
  invoke<string>('extension_for_language', { language: language ?? null })

export const invokeExtractFirstCodeBlock = (contentJson: string) =>
  invoke<{ language: string | null; code: string } | null>('extract_first_code_block', {
    contentJson,
  })

export const renderDocumentHtml = (documentId: string, includeTitleHeading = true) =>
  invoke<string>('render_document_html', {
    documentId,
    includeTitleHeading,
  })

export const exportDocument = async (
  html: string,
  plainText: string,
  title: string,
  format: 'pdf' | 'docx' | 'txt' | 'pages' | 'md' | 'html' | 'html-zip' | 'epub',
  markdown?: string,
  pageSetup?: import('@/lib/editor/page-setup').PageSetup,
  options?: { documentId?: string },
) => {
  if (
    options?.documentId &&
    NATIVE_EXPORT_FORMATS.has(format) &&
    format !== 'pdf'
  ) {
    try {
      return await exportDocumentById(
        options.documentId,
        format as 'md' | 'txt' | 'html' | 'html-zip' | 'epub',
      )
    } catch (error) {
      noteCaught('ipc', 'native export failed; falling back to blob export', error)
    }
  }

  if (format === 'pdf') {
    const { generatePdfFromHtml } = await import('@/lib/export/pdf')
    const { dataBase64 } = await generatePdfFromHtml(html, { pageSetup, title })
    return invoke<ExportResult | null>('export_pdf_bytes', {
      input: { title, dataBase64 },
    })
  }

  return invoke<ExportResult | null>('export_document', {
    input: {
      html,
      plainText: format === 'md' ? (markdown ?? plainText) : plainText,
      title,
      format,
    },
  })
}

export const previewPdfExport = async (
  html: string,
  _plainText: string,
  title: string,
  pageSetup?: import('@/lib/editor/page-setup').PageSetup,
) => {
  const { generatePdfFromHtml } = await import('@/lib/export/pdf')
  const { dataBase64 } = await generatePdfFromHtml(html, { pageSetup, title })
  return { dataBase64 }
}
