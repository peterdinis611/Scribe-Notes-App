import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { useTranslation } from 'react-i18next'
import {
  Columns2,
  CalendarDays,
  ClipboardList,
  Compass,
  Copy,
  FileDown,
  FileImage,
  FileText,
  Focus,
  BookOpen,
  Bot,
  FolderInput,
  FolderOpen,
  FolderPlus,
  GitBranch,
  HardDrive,
  Heading,
  Languages,
  Layers,
  LayoutTemplate,
  Link2,
  Map as MapIcon,
  MessageSquare,
  Moon,
  Plus,
  Search,
  Settings2,
  Shield,
  Share2,
  Shuffle,
  Smartphone,
  Sparkles,
  StickyNote,
  Pin,
  Puzzle,
  Replace,
  RotateCcw,
  Tag,
  Trash2,
  LayoutGrid,
  Move,
  Mic,
  Paintbrush,
  PanelTop,
  ClipboardPaste,
  Globe,
  FolderSync,
  Database,
  Highlighter,
  BookmarkPlus,
  Type,
} from 'lucide-react'
import {
  getPluginsGeneration,
  listPluginCommands,
  subscribePlugins,
} from '@/lib/plugins'
import { openQuickNote } from '@/lib/quick-note'
import { openNewCanvasNote } from '@/lib/canvas/create-canvas'
import { openNewPaintSketch } from '@/lib/editor/create-paint-sketch'
import { openClipboardCaptureNote } from '@/lib/capture/clipboard-note'
import { copyClipBookmarklet } from '@/lib/capture/clip-bookmarklet'
import { publishLocalWikiSite } from '@/lib/export/publish-wiki'
import { exportMarkdownVault, importMarkdownVault } from '@/lib/export/md-vault'
import { exportWikiPack } from '@/lib/export/wiki-pack'
import { addAliasTag } from '@/lib/library/wiki-aliases'
import { promptInput } from '@/lib/input-dialog'
import { Position, moveAppWindow } from '@/lib/window-position'
import { isTauriRuntime } from '@/lib/tauri'
import {
  createDailyBriefingDocument,
  createWeeklyDigestDocument,
  formatWeekKey,
  openEveningNote,
  openMorningNote,
  openThisWeekNote,
  openTodayNote,
  openTomorrowNote,
  openYesterdayNote,
} from '@/lib/journal-notes'
import { getDisplayKeysForShortcut } from '@/lib/shortcuts'
import { useLocaleOptions } from '@/components/LocaleSelect'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import {
  createNamedRevision,
  findDocumentsByTitle,
  getDocument,
  listCommentThreads,
  listLinkGraph,
  moveDocumentToFolder,
  searchDocuments,
  setDocumentPinned,
  setDocumentTags,
  type TitleMatch,
} from '@/lib/db/api'
import { expandSearchQuery } from '@/lib/ai'
import { nlpSearch, nlpStatus, type NlpStatus } from '@/lib/db/nlp-api'
import { describeNlpSearchFailure } from '@/lib/nlp/errors'
import { isHybridSearchScope } from '@/lib/nlp/hybrid-search'
import { toast } from '@/lib/toast'
import type { SearchHit } from '@/lib/db/api'
import { promptAndCreateFolder } from '@/lib/library/create-folder'
import { collectHeadingOutline, focusOutlineItem } from '@/lib/editor/document-outline'
import { focusComment } from '@/lib/editor/comments'
import { collectHeadingsFromJson } from '@/lib/search/palette-headings'
import { fuzzyFilter } from '@/lib/search/fuzzy'
import { editorRefs } from '@/store/editorRefs'
import { getCachedParsedContent, peekCachedDocument } from '@/lib/cache/document-cache'
import { prefetchDocument } from '@/lib/cache/prefetch-document'
import { isCanvasContent } from '@/lib/canvas/types'
import { prependDocumentSummary } from '@/lib/db/library-sync'
import { duplicateAndOpenDocument } from '@/lib/duplicate-and-open-document'
import { trashDocumentWithUndo } from '@/lib/trash-document'
import { ROUTES } from '@/lib/routes'
import { useDebouncer } from '@/lib/pacer'
import { cn } from '@/lib/utils'
import { sanitizeSnippet } from '@/lib/search-snippet'
import { citationSearchQuery } from '@/lib/editor/citation-jump'
import { cycleThemeId } from '@/lib/themes/apply'
import { generateRandomTheme } from '@/lib/themes/generate-random-theme'
import { useOpenDemoGuide } from '@/hooks/useOpenDemoGuide'
import { useAppDispatch, useAppSelector } from '@/store/hooks'
import {
  setActiveDocument,
  setActiveDocumentId,
  setActiveTagFilter,
  setBacklinksPanelOpen,
  setClipboardHistoryPanelOpen,
  setCommentsPanelOpen,
  setDocumentOutlineOpen,
  openAgentPanel,
  setInsightsPanelOpen,
  requestInsightsAskFocus,
  setLibraryFindReplaceOpen,
  setPendingEditorSearch,
  setRevisionHistoryOpen,
  setSecondaryDocumentId,
  setShareDialogOpen,
  setSidebarOpen,
  setTrashOpen,
  setLibraryView,
  setStatsPanelOpen,
  toggleFocusMode,
  toggleReadingMode,
  updateDocuments,
} from '@/store/documentsSlice'
import {
  setCommandPaletteOpen,
  setMoveDocumentPickerOpen,
  updateExpandedFolderIds,
} from '@/store/foldersSlice'
import { setTemplatePickerOpen, setThemeSettings, setLocale } from '@/store/settingsSlice'
import {
  createCustomThemeSelection,
  createThemeSelection,
} from '@/store/settings-helpers'
import { setSaveCustomTemplateDialog } from '@/store/templatesSlice'
import { setCompileDialogOpen, setSyncConflictsOpen } from '@/store/uiSlice'

type SearchScope = 'all' | 'titles' | 'headings' | 'tags' | 'content' | 'wiki' | 'comments' | 'semantic'

type PaletteItem =
  | { type: 'action'; id: string; label: string; hint?: string; icon: React.ReactNode; run: () => void }
  | {
      type: 'document'
      id: string
      label: string
      snippetHtml?: string
      icon: React.ReactNode
      run: () => void
    }
  | {
      type: 'heading'
      id: string
      label: string
      hint?: string
      icon: React.ReactNode
      run: () => void
    }
  | {
      type: 'tag'
      id: string
      label: string
      hint?: string
      icon: React.ReactNode
      run: () => void
    }

const SEARCH_SCOPES: SearchScope[] = ['all', 'titles', 'headings', 'tags', 'content', 'semantic', 'wiki', 'comments']

