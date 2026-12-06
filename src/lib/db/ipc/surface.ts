import { invoke } from '@/lib/tauri'

export type UiDocsGroup = {
  id: string
  topics: string[]
}

export type UiDocsTopicTip = {
  topicId: string
  tipKey: string
  shortcut?: string
}

export type UiManifest = {
  version: string
  shortVersion: string
  whatsNewHighlights: string[]
  whatsNewTagKeys: string[]
  settingsSectionIds: string[]
  privacyArticleIds: string[]
  privacyEffectiveDate: string
  editionMarkKey: string
  docsTopicIds: string[]
  docsQuickLinks: string[]
  docsGroups: UiDocsGroup[]
  docsTopicTips: UiDocsTopicTip[]
  uiSkinIds: string[]
  smartFilterIds: string[]
  libraryViewIds: string[]
  shortcutIds: string[]
  agentRoleIds: string[]
  agentRecipeIds: string[]
  templateCategoryIds: string[]
  pluginPresetIds: string[]
  statusTagValues: string[]
  paperSizeIds: string[]
  pinnedLanguageIds: string[]
  localeSectionGroupIds: string[]
  globalShortcutIds: string[]
  uiFontPresetIds: string[]
  routePaths: {
    home: string
    document: string
    docs: string
    graph: string
    plugins: string
    storageMode: string
    settingsPrefix: string
  }
  documentStylePresetIds: string[]
  themePresetIds: string[]
  builtInLocales: string[]
  paragraphStyleIds: string[]
  headingLevels: number[]
}

export type AppVersionInfo = {
  version: string
  shortVersion: string
}

export const getUiManifest = () => invoke<UiManifest>('get_ui_manifest')

export const getAppVersionInfo = () => invoke<AppVersionInfo>('get_app_version_info')

export const listSettingsSectionIds = () => invoke<string[]>('list_settings_section_ids')

export const generateRandomThemeNative = (scheme?: 'light' | 'dark' | null) =>
  invoke<import('@/lib/themes/types').ThemeColors>('generate_random_theme', {
    scheme: scheme ?? null,
  })

export const buildIcsCalendarNative = (events: Array<{
  summary: string
  date: string
  description?: string
  uid?: string
}>, calendarName?: string) =>
  invoke<string>('build_ics_calendar', {
    events,
    calendarName: calendarName ?? null,
  })

export type FuzzyRankItem = {
  id: string
  primary: string
  secondary?: string
}

export type FuzzyRankHit = {
  id: string
  score: number
}

export const fuzzyRankStringsNative = (
  items: FuzzyRankItem[],
  query: string,
  limit?: number | null,
) =>
  invoke<FuzzyRankHit[]>('fuzzy_rank_strings', {
    items,
    query,
    limit: limit ?? null,
  })

/** Prefer `@/lib/math` — thin re-exports of scribe-math Tauri commands. */
export {
  compileMathExpressionNative,
  evaluateMathExpressionNative,
} from '@/lib/math/ipc'
export type { MathEvaluation, NativeMathEvaluation } from '@/lib/math/types'

export type FlashcardNativeInput = {
  kind?: string | null
  question: string
  answer: string
  front?: string | null
}

export const flashcardsToAnkiTsvNative = (cards: FlashcardNativeInput[]) =>
  invoke<string>('flashcards_to_anki_tsv', { cards })

export const flashcardsToMarkdownNative = (
  cards: FlashcardNativeInput[],
  title?: string | null,
) => invoke<string>('flashcards_to_markdown', { cards, title: title ?? null })

export const buildRevisionCompareOptionsNative = (
  revisions: Array<{
    id: string
    title: string
    createdAt: number
    label?: string | null
  }>,
  currentUpdatedAt: number,
  currentLabel?: string | null,
) =>
  invoke<
    Array<{
      id: string
      label: string
      createdAt: number
      isCurrent?: boolean
    }>
  >('build_revision_compare_options_ui', {
    revisions,
    currentUpdatedAt,
    currentLabel: currentLabel ?? null,
  })

export const normalizeComparePairNative = (
  versionAId: string,
  versionBId: string,
  revisions: Array<{
    id: string
    title: string
    createdAt: number
    label?: string | null
  }>,
  currentUpdatedAt: number,
) =>
  invoke<[string, string]>('normalize_compare_pair_ui', {
    versionAId,
    versionBId,
    revisions,
    currentUpdatedAt,
  })

export const generateLoremIpsumNative = (args: {
  unit: 'paragraphs' | 'sentences' | 'words'
  count: number
  startWithLorem?: boolean | null
}) =>
  invoke<string>('generate_lorem_ipsum_ui', {
    unit: args.unit,
    count: args.count,
    startWithLorem: args.startWithLorem ?? null,
  })

export const normalizeVideoSrcNative = (src: string) =>
  invoke<string>('normalize_video_src_ui', { src })

/** Local large-video library (Rust store + optional Python ASR). */
export type VideoImportMode = 'copy' | 'reference'

export type LibraryVideoStatus =
  | 'ready'
  | 'probing'
  | 'thumbPending'
  | 'transcribing'
  | 'transcriptReady'
  | 'failed'

export type LibraryVideo = {
  id: string
  title: string
  importMode: VideoImportMode
  sourcePath: string
  relPath?: string | null
  sizeBytes: number
  contentHash?: string | null
  durationSecs?: number | null
  width?: number | null
  height?: number | null
  codec?: string | null
  thumbRelPath?: string | null
  transcriptRelPath?: string | null
  transcriptDocumentId?: string | null
  status: LibraryVideoStatus
  error?: string | null
  documentId?: string | null
  createdAt: number
  updatedAt: number
}

