import { lazy, Suspense, useEffect, useMemo, useState } from 'react'
import { useNavigate, useRouterState } from '@tanstack/react-router'
import { useTranslation } from 'react-i18next'
import {
  Check,
  ChevronRight,
  Circle,
  Home,
  Loader2,
  Plus,
  BookOpen,
  Unlock,
  X,
} from 'lucide-react'
import { DocumentTitleField } from '@/components/DocumentTitleField'
import { DemoGuideButton } from '@/components/DemoGuideButton'
import { DocumentNavBreadcrumb } from '@/components/layout/DocumentNavBreadcrumb'
import { LocaleSelect } from '@/components/LocaleSelect'
import { EditorDocumentToolsMenu } from '@/components/editor/EditorDocumentToolsMenu'
import { EditorFileMenu } from '@/components/editor/EditorFileMenu'
import { EditorViewModeToggle } from '@/components/editor/EditorViewModeToggle'
import { SidebarToggle } from '@/components/SidebarToggle'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { SuspenseFallback } from '@/components/ui/spinner'
import { IconTooltip } from '@/components/ui/tooltip'
import { exportDocument, listFolders, pickAndImportFiles, pickAndImportFolder, revealInFinder } from '@/lib/db/api'
import { recordImportBatch } from '@/lib/import/record-import-batch'
import { toastImportDocumentsResult } from '@/lib/import-document'
import { setFolders } from '@/store/foldersSlice'
import { listPluginExportFormats, listPluginImportFormats } from '@/lib/plugins'
import { open } from '@tauri-apps/plugin-dialog'
import { readFile } from '@tauri-apps/plugin-fs'
import { getCachedParsedContent } from '@/lib/cache/document-cache'
import { dismissToast, fileBasename, toast } from '@/lib/toast'
import { prependDocumentSummary } from '@/lib/db/library-sync'
import { tiptapJsonToHtmlPreferRust } from '@/lib/export/html-prefer-rust'
import { tiptapJsonToMarkdown } from '@/lib/export/markdown'
import { tiptapToPlainText } from '@/lib/export/plain-text'
import { exportEditorSelection } from '@/lib/export/selection'
import {
  copyDocumentMarkdown,
  copyDocumentPath,
  revealDocumentSource,
  shareDocumentPackage,
  type ShareDocumentAction,
} from '@/lib/export/share-package'
import { printDocumentFromContent } from '@/lib/export/print-document'
import { ROUTES, useSettingsSections } from '@/lib/routes'
import { closeActiveDocumentAndMaybeHome, goToHome } from '@/lib/navigation'
import { duplicateAndOpenDocument } from '@/lib/duplicate-and-open-document'
import { trashDocumentWithUndo } from '@/lib/trash-document'
import { cn } from '@/lib/utils'
import { useAppDispatch, useAppSelector } from '@/store/hooks'
import { editorRefs } from '@/store/editorRefs'
import {
  setActiveDocument,
  setActiveDocumentId,
  setSaveStatus,
  setReadingMode,
  setShareDialogOpen,
  setTrashOpen,
  updateDocuments,
} from '@/store/documentsSlice'
import { setTemplatePickerOpen } from '@/store/settingsSlice'
import { setSaveCustomTemplateDialog } from '@/store/templatesSlice'
import { ShareDocumentDialog } from '@/components/export/ShareDocumentDialog'
import { openImageConvertDialog } from '@/lib/image-convert-dialog'

const PdfPreviewDialog = lazy(() =>
  import('@/components/export/PdfPreviewDialog').then((module) => ({
    default: module.PdfPreviewDialog,
  })),
)