export function CommandPalette() {
  const open = useAppSelector((state) => state.folders.commandPaletteOpen)
  const { t } = useTranslation()
  const [query, setQuery] = useState('')
  const [hits, setHits] = useState<SearchHit[]>([])
  const [titleMatches, setTitleMatches] = useState<TitleMatch[]>([])
  const [semanticHits, setSemanticHits] = useState<SearchHit[]>([])
  const [nlpEnabled, setNlpEnabled] = useState(false)
  const [nlpStatusState, setNlpStatusState] = useState<NlpStatus | null>(null)
  const [semanticError, setSemanticError] = useState<string | null>(null)
  const [selected, setSelected] = useState(0)
  const [searchScope, setSearchScope] = useState<SearchScope>('all')
  const [folderOnly, setFolderOnly] = useState(false)
  const [linkedTargetIds, setLinkedTargetIds] = useState<Set<string>>(new Set())
  const [commentHits, setCommentHits] = useState<
    Array<{ id: string; body: string; quote: string; documentId: string; documentTitle: string }>
  >([])
  const inputRef = useRef<HTMLInputElement>(null)
  const navigate = useNavigate()
  const dispatch = useAppDispatch()
  const activeDocumentId = useAppSelector((state) => state.documents.activeDocumentId)
  const activeDocumentRecord = useAppSelector((state) => state.documents.activeDocument)
  const documents = useAppSelector((state) => state.documents.documents)
  const recentDocumentIds = useAppSelector((state) => state.documents.recentDocumentIds)
  const recentlyClosedIds = useAppSelector((state) => state.documents.recentlyClosedIds)
  const secondaryDocumentId = useAppSelector((state) => state.documents.secondaryDocumentId)
  const openDocumentIds = useAppSelector((state) => state.documents.openDocumentIds)
  const folders = useAppSelector((state) => state.folders.folders)
  const themeSettings = useAppSelector((state) => state.settings.themeSettings)
  const storageModeEnabled = useAppSelector((state) => state.settings.storageModeEnabled)
  const focusMode = useAppSelector((state) => state.documents.focusMode)
  const readingMode = useAppSelector((state) => state.documents.readingMode)
  const clipboardHistoryOpen = useAppSelector((state) => state.documents.clipboardHistoryPanelOpen)
  const backlinksPanelOpen = useAppSelector((state) => state.documents.backlinksPanelOpen)
  const shortcutOverrides = useAppSelector((state) => state.settings.shortcutOverrides)
  const locale = useAppSelector((state) => state.settings.locale)
  const localeOptions = useLocaleOptions()
  const openDemoGuide = useOpenDemoGuide()
  const [pluginsGeneration, setPluginsGeneration] = useState(() => getPluginsGeneration())

  useEffect(() => subscribePlugins(() => setPluginsGeneration(getPluginsGeneration())), [])

  const activeDocument = useMemo(
    () => documents.find((doc) => doc.id === activeDocumentId) ?? null,
    [activeDocumentId, documents],
  )

  const journalArgs = useMemo(
    () => ({
      documents,
      folders,
      dispatch,
      navigate,
      t: (key: string, options?: Record<string, unknown>) => t(key, options),
    }),
    [dispatch, documents, folders, navigate, t],
  )

  useEffect(() => {
    if (!open) return
    let cancelled = false
    void listLinkGraph()
      .then((graph) => {
        if (cancelled) return
        const ids = new Set<string>()
        for (const edge of graph.edges) ids.add(edge.targetId)
        setLinkedTargetIds(ids)
      })
      .catch(() => {
        if (!cancelled) setLinkedTargetIds(new Set())
      })
    return () => {
      cancelled = true
    }
  }, [open, documents.length])

  const pluginActions: PaletteItem[] = useMemo(() => {
    void pluginsGeneration
    return listPluginCommands().map((command) => ({
      type: 'action' as const,
      id: command.commandId,
      label: command.title,
      hint: command.hint,
      icon: <Puzzle className="h-4 w-4" />,
      run: () => {
        void Promise.resolve(command.run()).catch((error) =>
          toast.error(t('settings.plugins.toggleError'), String(error)),
        )
      },
    }))
  }, [pluginsGeneration, t])

  const actions: PaletteItem[] = useMemo(
    () => [
      {
        type: 'action',
        id: 'new',
        label: t('commandPalette.newDocument'),
        hint: getDisplayKeysForShortcut('newDocument', shortcutOverrides).join(''),
        icon: <Plus className="h-4 w-4" />,
        run: () => dispatch(setTemplatePickerOpen(true)),
      },
      {
        type: 'action',
        id: 'quick-note',
        label: t('commandPalette.quickNote'),
        hint: getDisplayKeysForShortcut('quickNote', shortcutOverrides).join(''),
        icon: <StickyNote className="h-4 w-4" />,
        run: () => {
          void openQuickNote(documents, dispatch, navigate, (key) => t(key))
        },
      },
      {
        type: 'action',
        id: 'new-canvas',
        label: t('commandPalette.newCanvas'),
        icon: <LayoutGrid className="h-4 w-4" />,
        run: () => {
          void openNewCanvasNote(dispatch, navigate, (key) => t(key)).catch((error) =>
            toast.error(t('toasts.documentCreateError'), String(error)),
          )
        },
      },
      {
        type: 'action',
        id: 'new-paint-sketch',
        label: t('commandPalette.newPaintSketch'),
        icon: <Paintbrush className="h-4 w-4" />,
        run: () => {
          void openNewPaintSketch(dispatch, navigate, (key) => t(key)).catch((error) =>
            toast.error(t('toasts.documentCreateError'), String(error)),
          )
        },
      },
      {
        type: 'action',
        id: 'capture-clipboard',
        label: t('commandPalette.captureClipboard'),
        icon: <ClipboardPaste className="h-4 w-4" />,
        run: () => {
          void openClipboardCaptureNote(dispatch, navigate, (key) => t(key)).catch((error) =>
            toast.error(t('capture.clipboardError'), String(error)),
          )
        },
      },
      {
        type: 'action',
        id: 'open-database',
        label: t('commandPalette.openDatabase'),
        icon: <Database className="h-4 w-4" />,
        run: () => dispatch(setLibraryView('database')),
      },
      {
        type: 'action',
        id: 'publish-wiki',
        label: t('commandPalette.publishWiki'),
        icon: <Globe className="h-4 w-4" />,
        run: () => {
          void publishLocalWikiSite({
            documents,
            siteTitle: 'Scribe',
            dialogTitle: t('commandPalette.publishWiki'),
          })
            .then((folder) => {
              if (folder) toast.success(t('toasts.exportDone'), folder)
            })
            .catch((error) => toast.error(t('toasts.exportError'), String(error)))
        },
      },
      ...(activeDocument
        ? [
            {
              type: 'action' as const,
              id: 'export-wiki-pack',
              label: t('commandPalette.exportWikiPack'),
              icon: <Share2 className="h-4 w-4" />,
              run: () => {
                void exportWikiPack({
                  rootId: activeDocument.id,
                  rootTitle: activeDocument.title,
                  hops: 2,
                  dialogTitle: t('commandPalette.exportWikiPack'),
                })
                  .then((folder) => {
                    if (folder) toast.success(t('toasts.exportDone'), folder)
                  })
                  .catch((error) => toast.error(t('toasts.exportError'), String(error)))
              },
            },
            {
              type: 'action' as const,
              id: 'add-wiki-alias',
              label: t('commandPalette.addWikiAlias'),
              icon: <Tag className="h-4 w-4" />,
              run: () => {
                void (async () => {
                  const alias = await promptInput({
                    title: t('commandPalette.addWikiAlias'),
                    description: t('commandPalette.addWikiAliasHint'),
                    placeholder: 'skratka',
                    confirmLabel: t('common.confirm'),
                  })
                  if (!alias?.trim()) return
                  try {
                    const doc = await getDocument(activeDocument.id)
                    const next = addAliasTag(doc.tags ?? [], alias.trim())
                    await setDocumentTags(activeDocument.id, next)
                    dispatch(
                      updateDocuments((prev) =>
                        prev.map((item) =>
                          item.id === activeDocument.id ? { ...item, tags: next } : item,
                        ),
                      ),
                    )
                    toast.success(t('commandPalette.wikiAliasAdded', { alias: alias.trim() }))
                  } catch (error) {
                    toast.error(t('commandPalette.wikiAliasError'), String(error))
                  }
                })()
              },
            },
            {
              type: 'action' as const,
              id: 'create-named-revision',
              label: t('commandPalette.createNamedRevision'),
              icon: <GitBranch className="h-4 w-4" />,
              run: () => {
                void (async () => {
                  const label = await promptInput({
                    title: t('commandPalette.createNamedRevision'),
                    description: t('commandPalette.createNamedRevisionHint'),
                    placeholder: t('commandPalette.createNamedRevisionPlaceholder'),
                    confirmLabel: t('common.confirm'),
                  })
                  if (!label?.trim()) return
                  try {
                    await createNamedRevision(activeDocument.id, label.trim(), true)
                    dispatch(setRevisionHistoryOpen(true))
                    toast.success(t('commandPalette.namedRevisionCreated'))
                  } catch (error) {
                    toast.error(t('panels.revisions.saveError', { defaultValue: 'Could not save revision' }), String(error))
                  }
                })()
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'export-md-vault',
        label: t('commandPalette.exportMdVault'),
        icon: <FolderSync className="h-4 w-4" />,
        run: () => {
          void exportMarkdownVault({
            documents,
            dialogTitle: t('commandPalette.exportMdVault'),
          })
            .then((folder) => {
              if (folder) toast.success(t('toasts.exportDone'), folder)
            })
            .catch((error) => toast.error(t('toasts.exportError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'import-md-vault',
        label: t('commandPalette.importMdVault'),
        icon: <FolderInput className="h-4 w-4" />,
        run: () => {
          void importMarkdownVault({ dialogTitle: t('commandPalette.importMdVault') })
            .then((result) => {
              if (!result) return
              for (const doc of result.documents) {
                dispatch(updateDocuments((prev) => prependDocumentSummary(prev, doc)))
              }
              toast.success(
                t('commandPalette.importMdVaultDone', { count: result.documents.length }),
                result.folder,
              )
            })
            .catch((error) => toast.error(t('toasts.importError', { defaultValue: 'Import failed' }), String(error)))
        },
      },
      {
        type: 'action',
        id: 'copy-clip-bookmarklet',
        label: t('commandPalette.copyClipBookmarklet'),
        icon: <BookmarkPlus className="h-4 w-4" />,
        run: () => {
          void copyClipBookmarklet()
            .then(() => toast.success(t('commandPalette.clipBookmarkletCopied')))
            .catch((error) => toast.error(t('capture.clipboardError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'import-pdf-highlights',
        label: t('commandPalette.importPdfHighlights'),
        icon: <Highlighter className="h-4 w-4" />,
        run: () => {
          void (async () => {
            try {
              const { pickAndImportPdfHighlights } = await import('@/lib/import/pdf-highlights-pick')
              const result = await pickAndImportPdfHighlights()
              if (!result) return
              const { document: doc, highlightCount } = result
              dispatch(updateDocuments((prev) => prependDocumentSummary(prev, doc)))
              dispatch(setActiveDocumentId(doc.id))
              dispatch(setActiveDocument(doc))
              toast.success(
                t('toasts.pdfHighlightsImported'),
                t('toasts.pdfHighlightsCount', { count: highlightCount }),
              )
              void navigate(ROUTES.document(doc.id))
            } catch (error) {
              toast.error(t('toasts.pdfHighlightsError'), String(error))
            }
          })()
        },
      },
      {
        type: 'action',
        id: 'voice-note',
        label: t('commandPalette.voiceNote'),
        icon: <Mic className="h-4 w-4" />,
        run: () => {
          window.dispatchEvent(new CustomEvent('scribe:open-voice-note'))
        },
      },
      ...(activeDocument
        ? [
            {
              type: 'action' as const,
              id: 'save-as-template',
              label: t('fileMenu.saveAsTemplate'),
              icon: <LayoutTemplate className="h-4 w-4" />,
              run: () => {
                const doc =
                  activeDocumentRecord ??
                  (activeDocument ? peekCachedDocument(activeDocument.id) : null)
                if (!doc) return
                const parsed = getCachedParsedContent(doc)
                if (isCanvasContent(parsed)) {
                  toast.info(t('canvas.saveAsTemplateUnavailable'))
                  return
                }
                dispatch(
                  setSaveCustomTemplateDialog({
                    open: true,
                    content: parsed,
                    suggestedName: activeDocument.title,
                    suggestedTitle: activeDocument.title,
                  }),
                )
              },
            },
          ]
        : []),
      ...(recentlyClosedIds[0]
        ? [
            {
              type: 'action' as const,
              id: 'reopen-closed',
              label: t('commandPalette.reopenClosed'),
              hint:
                documents.find((doc) => doc.id === recentlyClosedIds[0])?.title ??
                t('commandPalette.reopenClosedHint'),
              icon: <RotateCcw className="h-4 w-4" />,
              run: () => {
                const id = recentlyClosedIds[0]
                if (!id) return
                dispatch(setActiveDocumentId(id))
                const cached = peekCachedDocument(id)
                if (cached) dispatch(setActiveDocument(cached))
                else prefetchDocument(id)
                navigate(ROUTES.document(id))
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'today-note',
        label: t('commandPalette.todayNote'),
        hint: getDisplayKeysForShortcut('todayNote', shortcutOverrides).join(''),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openTodayNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'yesterday-note',
        label: t('commandPalette.yesterdayNote'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openYesterdayNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'tomorrow-note',
        label: t('commandPalette.tomorrowNote'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openTomorrowNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'morning-note',
        label: t('commandPalette.morningNote'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openMorningNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'evening-note',
        label: t('commandPalette.eveningNote'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openEveningNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'week-note',
        label: t('commandPalette.weekNote'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void openThisWeekNote(journalArgs).catch((error) => toast.error(t('journal.openError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'weekly-digest',
        label: t('commandPalette.weeklyDigest'),
        icon: <Sparkles className="h-4 w-4" />,
        run: () => {
          void createWeeklyDigestDocument(journalArgs).catch((error) =>
            toast.error(t('journal.digestError'), String(error)),
          )
        },
      },
      {
        type: 'action',
        id: 'export-digest-pdf',
        label: t('commandPalette.exportDigestPdf'),
        icon: <FileDown className="h-4 w-4" />,
        run: () => {
          void import('@/lib/export/structured-pdf')
            .then(async ({ exportJournalDigestPdf, exportStructuredPdfAndReveal }) => {
              const result = await exportJournalDigestPdf({
                documents,
                folders,
                journalFolderName: t('journal.folderName'),
                title: t('journal.digestTitle', { week: formatWeekKey(new Date()) }),
                weekLabel: t('journal.weeklySummaryTitle'),
                summaryPlaceholder: t('journal.digestSummaryPlaceholder'),
                footerNote: t('structuredPdf.digestFooter'),
              })
              const path = await exportStructuredPdfAndReveal(result)
              if (path) toast.success(t('toasts.exportDone'), path.split('/').pop() ?? path)
              else toast.info(t('structuredPdf.exportCancelled'))
            })
            .catch((error) => toast.error(t('structuredPdf.exportError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'export-library-report-pdf',
        label: t('commandPalette.exportLibraryReportPdf'),
        icon: <FileDown className="h-4 w-4" />,
        run: () => {
          void import('@/lib/export/structured-pdf')
            .then(async ({ exportLibraryReportPdf, exportStructuredPdfAndReveal }) => {
              const result = await exportLibraryReportPdf({
                title: t('structuredPdf.libraryReportTitle'),
                footerNote: t('structuredPdf.libraryReportFooter'),
              })
              const path = await exportStructuredPdfAndReveal(result)
              if (path) toast.success(t('toasts.exportDone'), path.split('/').pop() ?? path)
              else toast.info(t('structuredPdf.exportCancelled'))
            })
            .catch((error) => toast.error(t('structuredPdf.exportError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'export-invoice-pdf',
        label: t('commandPalette.exportInvoicePdf'),
        icon: <FileDown className="h-4 w-4" />,
        run: () => {
          void import('@/lib/invoice-dialog')
            .then(async ({ promptInvoiceOptions }) => {
              const input = await promptInvoiceOptions({
                items: [
                  {
                    description:
                      activeDocument?.title?.trim() ||
                      t('structuredPdf.invoiceDefaultDescription'),
                    quantity: 1,
                    unitPrice: 0,
                  },
                ],
                notes: t('structuredPdf.invoiceNotes'),
              })
              if (!input) return
              const { exportInvoicePdf, exportStructuredPdfAndReveal } = await import(
                '@/lib/export/structured-pdf'
              )
              const result = await exportInvoicePdf(input)
              const path = await exportStructuredPdfAndReveal(result)
              if (path) toast.success(t('toasts.exportDone'), path.split('/').pop() ?? path)
              else toast.info(t('structuredPdf.exportCancelled'))
            })
            .catch((error) => toast.error(t('structuredPdf.exportError'), String(error)))
        },
      },
      {
        type: 'action',
        id: 'convert-images',
        label: t('commandPalette.convertImages'),
        hint: t('commandPalette.convertImagesHint'),
        icon: <FileImage className="h-4 w-4" />,
        run: () => {
          void import('@/lib/image-convert-dialog').then(({ openImageConvertDialog }) =>
            openImageConvertDialog(),
          )
        },
      },
      {
        type: 'action',
        id: 'daily-briefing',
        label: t('commandPalette.dailyBriefing'),
        icon: <CalendarDays className="h-4 w-4" />,
        run: () => {
          void createDailyBriefingDocument(journalArgs).catch((error) =>
            toast.error(t('journal.dailyBriefingError'), String(error)),
          )
        },
      },
      {
        type: 'action',
        id: 'demo-guide',
        label: t('commandPalette.demoDocument'),
        hint: t('commandPalette.demoHint'),
        icon: <Sparkles className="h-4 w-4" />,
        run: () => void openDemoGuide(),
      },
      ...(activeDocument
        ? [
            {
              type: 'action' as const,
              id: 'share-document',
              label: t('commandPalette.shareDocument'),
              hint: t('commandPalette.shareDocumentHint'),
              icon: <Share2 className="h-4 w-4" />,
              run: () => dispatch(setShareDialogOpen(true)),
            },
            {
              type: 'action' as const,
              id: 'insert-lorem',
              label: t('commandPalette.insertLorem'),
              hint: t('commandPalette.insertLoremHint'),
              icon: <Type className="h-4 w-4" />,
              run: () => {
                const editor = editorRefs.editor
                if (!editor || editor.isDestroyed) {
                  toast.info(t('lorem.noEditor'))
                  return
                }
                void import('@/lib/editor/insert-helpers').then(({ insertLoremIpsum }) =>
                  insertLoremIpsum(editor),
                )
              },
            },
            {
              type: 'action' as const,
              id: 'apply-ai-tags',
              label: t('commandPalette.applySuggestedTags'),
              icon: <Tag className="h-4 w-4" />,
              run: () => {
                const summary = documents.find((doc) => doc.id === activeDocument.id)
                if (!summary) return
                void import('@/lib/library/auto-organize')
                  .then(({ applySuggestedTagsAndFolderHint }) =>
                    applySuggestedTagsAndFolderHint(summary, folders, dispatch),
                  )
                  .then((result) => {
                    if (result.added.length > 0) {
                      toast.success(
                        t('library.nlpTagsApplied'),
                        t('library.nlpTagsAppliedDetail', { tags: result.added.join(', ') }),
                      )
                    } else {
                      toast.info(t('library.nlpTagsNone'))
                    }
                    if (result.folderSuggestion && result.folderSuggestionId) {
                      const folderId = result.folderSuggestionId
                      const folderName = result.folderSuggestion
                      toast.info(
                        t('library.nlpFolderSuggestion'),
                        t('library.nlpFolderSuggestionDetail', { folder: folderName }),
                        {
                          action: {
                            label: t('library.nlpFolderMove'),
                            onClick: () => {
                              dispatch(
                                updateDocuments((prev) =>
                                  prev.map((doc) =>
                                    doc.id === summary.id ? { ...doc, folderId } : doc,
                                  ),
                                ),
                              )
                              dispatch(
                                updateExpandedFolderIds((prev) =>
                                  prev.includes(folderId) ? prev : [...prev, folderId],
                                ),
                              )
                              void moveDocumentToFolder(summary.id, folderId)
                                .then(() => {
                                  toast.success(t('toasts.documentMoved'), folderName)
                                })
                                .catch((error) => {
                                  toast.error(t('toasts.moveError'), String(error))
                                })
                            },
                          },
                        },
                      )
                    }
                  })
                  .catch((error) => {
                    const message = String(error?.message ?? error)
                    toast.error(
                      t('library.nlpTagSuggestionsError'),
                      message.startsWith('nlp.') ? t(message) : message,
                    )
                  })
              },
            },
            {
              type: 'action' as const,
              id: 'clipboard-history',
              label: clipboardHistoryOpen
                ? t('commandPalette.clipboardHistoryOff')
                : t('commandPalette.clipboardHistory'),
              hint: getDisplayKeysForShortcut('clipboardHistory', shortcutOverrides).join(''),
              icon: <ClipboardList className="h-4 w-4" />,
              run: () => {
                if (clipboardHistoryOpen) {
                  dispatch(setClipboardHistoryPanelOpen(false))
                  return
                }
                dispatch(setDocumentOutlineOpen(false))
                dispatch(setRevisionHistoryOpen(false))
                dispatch(setCommentsPanelOpen(false))
                dispatch(setStatsPanelOpen(false))
                dispatch(setBacklinksPanelOpen(false))
                dispatch(setInsightsPanelOpen(false))
                dispatch(setClipboardHistoryPanelOpen(true))
              },
            },
            {
              type: 'action' as const,
              id: 'connections',
              label: backlinksPanelOpen
                ? t('commandPalette.connectionsOff')
                : t('commandPalette.connections'),
              hint: getDisplayKeysForShortcut('connections', shortcutOverrides).join(''),
              icon: <GitBranch className="h-4 w-4" />,
              run: () => {
                if (backlinksPanelOpen) {
                  dispatch(setBacklinksPanelOpen(false))
                  return
                }
                dispatch(setDocumentOutlineOpen(false))
                dispatch(setRevisionHistoryOpen(false))
                dispatch(setCommentsPanelOpen(false))
                dispatch(setStatsPanelOpen(false))
                dispatch(setClipboardHistoryPanelOpen(false))
                dispatch(setInsightsPanelOpen(false))
                dispatch(setBacklinksPanelOpen(true))
              },
            },
            {
              type: 'action' as const,
              id: 'ask-this-note',
              label: t('commandPalette.askThisNote'),
              hint: getDisplayKeysForShortcut('askThisNote', shortcutOverrides).join(''),
              icon: <MessageSquare className="h-4 w-4" />,
              run: () => {
                if (!activeDocumentId) {
                  toast.info(t('libraryChat.noActiveDocument'))
                  return
                }
                if (!nlpEnabled) {
                  toast.info(t('libraryChat.nlpDisabled'))
                  navigate(ROUTES.settingsSection('nlp'))
                  return
                }
                dispatch(requestInsightsAskFocus())
              },
            },
            {
              type: 'action' as const,
              id: 'compile-manuscript',
              label: t('compile.action'),
              hint: t('compile.paletteHint'),
              icon: <Layers className="h-4 w-4" />,
              run: () => dispatch(setCompileDialogOpen(true)),
            },
            {
              type: 'action' as const,
              id: 'sync-conflicts',
              label: t('syncConflicts.title'),
              hint: t('syncConflicts.paletteHint'),
              icon: <Shuffle className="h-4 w-4" />,
              run: () => dispatch(setSyncConflictsOpen(true)),
            },
            {
              type: 'action' as const,
              id: 'focus-mode',
              label: focusMode ? t('commandPalette.focusOff') : t('commandPalette.focusOn'),
              hint: getDisplayKeysForShortcut('focusMode', shortcutOverrides).join(''),
              icon: <Focus className="h-4 w-4" />,
              run: () => dispatch(toggleFocusMode()),
            },
            {
              type: 'action' as const,
              id: 'reading-mode',
              label: readingMode ? t('commandPalette.readingOff') : t('commandPalette.readingOn'),
              hint: getDisplayKeysForShortcut('readingMode', shortcutOverrides).join(''),
              icon: <BookOpen className="h-4 w-4" />,
              run: () => dispatch(toggleReadingMode()),
            },
            ...(secondaryDocumentId
              ? [
                  {
                    type: 'action' as const,
                    id: 'close-split',
                    label: t('commandPalette.closeSplit'),
                    icon: <Columns2 className="h-4 w-4" />,
                    run: () => dispatch(setSecondaryDocumentId(null)),
                  },
                ]
              : (() => {
                  const candidateId =
                    openDocumentIds.find((id) => id !== activeDocument.id) ??
                    recentDocumentIds.find((id) => id !== activeDocument.id) ??
                    null
                  if (!candidateId) return []
                  return [
                    {
                      type: 'action' as const,
                      id: 'open-split',
                      label: t('commandPalette.openSplit'),
                      hint: documents.find((doc) => doc.id === candidateId)?.title,
                      icon: <Columns2 className="h-4 w-4" />,
                      run: () => dispatch(setSecondaryDocumentId(candidateId)),
                    },
                  ]
                })()),
            {
              type: 'action' as const,
              id: 'duplicate',
              label: t('commandPalette.duplicate'),
              hint: activeDocument.title,
              icon: <Copy className="h-4 w-4" />,
              run: () => {
                void (async () => {
                  try {
                    const copy = await duplicateAndOpenDocument({
                      sourceId: activeDocument.id,
                      title: `${activeDocument.title} ${t('common.copySuffix')}`,
                      dispatch,
                      navigate,
                    })
                    toast.success(t('toasts.documentDuplicated'), copy.title)
                  } catch (error) {
                    toast.error(
                      t('toasts.duplicateError'),
                      error instanceof Error ? error.message : undefined,
                    )
                  }
                })()
              },
            },
            {
              type: 'action' as const,
              id: 'clone-page',
              label: t('commandPalette.clonePage'),
              hint: activeDocument.title,
              icon: <Copy className="h-4 w-4" />,
              run: () => {
                void (async () => {
                  try {
                    const copy = await duplicateAndOpenDocument({
                      sourceId: activeDocument.id,
                      title: `${activeDocument.title} ${t('common.cloneSuffix')}`,
                      dispatch,
                      navigate,
                    })
                    toast.success(t('toasts.documentCloned'), copy.title)
                  } catch (error) {
                    toast.error(
                      t('toasts.cloneError'),
                      error instanceof Error ? error.message : undefined,
                    )
                  }
                })()
              },
            },
            {
              type: 'action' as const,
              id: 'move-folder',
              label: t('commandPalette.moveToFolder'),
              hint: activeDocument.title,
              icon: <FolderInput className="h-4 w-4" />,
              run: () => {
                dispatch(setCommandPaletteOpen(false))
                dispatch(setMoveDocumentPickerOpen(true))
              },
            },
            {
              type: 'action' as const,
              id: 'move-to-trash',
              label: t('commandPalette.moveToTrash'),
              hint: activeDocument.title,
              icon: <Trash2 className="h-4 w-4" />,
              run: () => {
                void trashDocumentWithUndo({
                  id: activeDocument.id,
                  documents,
                  activeId: activeDocumentId,
                  openDocumentIds,
                  secondaryDocumentId,
                  dispatch,
                  navigate,
                  t: (key, options) => t(key, options),
                })
              },
            },
            {
              type: 'action' as const,
              id: 'pin-document',
              label: activeDocument.isPinned
                ? t('commandPalette.unpinDocument')
                : t('commandPalette.pinDocument'),
              hint: activeDocument.title,
              icon: <Pin className="h-4 w-4" />,
              run: () => {
                const id = activeDocument.id
                const next = !activeDocument.isPinned
                dispatch(
                  updateDocuments((prev) =>
                    prev.map((doc) => (doc.id === id ? { ...doc, isPinned: next } : doc)),
                  ),
                )
                void setDocumentPinned(id, next).catch((error) => {
                  dispatch(
                    updateDocuments((prev) =>
                      prev.map((doc) => (doc.id === id ? { ...doc, isPinned: !next } : doc)),
                    ),
                  )
                  toast.error(t('toasts.pinError'), String(error))
                })
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'open-trash',
        label: t('commandPalette.openTrash'),
        icon: <Trash2 className="h-4 w-4" />,
        run: () => {
          dispatch(setCommandPaletteOpen(false))
          dispatch(setTrashOpen(true))
        },
      },
      {
        type: 'action',
        id: 'library-find-replace',
        label: t('commandPalette.libraryFindReplace'),
        hint: getDisplayKeysForShortcut('libraryFindReplace', shortcutOverrides).join(''),
        icon: <Replace className="h-4 w-4" />,
        run: () => {
          dispatch(setCommandPaletteOpen(false))
          dispatch(setLibraryFindReplaceOpen(true))
        },
      },
      {
        type: 'action',
        id: 'settings',
        label: t('commandPalette.settings'),
        hint: getDisplayKeysForShortcut('settings', shortcutOverrides).join(''),
        icon: <Settings2 className="h-4 w-4" />,
        run: () => navigate(ROUTES.settingsSection('appearance')),
      },
      {
        type: 'action',
        id: 'settings-interface',
        label: t('settings.interface.title'),
        hint: t('settings.sections.interface.description'),
        icon: <LayoutTemplate className="h-4 w-4" />,
        run: () => navigate(ROUTES.settingsSection('interface')),
      },
      {
        type: 'action',
        id: 'settings-nlp',
        label: t('settings.nlp.title'),
        hint: t('settings.sections.nlp.description'),
        icon: <Sparkles className="h-4 w-4" />,
        run: () => navigate(ROUTES.settingsSection('nlp')),
      },
      {
        type: 'action',
        id: 'mobile-capture',
        label: t('commandPalette.mobileCapture'),
        hint: t('commandPalette.mobileCaptureHint'),
        icon: <Smartphone className="h-4 w-4" />,
        run: () => navigate(ROUTES.settingsSection('capture')),
      },
      {
        type: 'action',
        id: 'privacy',
        label: t('commandPalette.privacy'),
        hint: t('commandPalette.privacyHint'),
        icon: <Shield className="h-4 w-4" />,
        run: () => navigate(ROUTES.settingsSection('privacy')),
      },
      {
        type: 'action',
        id: 'settings-plugins',
        label: t('settings.plugins.title'),
        hint: t('settings.sections.plugins.description'),
        icon: <Puzzle className="h-4 w-4" />,
        run: () => navigate(ROUTES.plugins()),
      },
      ...pluginActions,
      ...(isTauriRuntime()
        ? [
            {
              type: 'action' as const,
              id: 'window-center',
              label: t('commandPalette.windowCenter'),
              icon: <Move className="h-4 w-4" />,
              run: () => {
                void moveAppWindow(Position.Center).catch((error) =>
                  toast.error(t('toasts.windowMoveError'), String(error)),
                )
              },
            },
            {
              type: 'action' as const,
              id: 'window-top-right',
              label: t('commandPalette.windowTopRight'),
              icon: <PanelTop className="h-4 w-4" />,
              run: () => {
                void moveAppWindow(Position.TopRight).catch((error) =>
                  toast.error(t('toasts.windowMoveError'), String(error)),
                )
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'app-tour',
        label: t('commandPalette.appTour'),
        hint: t('commandPalette.appTourHint'),
        icon: <Compass className="h-4 w-4" />,
        run: () => {
          void import('@/lib/app-tour').then(({ requestAppTour }) => requestAppTour())
        },
      },
      {
        type: 'action',
        id: 'docs',
        label: t('commandPalette.docs'),
        icon: <BookOpen className="h-4 w-4" />,
        run: () => navigate(ROUTES.docs()),
      },
      {
        type: 'action',
        id: 'link-graph',
        label: t('commandPalette.linkGraph'),
        icon: <GitBranch className="h-4 w-4" />,
        run: () => navigate(ROUTES.graph()),
      },
      ...(storageModeEnabled
        ? [
            {
              type: 'action' as const,
              id: 'storage-mode',
              label: t('commandPalette.storageMode'),
              icon: <HardDrive className="h-4 w-4" />,
              run: () => {
                dispatch(setLibraryView('storage'))
                void navigate(ROUTES.storageMode())
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'duplicate-notes',
        label: t('commandPalette.duplicates'),
        icon: <Copy className="h-4 w-4" />,
        run: () => {
          dispatch(setSidebarOpen(true))
          dispatch(setLibraryView('duplicates'))
        },
      },
      {
        type: 'action',
        id: 'open-agent',
        label: t('commandPalette.openAgent'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'general' }))
        },
      },
      ...(activeDocument
        ? [
            {
              type: 'action' as const,
              id: 'generate-roadmap',
              label: t('commandPalette.generateRoadmap'),
              hint: activeDocument.title,
              icon: <MapIcon className="h-4 w-4" />,
              run: () => {
                void import('@/lib/library/roadmap').then(async ({ insertDocumentRoadmap }) => {
                  try {
                    const result = await insertDocumentRoadmap(activeDocument.id)
                    if (result.ok) {
                      toast.success(
                        t('panels.insights.roadmapDone', {
                          count: result.plan.count,
                          items: result.plan.itemCount,
                        }),
                      )
                    } else if (!result.plan.phases?.length) {
                      toast.error(t('panels.insights.roadmapEmpty'))
                    } else {
                      toast.error(t('panels.insights.roadmapError'))
                    }
                  } catch {
                    toast.error(t('panels.insights.roadmapError'))
                  }
                })
              },
            },
          ]
        : []),
      {
        type: 'action',
        id: 'open-spellcheck-agent',
        label: t('commandPalette.openSpellcheckAgent'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'proofreader' }))
        },
      },
      {
        type: 'action',
        id: 'agent-daily-digest',
        label: t('agent.recipes.dailyDigest'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'general' }))
          void import('@/lib/library/agent-recipe-runner').then(({ runAgentRecipeFromPalette }) =>
            runAgentRecipeFromPalette('daily_digest'),
          )
        },
      },
      {
        type: 'action',
        id: 'agent-weekly-review',
        label: t('agent.recipes.weeklyReview'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'general' }))
          void import('@/lib/library/agent-recipe-runner').then(({ runAgentRecipeFromPalette }) =>
            runAgentRecipeFromPalette('weekly_review'),
          )
        },
      },
      {
        type: 'action',
        id: 'agent-meeting-wrap',
        label: t('agent.recipes.meetingWrap'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'general' }))
          void import('@/lib/library/agent-recipe-runner').then(({ runAgentRecipeFromPalette }) =>
            runAgentRecipeFromPalette('meeting_wrap'),
          )
        },
      },
      {
        type: 'action',
        id: 'agent-note-to-template',
        label: t('agent.recipes.noteToTemplate'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'general' }))
          void import('@/lib/library/agent-recipe-runner').then(({ runAgentRecipeFromPalette }) =>
            runAgentRecipeFromPalette('note_to_template'),
          )
        },
      },
      {
        type: 'action',
        id: 'agent-spellcheck',
        label: t('agent.recipes.spellcheck'),
        icon: <Bot className="h-4 w-4" />,
        run: () => {
          dispatch(openAgentPanel({ persona: 'proofreader' }))
        },
      },
      {
        type: 'action',
        id: 'language',
        label: (() => {
          const idx = localeOptions.findIndex((item) => item.code === locale)
          const next = localeOptions[(idx + 1 + localeOptions.length) % localeOptions.length]
          return t('commandPalette.switchLanguage', { language: next?.label ?? 'English' })
        })(),
        hint: (() => {
          const idx = localeOptions.findIndex((item) => item.code === locale)
          const next = localeOptions[(idx + 1 + localeOptions.length) % localeOptions.length]
          return next?.short ?? 'EN'
        })(),
        icon: <Languages className="h-4 w-4" />,
        run: () => {
          const idx = localeOptions.findIndex((item) => item.code === locale)
          const next = localeOptions[(idx + 1 + localeOptions.length) % localeOptions.length]
          if (!next) return
          dispatch(setLocale(next.code))
          toast.success(t('toasts.localeChanged'), next.label)
        },
      },
      {
        type: 'action',
        id: 'theme',
        label: t('commandPalette.toggleTheme'),
        hint: getDisplayKeysForShortcut('toggleTheme', shortcutOverrides).join(''),
        icon: <Moon className="h-4 w-4" />,
        run: () => {
          const next = cycleThemeId(themeSettings.themeId)
          dispatch(setThemeSettings(createThemeSelection(themeSettings, next)))
        },
      },
      {
        type: 'action',
        id: 'random-theme',
        label: t('commandPalette.randomTheme'),
        hint: t('commandPalette.randomThemeHint'),
        icon: <Shuffle className="h-4 w-4" />,
        run: () => {
          void generateRandomTheme().then((theme) => {
            dispatch(setThemeSettings(createCustomThemeSelection(themeSettings, theme)))
          })
        },
      },
      {
        type: 'action',
        id: 'folder',
        label: t('commandPalette.newFolder'),
        icon: <FolderPlus className="h-4 w-4" />,
        run: () => {
          void promptAndCreateFolder({ t, dispatch })
        },
      },
    ],
    [
      activeDocument,
      activeDocumentRecord,
      dispatch,
      documents,
      folders,
      focusMode,
      journalArgs,
      navigate,
      openDemoGuide,
      readingMode,
      recentlyClosedIds,
      recentDocumentIds,
      secondaryDocumentId,
      clipboardHistoryOpen,
      backlinksPanelOpen,
      openDocumentIds,
      locale,
      localeOptions,
      shortcutOverrides,
      nlpEnabled,
      activeDocumentId,
      t,
      themeSettings,
      storageModeEnabled,
      pluginActions,
    ],
  )

  const folderFilterId = folderOnly ? activeDocument?.folderId ?? '__none__' : null

  const matchesFolder = useCallback(
    (doc: { folderId: string | null }) => {
      if (!folderFilterId) return true
      if (folderFilterId === '__none__') return false
      return doc.folderId === folderFilterId
    },
    [folderFilterId],
  )

  const headingItems: PaletteItem[] = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q || (searchScope !== 'all' && searchScope !== 'headings')) return []
    if (!activeDocumentRecord && !activeDocument) return []

    const editor = editorRefs.editor
    const headings =
      editor && !editor.isDestroyed
        ? collectHeadingOutline(editor).map((item) => item.preview || item.label)
        : collectHeadingsFromJson(activeDocumentRecord?.contentJson ?? '')

    return fuzzyFilter(headings, q, (label) => label, { limit: 8 }).map((label) => ({
        type: 'heading' as const,
        id: `heading:${label}`,
        label,
        hint: activeDocument?.title,
        icon: <Heading className="h-4 w-4" />,
        run: () => {
          const currentEditor = editorRefs.editor
          if (!currentEditor || currentEditor.isDestroyed) {
            dispatch(setPendingEditorSearch(label))
            return
          }
          const item = collectHeadingOutline(currentEditor).find(
            (entry) => (entry.preview || entry.label) === label,
          )
          if (item) {
            focusOutlineItem(currentEditor, item)
          } else {
            dispatch(setPendingEditorSearch(label))
          }
        },
      }))
  }, [activeDocument, activeDocumentRecord, dispatch, query, searchScope])

  const tagItems: PaletteItem[] = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q || (searchScope !== 'all' && searchScope !== 'tags')) return []
    const tags = new Set<string>()
    for (const doc of documents) {
      if (doc.deletedAt != null) continue
      if (!matchesFolder(doc)) continue
      for (const tag of doc.tags) tags.add(tag)
    }
    return fuzzyFilter([...tags], q, (tag) => tag, { limit: 8 }).map((tag) => ({
        type: 'tag' as const,
        id: `tag:${tag}`,
        label: tag,
        hint: t('commandPalette.filterTags'),
        icon: <Tag className="h-4 w-4" />,
        run: () => {
          dispatch(setActiveTagFilter(tag))
          dispatch(setCommandPaletteOpen(false))
        },
      }))
  }, [dispatch, documents, matchesFolder, query, searchScope, t])

  const commentItems: PaletteItem[] = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q || (searchScope !== 'all' && searchScope !== 'comments')) return []
    return fuzzyFilter(
      commentHits,
      q,
      (hit) => [hit.body, hit.quote, hit.documentTitle],
      { limit: 8 },
    ).map((hit) => ({
        type: 'action' as const,
        id: `comment:${hit.id}`,
        label: hit.body.slice(0, 80) || hit.quote.slice(0, 80),
        hint: hit.documentTitle,
        icon: <MessageSquare className="h-4 w-4" />,
        run: () => {
          dispatch(setActiveDocumentId(hit.documentId))
          const cached = peekCachedDocument(hit.documentId)
          if (cached) dispatch(setActiveDocument(cached))
          else prefetchDocument(hit.documentId)
          navigate(ROUTES.document(hit.documentId))
          window.setTimeout(() => {
            const editor = editorRefs.editor
            if (editor && !editor.isDestroyed) {
              focusComment(editor, hit.id)
              dispatch(setCommentsPanelOpen(true))
            }
          }, 120)
        },
      }))
  }, [commentHits, dispatch, navigate, query, searchScope])

  useEffect(() => {
    if (!open) return
    void nlpStatus()
      .then((status) => {
        setNlpStatusState(status)
        setNlpEnabled(status.enabled && status.sidecarOk)
      })
      .catch(() => {
        setNlpStatusState(null)
        setNlpEnabled(false)
      })
  }, [open, documents.length])

  const documentItems: PaletteItem[] = useMemo(() => {
    if (searchScope === 'headings' || searchScope === 'tags' || searchScope === 'comments') {
      return []
    }

    const byId = new Map(
      documents
        .filter((doc) => doc.deletedAt == null && matchesFolder(doc))
        .map((doc) => [doc.id, doc]),
    )

    const mapHit = (hit: SearchHit, icon: React.ReactNode): PaletteItem => ({
      type: 'document' as const,
      id: hit.documentId,
      label: hit.title,
      snippetHtml: hit.snippet,
      icon,
      run: () => {
        const needle = citationSearchQuery(hit.snippet) || query.trim()
        if (needle) dispatch(setPendingEditorSearch(needle))
        dispatch(setActiveDocumentId(hit.documentId))
        const cached = peekCachedDocument(hit.documentId)
        if (cached) dispatch(setActiveDocument(cached))
        else prefetchDocument(hit.documentId)
        navigate(ROUTES.document(hit.documentId))
      },
    })

    if (searchScope === 'semantic') {
      return semanticHits
        .filter((hit) => byId.has(hit.documentId))
        .map((hit) => mapHit(hit, <Sparkles className="h-4 w-4" />))
    }

    const merged = new Map<string, PaletteItem>()
    if (isHybridSearchScope(searchScope) && hits.length > 0 && hits.some((hit) => hit.matchKind)) {
      return hits
        .filter((hit) => byId.has(hit.documentId))
        .map((hit) =>
          mapHit(
            hit,
            hit.matchKind === 'semantic' || hit.matchKind === 'both' ? (
              <Sparkles className="h-4 w-4" />
            ) : (
              <FileText className="h-4 w-4" />
            ),
          ),
        )
    }

    // Hybrid results without matchKind: prefer FTS order, then append semantic-only.
    if (isHybridSearchScope(searchScope) && hits.length > 0 && semanticHits.length > 0) {
      const semanticIds = new Set(semanticHits.map((item) => item.documentId))
      const mergedIds = new Set<string>()
      const ordered: SearchHit[] = []
      for (const hit of hits) {
        if (!byId.has(hit.documentId) || mergedIds.has(hit.documentId)) continue
        mergedIds.add(hit.documentId)
        ordered.push(hit)
      }
      for (const hit of semanticHits) {
        if (!byId.has(hit.documentId) || mergedIds.has(hit.documentId)) continue
        mergedIds.add(hit.documentId)
        ordered.push(hit)
      }
      return ordered
        .slice(0, 12)
        .map((hit) =>
          mapHit(hit, semanticIds.has(hit.documentId) ? <Sparkles className="h-4 w-4" /> : <FileText className="h-4 w-4" />),
        )
    }
    if (hits.length > 0 && (searchScope === 'all' || searchScope === 'content')) {
      for (const hit of hits.filter((item) => byId.has(item.documentId))) {
        merged.set(hit.documentId, mapHit(hit, <FileText className="h-4 w-4" />))
      }
    }
    if (semanticHits.length > 0 && (searchScope === 'all' || searchScope === 'content')) {
      for (const hit of semanticHits.filter((item) => byId.has(item.documentId))) {
        if (!merged.has(hit.documentId)) {
          merged.set(hit.documentId, mapHit(hit, <Sparkles className="h-4 w-4" />))
        }
      }
    }
    if (merged.size > 0) {
      return [...merged.values()]
    }

    const q = query.trim()
    if (q.length > 0) {
      if (searchScope === 'wiki') {
        const wikiDocs = [...byId.values()].filter((doc) => linkedTargetIds.has(doc.id))
        const ranked =
          titleMatches.length > 0
            ? titleMatches
                .map((hit) => byId.get(hit.id))
                .filter((doc): doc is NonNullable<typeof doc> => !!doc && linkedTargetIds.has(doc.id))
            : fuzzyFilter(wikiDocs, q.toLowerCase(), (doc) => doc.title, { limit: 10 })
        return ranked.slice(0, 10).map((doc) => ({
          type: 'document' as const,
          id: doc.id,
          label: doc.title,
          icon: <Link2 className="h-4 w-4" />,
          run: () => {
            dispatch(setActiveDocumentId(doc.id))
            const cached = peekCachedDocument(doc.id)
            if (cached) dispatch(setActiveDocument(cached))
            else prefetchDocument(doc.id)
            navigate(ROUTES.document(doc.id))
          },
        }))
      }

      if (searchScope === 'all' || searchScope === 'titles') {
        const ranked =
          titleMatches.length > 0
            ? titleMatches
                .map((hit) => byId.get(hit.id))
                .filter((doc): doc is NonNullable<typeof doc> => !!doc)
            : fuzzyFilter([...byId.values()], q.toLowerCase(), (doc) => doc.title, { limit: 10 })
        return ranked.slice(0, 10).map((doc) => ({
          type: 'document' as const,
          id: doc.id,
          label: doc.title,
          icon: <FileText className="h-4 w-4" />,
          run: () => {
            dispatch(setActiveDocumentId(doc.id))
            const cached = peekCachedDocument(doc.id)
            if (cached) dispatch(setActiveDocument(cached))
            else prefetchDocument(doc.id)
            navigate(ROUTES.document(doc.id))
          },
        }))
      }

      return []
    }

    if (searchScope !== 'all' && searchScope !== 'titles') return []

    const recent = recentDocumentIds
      .map((id) => byId.get(id))
      .filter((doc): doc is NonNullable<typeof doc> => doc != null)
      .slice(0, 8)

    return recent.map((doc) => ({
      type: 'document' as const,
      id: doc.id,
      label: doc.title,
      icon: <FileText className="h-4 w-4" />,
      run: () => {
        dispatch(setActiveDocumentId(doc.id))
        const cached = peekCachedDocument(doc.id)
        if (cached) dispatch(setActiveDocument(cached))
        else prefetchDocument(doc.id)
        navigate(ROUTES.document(doc.id))
      },
    }))
  }, [
    dispatch,
    documents,
    hits,
    linkedTargetIds,
    matchesFolder,
    navigate,
    query,
    recentDocumentIds,
    searchScope,
    semanticHits,
    titleMatches,
  ])

  const filteredActions = useMemo(() => {
    const q = query.trim()
    if (!q) return actions
    return fuzzyFilter(actions, q, (item) => [
      item.label,
      item.type === 'action' ? (item.hint ?? '') : '',
    ])
  }, [actions, query])

  const searchItems = useMemo(
    () => [...headingItems, ...tagItems, ...commentItems],
    [commentItems, headingItems, tagItems],
  )

  const items = useMemo(
    () => [...filteredActions, ...searchItems, ...documentItems],
    [documentItems, filteredActions, searchItems],
  )

  const searchDebouncer = useDebouncer(
    async (value: string, scope: SearchScope) => {
        const q = value.trim()
        const expanded = q.length >= 1 ? await expandSearchQuery(q, 4) : null
        const titleQ = expanded?.rewritten || q
        const contentQ = expanded?.rewritten || q

        if (q.length >= 1 && (scope === 'all' || scope === 'titles' || scope === 'wiki')) {
          try {
            setTitleMatches(await findDocumentsByTitle(titleQ, 12))
          } catch {
            setTitleMatches([])
          }
        } else {
          setTitleMatches([])
        }

        if (q.length < 2 || scope === 'headings' || scope === 'tags' || scope === 'wiki' || scope === 'titles') {
          setHits([])
          setSemanticHits([])
          return
        }

        const runSemantic =
          scope === 'semantic' || (scope === 'all' || scope === 'content')
        if (runSemantic && nlpEnabled) {
          try {
            const mode = scope === 'semantic' ? 'semantic' : 'hybrid'
            const results = await nlpSearch(contentQ, { limit: 12, mode })
            if (mode === 'semantic') {
              setSemanticHits(results)
              setHits([])
            } else {
              setHits(results)
              setSemanticHits(
                results.filter(
                  (hit) => hit.matchKind === 'semantic' || hit.matchKind === 'both',
                ),
              )
            }
            setSemanticError(null)
          } catch (error) {
            setSemanticHits([])
            setHits([])
            const message = describeNlpSearchFailure(nlpStatusState, error)
            setSemanticError(message)
            if (searchScope === 'semantic') {
              toast.error(
                message.startsWith('nlp.')
                  ? t(message)
                  : t('commandPalette.semanticSearchError', { detail: message }),
              )
            }
          }
        } else {
          setSemanticHits([])
          if (runSemantic && nlpStatusState?.enabled && !nlpStatusState.sidecarOk) {
            setSemanticError('nlp.sidecarUnavailable')
          } else {
            setSemanticError(null)
          }
        }

        if (scope === 'semantic') {
          setCommentHits([])
          return
        }

        if (scope === 'comments') {
          const docs = documents.filter((doc) => doc.deletedAt == null)
          const rows: Array<{
            id: string
            body: string
            quote: string
            documentId: string
            documentTitle: string
          }> = []
          for (const doc of docs.slice(0, 24)) {
            try {
              const threads = await listCommentThreads(doc.id)
              for (const thread of threads) {
                const body = thread.comments.map((comment) => comment.body).join(' ')
                rows.push({
                  id: thread.id,
                  body,
                  quote: thread.quote,
                  documentId: doc.id,
                  documentTitle: doc.title,
                })
              }
            } catch {
              // skip
            }
          }
          setCommentHits(rows)
          setHits([])
          return
        }

        if (runSemantic && nlpEnabled && (scope === 'all' || scope === 'content')) {
          return
        }

        try {
          const results = await searchDocuments(contentQ, 12)
          setHits(results)
        } catch {
          setHits([])
        }
    },
    { wait: 200 },
  )

  useEffect(() => {
    if (!open) {
      searchDebouncer.cancel()
      return
    }
    setQuery('')
    setHits([])
    setTitleMatches([])
    setSemanticHits([])
    setCommentHits([])
    setSelected(0)
    setSearchScope('all')
    setFolderOnly(false)
    window.setTimeout(() => inputRef.current?.focus(), 0)
  }, [open, searchDebouncer])

  useEffect(() => {
    setSelected(0)
    searchDebouncer.maybeExecute(query, searchScope)
  }, [query, searchDebouncer, searchScope])

  useEffect(() => {
    if (!open) return

    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'ArrowDown') {
        event.preventDefault()
        setSelected((index) => Math.min(index + 1, Math.max(items.length - 1, 0)))
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault()
        setSelected((index) => Math.max(index - 1, 0))
      }
      if (event.key === 'Enter' && items[selected]) {
        event.preventDefault()
        items[selected].run()
        dispatch(setCommandPaletteOpen(false))
      }
    }

    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [dispatch, items, open, selected])

  return (
    <Dialog open={open} onOpenChange={(next) => dispatch(setCommandPaletteOpen(next))}>
      {open && (
        <DialogContent className="command-palette-dialog top-[12vh] max-w-[560px] translate-y-0 gap-0 overflow-hidden rounded-[var(--radius-lg)] border border-[var(--color-border)] bg-[var(--color-background)] p-0 shadow-[0_16px_48px_rgba(15,15,15,0.16)]">
        <div className="flex items-center gap-2.5 border-b border-[var(--color-border)] px-4 py-3">
          <Search className="h-4 w-4 text-[var(--color-muted-foreground)]" />
          <input
            ref={inputRef}
            className="flex-1 border-none bg-transparent text-[15px] font-medium tracking-[-0.01em] text-[var(--color-foreground)] outline-none placeholder:font-normal placeholder:text-[var(--color-muted-foreground)]"
            placeholder={t('commandPalette.placeholder')}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <kbd className="rounded-[var(--radius-sm)] border border-[var(--color-border)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--color-muted-foreground)]">
            ⌘K
          </kbd>
        </div>

        <div className="command-palette-filters titlebar-no-drag">
          <div className="command-palette-filter-row">
            {SEARCH_SCOPES.map((scope) => (
              <button
                key={scope}
                type="button"
                className={cn('command-palette-filter-chip', searchScope === scope && 'is-active')}
                onClick={() => setSearchScope(scope)}
              >
                {t(`commandPalette.scope.${scope}`)}
              </button>
            ))}
          </div>
          {activeDocument && (
            <button
              type="button"
              className={cn('command-palette-filter-chip', folderOnly && 'is-active')}
              onClick={() => setFolderOnly((value) => !value)}
            >
              <FolderOpen className="h-3 w-3" />
              {t('commandPalette.filterFolder')}
            </button>
          )}
        </div>

        {semanticError &&
          (searchScope === 'semantic' || searchScope === 'all' || searchScope === 'content') && (
            <p className="border-t border-[var(--color-border)] px-4 py-2 text-[12px] leading-relaxed text-[var(--color-destructive)]">
              {semanticError.startsWith('nlp.') ? t(semanticError) : semanticError}
            </p>
          )}

        <div className="max-h-[360px] overflow-y-auto p-2">
          {items.length === 0 ? (
            <p className="px-3 py-6 text-center text-[13px] text-[var(--color-muted-foreground)]">
              {t('commandPalette.noResults')}
            </p>
          ) : (
            <>
              {filteredActions.length > 0 && (
                <>
                  <p className="command-palette-section-label">{t('commandPalette.sectionActions')}</p>
                  {filteredActions.map((item, index) => (
                    <PaletteRow
                      key={`${item.type}-${item.id}`}
                      item={item}
                      selected={selected === index}
                      onSelect={() => setSelected(index)}
                      onRun={() => {
                        item.run()
                        dispatch(setCommandPaletteOpen(false))
                      }}
                    />
                  ))}
                </>
              )}
              {searchItems.length > 0 && (
                <>
                  <p className="command-palette-section-label">{t('commandPalette.sectionSearch')}</p>
                  {searchItems.map((item, index) => {
                    const flatIndex = filteredActions.length + index
                    return (
                      <PaletteRow
                        key={`${item.type}-${item.id}`}
                        item={item}
                        selected={selected === flatIndex}
                        onSelect={() => setSelected(flatIndex)}
                        onRun={() => {
                          item.run()
                          dispatch(setCommandPaletteOpen(false))
                        }}
                      />
                    )
                  })}
                </>
              )}
              {documentItems.length > 0 && (
                <>
                  <p className="command-palette-section-label">
                    {hits.length > 0
                      ? t('commandPalette.sectionDocuments')
                      : t('commandPalette.sectionRecent')}
                  </p>
                  {documentItems.map((item, index) => {
                    const flatIndex = filteredActions.length + searchItems.length + index
                    return (
                      <PaletteRow
                        key={`${item.type}-${item.id}`}
                        item={item}
                        selected={selected === flatIndex}
                        onSelect={() => setSelected(flatIndex)}
                        onRun={() => {
                          item.run()
                          dispatch(setCommandPaletteOpen(false))
                        }}
                      />
                    )
                  })}
                </>
              )}
            </>
          )}
        </div>
        </DialogContent>
      )}
    </Dialog>
  )
}

function PaletteRow({
  item,
  selected,
  onSelect,
  onRun,
}: {
  item: PaletteItem
  selected: boolean
  onSelect: () => void
  onRun: () => void
}) {
  return (
    <button
      type="button"
      className={cn(
        'flex w-full items-center gap-2.5 rounded-[var(--radius-sm)] border border-transparent px-3 py-2.5 text-left transition-colors',
        selected && 'bg-[var(--color-hover)]',
        !selected && 'hover:bg-[var(--color-hover)]',
      )}
      onMouseEnter={onSelect}
      onClick={onRun}
    >
      <span className="text-[var(--color-muted-foreground)]">{item.icon}</span>
      <span className="min-w-0 flex-1">
        <span className="block text-[13px] font-medium tracking-[-0.01em] text-[var(--color-foreground)]">
          {item.label}
        </span>
        {item.type === 'document' && item.snippetHtml ? (
          <span
            className="command-palette-snippet block truncate font-mono text-[10px] text-[var(--color-muted-foreground)]"
            dangerouslySetInnerHTML={{ __html: sanitizeSnippet(item.snippetHtml) }}
          />
        ) : item.type === 'action' && item.hint ? (
          <span className="block truncate font-mono text-[10px] text-[var(--color-muted-foreground)]">
            {item.hint}
          </span>
        ) : (item.type === 'heading' || item.type === 'tag') && item.hint ? (
          <span className="block truncate font-mono text-[10px] text-[var(--color-muted-foreground)]">
            {item.hint}
          </span>
        ) : null}
      </span>
    </button>
  )
}