export type ImportLocalVideoResult = {
  video: LibraryVideo
  large: boolean
}

export type ProbeVideoResult = {
  durationSecs?: number | null
  width?: number | null
  height?: number | null
  codec?: string | null
  available: boolean
}

export type TranscriptSegment = {
  start: number
  end: number
  text: string
}

export type TranscribeVideoResult = {
  videoId: string
  text: string
  segments: TranscriptSegment[]
  model: string
  language?: string | null
  transcriptRelPath?: string | null
  transcriptDocumentId?: string | null
}

/** Native file picker; grants PathAccessGate. Returns absolute path or null if cancelled. */
export const pickLocalVideoNative = () =>
  invoke<string | null>('pick_local_video')

export const importLocalVideoNative = (input: {
  sourcePath: string
  title?: string | null
  importMode?: VideoImportMode | null
  documentId?: string | null
}) =>
  invoke<ImportLocalVideoResult>('import_local_video', {
    request: {
      sourcePath: input.sourcePath,
      title: input.title ?? null,
      importMode: input.importMode ?? null,
      documentId: input.documentId ?? null,
    },
  })

export const listLibraryVideosNative = () =>
  invoke<LibraryVideo[]>('list_library_videos_cmd')

export const getLibraryVideoNative = (id: string) =>
  invoke<LibraryVideo | null>('get_library_video_cmd', { id })

export const probeLibraryVideoNative = (id: string) =>
  invoke<ProbeVideoResult>('probe_library_video', { id })

export const transcribeLibraryVideoNative = (input: {
  videoId: string
  model?: string | null
  language?: string | null
  createDocument?: boolean | null
}) =>
  invoke<TranscribeVideoResult>('transcribe_library_video', {
    request: {
      videoId: input.videoId,
      model: input.model ?? null,
      language: input.language ?? null,
      createDocument: input.createDocument ?? null,
    },
  })

export const libraryVideoPlaybackPathNative = (id: string) =>
  invoke<string>('library_video_playback_path', { id })

export const promoteMarkdownSpecialBlocksNative = (doc: unknown) =>
  invoke<unknown>('promote_markdown_special_blocks_ui', { doc })

export const filterDiffLinesNative = (
  lines: Array<{ type: string; text: string }>,
  changesOnly: boolean,
  contextLines?: number | null,
) =>
  invoke<Array<{ type: string; text: string }>>('filter_diff_lines_ui', {
    lines,
    changesOnly,
    contextLines: contextLines ?? null,
  })

export const filterSideBySideNative = (
  rows: import('@/lib/revisions/diff-text').SideBySideRow[],
  changesOnly: boolean,
  contextLines?: number | null,
) =>
  invoke<import('@/lib/revisions/diff-text').SideBySideRow[]>('filter_side_by_side_ui', {
    rows,
    changesOnly,
    contextLines: contextLines ?? null,
  })

export const renderTiptapHtml = (
  contentJson: string,
  title: string,
  includeTitleHeading = true,
) =>
  invoke<string>('render_tiptap_html', {
    contentJson,
    title,
    includeTitleHeading,
  })

export const buildDocumentAskQuestionsNative = (
  analysis: unknown | null,
  tasks: Array<{ text: string; checked: boolean }>,
  options: { title?: string | null; slovak?: boolean },
) =>
  invoke<string[]>('build_document_ask_questions_ui', {
    analysis,
    tasks,
    options: {
      title: options.title ?? null,
      slovak: Boolean(options.slovak),
    },
  })

export const buildDocumentAskActionsNative = (
  analysis: unknown | null,
  tasks: Array<{ text: string; checked: boolean }>,
) => invoke<string[]>('build_document_ask_actions_ui', { analysis, tasks })

export const buildDocumentContentCssNative = (
  typography?: {
    fontFamily?: string | null
    fontSize?: number | null
    lineHeight?: number | null
  } | null,
) => invoke<string>('build_document_content_css_ui', { typography: typography ?? null })

export const buildWatermarkCssNative = (opacity: number, angle: number) =>
  invoke<string>('build_watermark_css_ui', { opacity, angle })

export const documentTiptapCssNative = () => invoke<string>('document_tiptap_css_ui')

export const documentHighlightCssNative = () => invoke<string>('document_highlight_css_ui')

export const pdfCaptureCssNative = () => invoke<string>('pdf_capture_css_ui')

export type UiSurfaceId = 'whats-new' | 'welcome' | 'privacy' | 'about' | 'docs'

export type UiSurfaceRequest = {
  surface: UiSurfaceId
  locale?: string
  strings?: Record<string, string>
  version?: string
  shortVersion?: string
  highlights?: string[]
  highlightCopy?: Record<string, [string, string]>
  recent?: Array<{ id: string; title: string; updatedLabel?: string }>
  privacyArticles?: Array<{ id: string; title: string; paragraphs: string[] }>
  docsTopics?: Array<{
    id: string
    title: string
    summary: string
    paragraphs?: string[]
    points?: string[]
  }>
  docsGroups?: Array<[string, string[]]>
}

export const renderUiSurfaceHtml = (request: UiSurfaceRequest) =>
  invoke<string>('render_ui_surface_html', { request })

export const openUiSurface = (request: UiSurfaceRequest) =>
  invoke<void>('open_ui_surface', { input: { request } })

export const closeUiSurface = () => invoke<void>('close_ui_surface')