function SaveStatus() {
  const status = useAppSelector((state) => state.documents.saveStatus)
  const diskSyncWarning = useAppSelector((state) => state.documents.diskSyncWarning)
  const folderSyncStatus = useAppSelector((state) => state.documents.folderSyncStatus)
  const { t } = useTranslation()
  const navigate = useNavigate()

  if (status === 'saving') {
    return (
      <Badge className="status-pill save-status-pill save-status-pill--saving h-6 gap-1 bg-[var(--color-hover)] px-2 text-[11px] font-medium text-[var(--color-muted-foreground)]">
        <Loader2 className="h-3 w-3 animate-spin" />
        {t('common.saving')}
      </Badge>
    )
  }

  if (status === 'dirty') {
    return (
      <Badge className="status-pill save-status-pill save-status-pill--dirty h-6 gap-1 border-transparent bg-[color-mix(in_srgb,#ff9500_14%,transparent)] px-2 text-[11px] font-medium text-[#c93400] dark:text-[#ff9f0a]">
        <Circle className="h-2.5 w-2.5 fill-current" />
        {t('common.unsaved')}
      </Badge>
    )
  }

  if (status === 'error') {
    return (
      <Badge className="status-pill save-status-pill save-status-pill--error h-6 border-transparent bg-[color-mix(in_srgb,var(--color-destructive)_14%,transparent)] px-2 text-[11px] font-medium text-[var(--color-destructive)]">
        {t('common.saveError')}
      </Badge>
    )
  }

  const conflicts = folderSyncStatus?.conflictCount ?? 0

  return (
    <>
      {conflicts > 0 ? (
        <Badge
          className="status-pill h-6 cursor-pointer gap-1 border-transparent bg-[color-mix(in_srgb,#ff9500_14%,transparent)] px-2 text-[11px] font-medium text-[#c93400] dark:text-[#ff9f0a]"
          title={t('diskSync.conflictsDescription', { count: conflicts })}
          onClick={() => void navigate(ROUTES.settingsSection('storage'))}
        >
          {t('settings.storage.syncConflictsBadge', { count: conflicts })}
        </Badge>
      ) : null}
      <Badge
        className={cn(
          'status-pill save-status-pill save-status-pill--saved h-6 gap-1 border-transparent px-2 text-[11px] font-medium',
          diskSyncWarning
            ? 'bg-[color-mix(in_srgb,#ff9500_14%,transparent)] text-[#c93400] dark:text-[#ff9f0a]'
            : 'bg-[color-mix(in_srgb,#34c759_14%,transparent)] text-[#248a3d] dark:text-[#30d158]',
        )}
        title={diskSyncWarning ?? undefined}
      >
        <Check className="h-3 w-3" />
        {diskSyncWarning ? t('common.savedNoDisk') : t('common.saved')}
      </Badge>
    </>
  )
}

function SettingsChrome() {
  const pathname = useRouterState({ select: (state) => state.location.pathname })
  const settingsSections = useSettingsSections()
  const { t } = useTranslation()
  const dispatch = useAppDispatch()
  const navigate = useNavigate()
  const active =
    settingsSections.find((section) => pathname === `/settings/${section.id}`) ??
    settingsSections[0]

  return (
    <header className="app-chrome titlebar-drag [[data-sidebar-drawer=true]_&]:pl-[78px]">
      <div className="titlebar-no-drag titlebar-interactive flex min-w-0 flex-1 items-center gap-2">
        <SidebarToggle />
        <div className="flex min-w-0 items-center gap-1.5 text-[13px]">
          <span className="font-semibold text-[var(--color-foreground)]">{t('nav.settings')}</span>
          <ChevronRight className="h-3.5 w-3.5 text-[var(--color-muted-foreground)]" />
          <span className="truncate text-[var(--color-muted-foreground)]">{active.label}</span>
        </div>
      </div>
      <div className="titlebar-no-drag titlebar-interactive flex shrink-0 items-center gap-1.5">
        <IconTooltip label={t('fileMenu.goHome')}>
          <Button
            variant="outline"
            size="sm"
            onClick={() => goToHome({ dispatch, navigate })}
            aria-label={t('fileMenu.goHome')}
          >
            <Home className="h-3.5 w-3.5 shrink-0" />
            <span className="[[data-layout-tier=medium]_&]:hidden [[data-layout-tier=narrow]_&]:hidden [[data-layout-tier=tight]_&]:hidden">
              {t('nav.home')}
            </span>
          </Button>
        </IconTooltip>
      </div>
    </header>
  )
}

function DocsChrome() {
  const { t } = useTranslation()

  return (
    <header className="app-chrome titlebar-drag [[data-sidebar-drawer=true]_&]:pl-[78px]">
      <div className="titlebar-no-drag titlebar-interactive flex min-w-0 flex-1 items-center gap-2">
        <SidebarToggle />
        <div className="flex min-w-0 items-center gap-1.5 text-[13px]">
          <span className="font-semibold text-[var(--color-foreground)]">{t('nav.docs')}</span>
        </div>
      </div>
    </header>
  )
}

function PluginsChrome() {
  const { t } = useTranslation()

  return (
    <header className="app-chrome titlebar-drag [[data-sidebar-drawer=true]_&]:pl-[78px]">
      <div className="titlebar-no-drag titlebar-interactive flex min-w-0 flex-1 items-center gap-2">
        <SidebarToggle />
        <div className="flex min-w-0 items-center gap-1.5 text-[13px]">
          <span className="font-semibold text-[var(--color-foreground)]">{t('nav.plugins')}</span>
        </div>
      </div>
    </header>
  )
}

function EditorChrome() {
  const document = useAppSelector((state) => state.documents.activeDocument)
  const documents = useAppSelector((state) => state.documents.documents)
  const activeId = useAppSelector((state) => state.documents.activeDocumentId)
  const openDocumentIds = useAppSelector((state) => state.documents.openDocumentIds)
  const secondaryDocumentId = useAppSelector((state) => state.documents.secondaryDocumentId)
  const pinnedDocumentIds = useAppSelector((state) => state.documents.pinnedDocumentIds)
  const pageSetup = useAppSelector((state) => state.settings.pageSetup)
  const viewMode = useAppSelector((state) => state.settings.editorViewMode)
  const readingMode = useAppSelector((state) => state.documents.readingMode)
  const shareDialogOpen = useAppSelector((state) => state.documents.shareDialogOpen)
  const dispatch = useAppDispatch()
  const navigate = useNavigate()
  const { t } = useTranslation()
  const [pdfPreviewOpen, setPdfPreviewOpen] = useState(false)
  const [exportHtml, setExportHtml] = useState('')
  /** Bump to re-serialize print HTML (open + refresh) without tracking every keystroke. */
  const [pdfHtmlGen, setPdfHtmlGen] = useState(0)

  const pdfPreviewPayload = useMemo(() => {
    if (!document) return null
    return {
      title: document.title,
      // Lazy: native md/txt/html/epub export uses documentId (no TipTap over IPC).
      // FE serializers only for pdf/docx preview.
      plainText: '',
      markdown: '',
      pageSetup,
      contentJson: document.contentJson,
      documentId: document.id,
    }
  }, [document, pageSetup])

  // Print HTML only when preview opens or user hits Refresh — not on every doc edit.
  useEffect(() => {
    if (!pdfPreviewOpen || !document) {
      if (!pdfPreviewOpen) setExportHtml('')
      return
    }
    setExportHtml('')
    let cancelled = false
    void tiptapJsonToHtmlPreferRust({
      contentJson: document.contentJson,
      title: document.title,
      documentId: document.id,
      options: {
        pageSetup,
        forPrint: true,
      },
    }).then((html) => {
      if (!cancelled) setExportHtml(html)
    })
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- intentional: freeze on open/refresh token
  }, [pdfPreviewOpen, pdfHtmlGen])

  async function handleExport(
    format: 'pdf' | 'docx' | 'txt' | 'pages' | 'md' | 'md-llm' | 'html' | 'html-zip' | 'epub',
  ) {
    if (!pdfPreviewPayload || !document) return
    const { plainText, title, markdown, pageSetup: exportPageSetup, contentJson } = pdfPreviewPayload
    try {
      if (format === 'md-llm') {
        const result = await shareDocumentPackage({
          contentJson: document.contentJson,
          title: document.title,
          format: 'md-llm',
          pageSetup,
          documentId: document.id,
        })
        if (result?.path) {
          toast.success(t('toasts.exportDone'), fileBasename(result.path))
        }
        return
      }

      const nativeFormats = new Set(['md', 'txt', 'html', 'html-zip', 'epub'])
      if (nativeFormats.has(format)) {
        const result = await exportDocument(
          '',
          '',
          title,
          format,
          undefined,
          exportPageSetup,
          { documentId: document.id },
        )
        if (result?.path) {
          toast.success(t('toasts.exportDone'), fileBasename(result.path))
          await revealInFinder(result.path)
        }
        return
      }

      const html =
        exportHtml ||
        (await tiptapJsonToHtmlPreferRust({
          contentJson,
          title,
          documentId: document.id,
          options: {
            pageSetup: exportPageSetup,
            forPrint: true,
          },
        }))
      const fallbackPlain = plainText || tiptapToPlainText(contentJson)
      const fallbackMd = markdown || tiptapJsonToMarkdown(contentJson, title)
      const result = await exportDocument(
        html,
        fallbackPlain,
        title,
        format,
        fallbackMd,
        exportPageSetup,
      )
      if (result?.path) {
        toast.success(t('toasts.exportDone'), fileBasename(result.path))
        await revealInFinder(result.path)
      }
    } catch {
      toast.error(t('toasts.exportError'))
    }
  }

  async function handleExportSelection(format: 'md' | 'pdf') {
    if (!document) return
    try {
      const ok = await exportEditorSelection({
        editor: editorRefs.editor,
        title: document.title,
        format,
        pageSetup,
      })
      if (!ok) {
        toast.info(t('fileMenu.exportSelectionEmpty'))
        return
      }
      toast.success(t('toasts.exportDone'))
    } catch {
      toast.error(t('toasts.exportError'))
    }
  }

  async function handleExportStructuredPdf(kind: 'invoice' | 'library-report') {
    try {
      const {
        exportInvoicePdf,
        exportLibraryReportPdf,
        exportStructuredPdfAndReveal,
      } = await import('@/lib/export/structured-pdf')
      if (kind === 'invoice') {
        const { promptInvoiceOptions } = await import('@/lib/invoice-dialog')
        const input = await promptInvoiceOptions({
          items: [
            {
              description:
                document?.title?.trim() || t('structuredPdf.invoiceDefaultDescription'),
              quantity: 1,
              unitPrice: 0,
            },
          ],
          notes: t('structuredPdf.invoiceNotes'),
        })
        if (!input) return
        const result = await exportInvoicePdf(input)
        const path = await exportStructuredPdfAndReveal(result)
        if (path) toast.success(t('toasts.exportDone'), fileBasename(path))
        else toast.info(t('structuredPdf.exportCancelled'))
        return
      }
      const result = await exportLibraryReportPdf({
        title: t('structuredPdf.libraryReportTitle'),
        footerNote: t('structuredPdf.libraryReportFooter'),
      })
      const path = await exportStructuredPdfAndReveal(result)
      if (path) toast.success(t('toasts.exportDone'), fileBasename(path))
      else toast.info(t('structuredPdf.exportCancelled'))
    } catch {
      toast.error(t('structuredPdf.exportError'))
    }
  }

  async function handleShareAction(action: ShareDocumentAction) {
    if (!document) return

    try {
      if (action === 'copy-markdown') {
        await copyDocumentMarkdown(document.contentJson, document.title)
        toast.success(t('toasts.markdownCopied'))
        return
      }

      if (action === 'copy-path') {
        try {
          const path = await copyDocumentPath(document.filePath)
          toast.success(t('toasts.pathCopied'), path)
        } catch {
          toast.error(t('toasts.pathMissing'))
        }
        return
      }

      if (action === 'reveal') {
        try {
          await revealDocumentSource(document.filePath)
        } catch {
          toast.error(t('toasts.pathMissing'))
        }
        return
      }

      const result = await shareDocumentPackage({
        contentJson: document.contentJson,
        title: document.title,
        format: action,
        pageSetup,
        documentId: document.id,
      })
      if (result?.path) {
        toast.success(t('toasts.sharePackageDone'), result.path)
      }
    } catch {
      toast.error(t('toasts.sharePackageError'))
    }
  }

  async function applyImportResult(
    result: Awaited<ReturnType<typeof pickAndImportFiles>>,
  ) {
    if (!result) return
    toastImportDocumentsResult(result, (key, options) => t(key, options))
    if (result.imported.length === 0) return
    if (result.imported.some((doc) => doc.folderId)) {
      try {
        dispatch(setFolders(await listFolders()))
      } catch {
        // Documents still imported; folder tree refresh is best-effort.
      }
    }
    for (const doc of result.imported) {
      dispatch(updateDocuments((prev) => prependDocumentSummary(prev, doc)))
    }
    recordImportBatch(dispatch, result.imported)
    const last = result.imported[result.imported.length - 1]!
    dispatch(setActiveDocumentId(last.id))
    dispatch(setActiveDocument(last))
    dispatch(setSaveStatus('saved'))
    navigate(ROUTES.document(last.id))
  }

  async function handleImport() {
    try {
      await applyImportResult(await pickAndImportFiles())
    } catch (error) {
      toast.error(t('fileDrop.failed', { count: 1 }), String(error))
    }
  }

  async function handleImportFolder() {
    const pendingId = toast.info(t('fileDrop.importing'), undefined, { duration: 0 })
    try {
      await applyImportResult(await pickAndImportFolder())
    } catch (error) {
      toast.error(t('fileDrop.failed', { count: 1 }), String(error))
    } finally {
      dismissToast(pendingId)
    }
  }

  async function handlePluginExport(entryId: string) {
    if (!document) return
    const format = listPluginExportFormats().find((item) => item.entryId === entryId)
    if (!format) return
    try {
      await format.export({
        documentId: document.id,
        title: document.title,
        contentJson: document.contentJson,
      })
    } catch (error) {
      toast.error(t('toasts.exportError'), String(error))
    }
  }

  async function handlePluginImport(entryId: string) {
    const format = listPluginImportFormats().find((item) => item.entryId === entryId)
    if (!format) return
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: format.label,
            extensions: format.extensions.length ? format.extensions : ['*'],
          },
        ],
      })
      const path = Array.isArray(selected) ? selected[0] : selected
      if (!path || typeof path !== 'string') return
      const bytes = await readFile(path)
      const fileName = path.split(/[/\\]/).pop() ?? 'import'
      let text: string | undefined
      try {
        text = new TextDecoder().decode(bytes)
      } catch {
        text = undefined
      }
      await format.import({ fileName, bytes, text })
      toast.success(t('toasts.documentImported'), format.label)
    } catch (error) {
      toast.error(t('toasts.importError', { defaultValue: 'Import failed' }), String(error))
    }
  }

  async function handleImportPdfHighlights() {
    try {
      const { pickAndImportPdfHighlights } = await import('@/lib/import/pdf-highlights-pick')
      const result = await pickAndImportPdfHighlights()
      if (!result) return
      const { document: doc, highlightCount } = result
      dispatch(updateDocuments((prev) => prependDocumentSummary(prev, doc)))
      dispatch(setActiveDocumentId(doc.id))
      dispatch(setActiveDocument(doc))
      dispatch(setSaveStatus('saved'))
      toast.success(
        t('toasts.pdfHighlightsImported'),
        t('toasts.pdfHighlightsCount', { count: highlightCount }),
      )
      navigate(ROUTES.document(doc.id))
    } catch (error) {
      toast.error(t('toasts.pdfHighlightsError'), String(error))
    }
  }

  async function handleRevealFile() {
    if (document?.filePath) {
      await revealInFinder(document.filePath)
    }
  }

  function handleSaveAsTemplate() {
    if (!document) return
    dispatch(
      setSaveCustomTemplateDialog({
        open: true,
        content: getCachedParsedContent(document),
        suggestedName: document.title,
        suggestedTitle: document.title,
      }),
    )
  }

  function handleGoHome() {
    goToHome({ dispatch, navigate })
  }

  function handleCloseDocument() {
    closeActiveDocumentAndMaybeHome({
      activeId,
      openDocumentIds,
      pinnedDocumentIds,
      dispatch,
      navigate,
    })
  }

  function copyOpenDocument(kind: 'clone' | 'duplicate') {
    if (!document) return
    void (async () => {
      try {
        const copy = await duplicateAndOpenDocument({
          sourceId: document.id,
          title: `${document.title} ${t(kind === 'clone' ? 'common.cloneSuffix' : 'common.copySuffix')}`,
          dispatch,
          navigate,
        })
        toast.success(
          t(kind === 'clone' ? 'toasts.documentCloned' : 'toasts.documentDuplicated'),
          copy.title,
        )
      } catch (error) {
        toast.error(
          t(kind === 'clone' ? 'toasts.cloneError' : 'toasts.duplicateError'),
          error instanceof Error ? error.message : undefined,
        )
      }
    })()
  }

  function handleMoveToTrash() {
    if (!document) return
    void trashDocumentWithUndo({
      id: document.id,
      documents,
      activeId,
      openDocumentIds,
      secondaryDocumentId,
      dispatch,
      navigate,
      t: (key, options) => t(key, options),
    })
  }

  return (
    <>
      <header
        className="app-chrome editor-header titlebar-drag [[data-sidebar-drawer=true]_&]:pl-[78px]"
        data-tour="app-header"
      >
        <div className="editor-header-left titlebar-no-drag titlebar-interactive flex min-w-0 flex-1 items-center justify-start gap-1.5 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden [&>*]:shrink-0">
          <SidebarToggle />
          {document && !readingMode && (
            <Button
              variant="default"
              size="sm"
              data-tour="new-document"
              onClick={() => dispatch(setTemplatePickerOpen(true))}
            >
              <Plus className="h-3.5 w-3.5 shrink-0" />
              <span className="editor-header-label [[data-layout-tier=medium]_&]:hidden [[data-layout-tier=narrow]_&]:hidden [[data-layout-tier=tight]_&]:hidden">
                {t('common.new')}
              </span>
            </Button>
          )}
          {document && !readingMode && <DemoGuideButton size="sm" />}
          <EditorFileMenu
            hasDocument={!!document}
            hasFilePath={!!document?.filePath}
            onImport={() => void handleImport()}
            onImportFolder={() => void handleImportFolder()}
            onImportPdfHighlights={() => void handleImportPdfHighlights()}
            onConvertImages={() => openImageConvertDialog()}
            onPluginImport={(id) => void handlePluginImport(id)}
            onRevealFile={() => void handleRevealFile()}
            onPdfPreview={
              document
                ? () => {
                    setPdfHtmlGen((n) => n + 1)
                    setPdfPreviewOpen(true)
                  }
                : undefined
            }
            onPrint={
              document
                ? () => {
                    if (editorRefs.printHandler) {
                      editorRefs.printHandler()
                      return
                    }
                    void printDocumentFromContent(document.contentJson, document.title, {
                      pageSetup,
                      includeTitleHeading: true,
                    }).catch((error) => {
                      toast.error(t('fileMenu.print'), String(error))
                    })
                  }
                : undefined
            }
            onSaveAsTemplate={document ? handleSaveAsTemplate : undefined}
            onGoHome={handleGoHome}
            onCloseDocument={document ? handleCloseDocument : undefined}
            onClonePage={document ? () => copyOpenDocument('clone') : undefined}
            onDuplicate={document ? () => copyOpenDocument('duplicate') : undefined}
            onMoveToTrash={document ? handleMoveToTrash : undefined}
            onOpenTrash={() => dispatch(setTrashOpen(true))}
            onExport={document ? (format) => void handleExport(format) : undefined}
            onPluginExport={document ? (id) => void handlePluginExport(id) : undefined}
            onExportSelection={document ? (format) => void handleExportSelection(format) : undefined}
            onExportStructuredPdf={(kind) => void handleExportStructuredPdf(kind)}
            onShareOpen={document ? () => dispatch(setShareDialogOpen(true)) : undefined}
            hasSelection
          />
          {document ? (
            <>
              <DocumentNavBreadcrumb />
              <div className="editor-header-divider" aria-hidden="true" />
              <DocumentTitleField documentId={document.id} title={document.title} variant="header" />
            </>
          ) : (
            <p className="editor-header-title m-0 truncate text-[13px] font-semibold tracking-[-0.01em] text-[var(--color-foreground)]">
              Scribe
            </p>
          )}
        </div>

        <div className="editor-header-right titlebar-no-drag titlebar-interactive flex shrink-0 flex-nowrap items-center justify-end overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden [&>*]:shrink-0">
          {document && document.vaultLocked && !readingMode && (
            <IconTooltip label={t('vault.doc.unlock')}>
              <Button
                variant="default"
                size="sm"
                className="shrink-0 gap-1.5"
                aria-label={t('vault.doc.unlock')}
                onClick={() => {
                  void (async () => {
                    try {
                      const { unlockPasswordDocument } = await import('@/lib/vault/document-protect')
                      const next = await unlockPasswordDocument(document, t)
                      if (next) toast.success(t('vault.doc.unlockedToast'))
                    } catch (error) {
                      toast.error(t('vault.doc.actionError'), String(error))
                    }
                  })()
                }}
              >
                <Unlock className="h-3.5 w-3.5 shrink-0" />
                <span className="editor-header-label [[data-layout-tier=medium]_&]:hidden [[data-layout-tier=narrow]_&]:hidden [[data-layout-tier=tight]_&]:hidden">
                  {t('vault.doc.unlock')}
                </span>
              </Button>
            </IconTooltip>
          )}
          {document && readingMode && (
            <IconTooltip label={t('readingMode.exitHint')}>
              <Button
                variant="default"
                size="sm"
                className="shrink-0 gap-1.5"
                aria-label={t('readingMode.exitHint')}
                onClick={() => dispatch(setReadingMode(false))}
              >
                <BookOpen className="h-3.5 w-3.5 shrink-0" />
                <span className="editor-header-label [[data-layout-tier=medium]_&]:hidden [[data-layout-tier=narrow]_&]:hidden [[data-layout-tier=tight]_&]:hidden">
                  {t('readingMode.exit')}
                </span>
                <kbd className="editor-focus-exit-kbd">Esc</kbd>
              </Button>
            </IconTooltip>
          )}
          {document && !readingMode && (
            <div className="editor-header-doc-actions">
              <IconTooltip label={t('fileMenu.goHome')}>
                <Button
                  variant="outline"
                  size="sm"
                  className="shrink-0"
                  onClick={handleGoHome}
                  aria-label={t('fileMenu.goHome')}
                >
                  <Home className="h-3.5 w-3.5 shrink-0" />
                  <span className="editor-header-label [[data-layout-tier=medium]_&]:hidden [[data-layout-tier=narrow]_&]:hidden [[data-layout-tier=tight]_&]:hidden">
                    {t('nav.home')}
                  </span>
                </Button>
              </IconTooltip>
              <IconTooltip label={`${t('fileMenu.closeDocument')} (⌘W)`}>
                <Button
                  variant="outline"
                  size="icon"
                  className="shrink-0"
                  onClick={handleCloseDocument}
                  aria-label={t('fileMenu.closeDocument')}
                >
                  <X className="h-3.5 w-3.5 shrink-0" />
                </Button>
              </IconTooltip>
            </div>
          )}
          {document && !readingMode && <EditorDocumentToolsMenu viewMode={viewMode} />}
          {document && !readingMode && <EditorViewModeToggle />}
          <LocaleSelect compact size="sm" />
          {document && <SaveStatus />}
        </div>
      </header>

      {pdfPreviewPayload && (
        <Suspense fallback={<SuspenseFallback fill={false} size="sm" />}>
          <PdfPreviewDialog
            open={pdfPreviewOpen}
            onOpenChange={setPdfPreviewOpen}
            title={pdfPreviewPayload.title}
            html={exportHtml}
            plainText={pdfPreviewPayload.plainText}
            pageSetup={pdfPreviewPayload.pageSetup}
            onExport={() => void handleExport('pdf')}
            onRequestFreshHtml={() => setPdfHtmlGen((n) => n + 1)}
          />
        </Suspense>
      )}

      {document && (
        <ShareDocumentDialog
          open={shareDialogOpen}
          onOpenChange={(open) => dispatch(setShareDialogOpen(open))}
          title={document.title}
          hasFilePath={Boolean(document.filePath)}
          onAction={handleShareAction}
        />
      )}
    </>
  )
}

export function AppHeader() {
  const pathname = useRouterState({ select: (state) => state.location.pathname })
  const focusMode = useAppSelector((state) => state.documents.focusMode)

  if (focusMode) return null
  if (pathname === '/plugins' || pathname.startsWith('/plugins/')) return <PluginsChrome />
  if (pathname.startsWith('/settings')) return <SettingsChrome />
  if (pathname === '/docs' || pathname.startsWith('/docs/')) return <DocsChrome />
  return <EditorChrome />
}
