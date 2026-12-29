import { useEffect, useMemo, useState, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { FolderOpen, ImagePlus, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  convertImageFiles,
  pickAndGrantPath,
  pickDocumentImagePaths,
  saveDocumentImageFromPath,
} from '@/lib/db/api'
import { insertDocumentImagesFromPaths } from '@/lib/editor/image-utils'
import {
  addImageConvertPaths,
  closeImageConvertDialog,
  getImageConvertDialogState,
  setImageConvertPaths,
  subscribeImageConvertDialog,
} from '@/lib/image-convert-dialog'
import { kvGet, kvSet } from '@/lib/storage/kv'
import { toast } from '@/lib/toast'
import { editorRefs } from '@/store/editorRefs'
import { useAppSelector } from '@/store/hooks'

const TARGETS = ['png', 'jpg', 'webp', 'gif', 'bmp'] as const
const MAX_EDGES = [0, 1280, 2048, 4096] as const
const EMPTY_PATHS: string[] = []
const LAST_DIR_KEY = 'scribe-image-convert-dir'
const LAST_TARGET_KEY = 'scribe-image-convert-target'
const LAST_QUALITY_KEY = 'scribe-image-convert-quality'
const LAST_EDGE_KEY = 'scribe-image-convert-max-edge'

function fileLabel(path: string): string {
  return path.split(/[/\\]/).pop() || path
}

function replaceImageSrc(from: string, to: string) {
  const editor = editorRefs.editor
  if (!editor || editor.isDestroyed) return false
  let replaced = false
  const { state } = editor
  let tr = state.tr
  state.doc.descendants((node, pos) => {
    if (node.type.name !== 'image') return
    if ((node.attrs.src as string) !== from) return
    tr = tr.setNodeMarkup(pos, undefined, { ...node.attrs, src: to })
    replaced = true
  })
  if (replaced) editor.view.dispatch(tr)
  return replaced
}

export function ImageConvertDialogHost() {
  const { t } = useTranslation()
  const documentId = useAppSelector((state) => state.documents.activeDocumentId)
  const dialog = useSyncExternalStore(
    subscribeImageConvertDialog,
    getImageConvertDialogState,
    getImageConvertDialogState,
  )
  const paths = dialog.open ? dialog.paths : EMPTY_PATHS
  const replaceSrc = dialog.open ? dialog.replaceSrc : null
  const [target, setTarget] = useState<(typeof TARGETS)[number]>('png')
  const [outputDir, setOutputDir] = useState<string | null>(null)
  const [insertIntoPage, setInsertIntoPage] = useState(false)
  const [replaceInNote, setReplaceInNote] = useState(false)
  const [jpegQuality, setJpegQuality] = useState(82)
  const [maxEdge, setMaxEdge] = useState<(typeof MAX_EDGES)[number]>(0)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!dialog.open) return
    const storedTarget = kvGet(LAST_TARGET_KEY)
    if (storedTarget && TARGETS.includes(storedTarget as (typeof TARGETS)[number])) {
      setTarget(storedTarget as (typeof TARGETS)[number])
    }
    const storedDir = kvGet(LAST_DIR_KEY)
    if (storedDir) setOutputDir(storedDir)
    const storedQuality = Number(kvGet(LAST_QUALITY_KEY) ?? '82')
    if (Number.isFinite(storedQuality)) setJpegQuality(Math.min(95, Math.max(40, storedQuality)))
    const storedEdge = Number(kvGet(LAST_EDGE_KEY) ?? '0')
    if (MAX_EDGES.includes(storedEdge as (typeof MAX_EDGES)[number])) {
      setMaxEdge(storedEdge as (typeof MAX_EDGES)[number])
    }
    setReplaceInNote(Boolean(dialog.replaceSrc) && Boolean(documentId))
    setInsertIntoPage(false)
  }, [dialog, documentId])

  const canConvert = paths.length > 0 && !busy
  const pageReady = Boolean(documentId)

  const summary = useMemo(
    () => t('imageConvert.selected', { count: paths.length }),
    [paths.length, t],
  )

  async function pickSources() {
    const picked = await pickDocumentImagePaths({ multiple: true, media: false })
    if (picked?.length) addImageConvertPaths(picked)
  }

  async function pickFolder() {
    const folder = await pickAndGrantPath({
      title: t('imageConvert.pickFolderTitle'),
      directory: true,
    })
    if (folder) {
      setOutputDir(folder)
      kvSet(LAST_DIR_KEY, folder)
    }
  }

  async function runConvert() {
    if (paths.length === 0) return
    setBusy(true)
    try {
      kvSet(LAST_TARGET_KEY, target)
      kvSet(LAST_QUALITY_KEY, String(jpegQuality))
      kvSet(LAST_EDGE_KEY, String(maxEdge))
      const result = await convertImageFiles(paths, target, outputDir ?? '', {
        jpegQuality,
        maxEdge,
      })
      if (result.failed.length > 0) {
        toast.error(
          t('imageConvert.partial', { count: result.failed.length }),
          result.failed.map((item) => item.error).join('\n'),
        )
      }
      toast.success(t('imageConvert.done', { count: result.converted.length, format: target.toUpperCase() }))

      if (replaceInNote && replaceSrc && documentId && result.converted[0]) {
        const saved = await saveDocumentImageFromPath(documentId, result.converted[0].outputPath)
        if (!replaceImageSrc(replaceSrc, saved)) {
          toast.error(t('imageConvert.replaceMissed'))
        }
      } else if (insertIntoPage && documentId && result.converted.length > 0) {
        const editor = editorRefs.editor
        const saved: string[] = []
        for (const file of result.converted) {
          saved.push(await saveDocumentImageFromPath(documentId, file.outputPath))
        }
        if (editor && !editor.isDestroyed) {
          await insertDocumentImagesFromPaths(editor, documentId, saved)
        }
      }
      closeImageConvertDialog()
    } catch (error) {
      toast.error(t('imageConvert.error'), String(error))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog
      open={dialog.open}
      onOpenChange={(open) => {
        if (!open) closeImageConvertDialog()
      }}
    >
      {dialog.open ? (
        <DialogContent className="image-convert-dialog max-w-xl" showClose>
          <DialogHeader>
            <p className="image-convert-kicker">{t('imageConvert.kicker')}</p>
            <DialogTitle className="image-convert-title">{t('imageConvert.title')}</DialogTitle>
            <DialogDescription>{t('imageConvert.body')}</DialogDescription>
          </DialogHeader>

          <div className="image-convert-sheet">
            <div className="image-convert-toolbar">
              <Button type="button" variant="outline" size="sm" onClick={() => void pickSources()}>
                <ImagePlus className="h-3.5 w-3.5" />
                {t('imageConvert.addImages')}
              </Button>
              <span>{summary}</span>
            </div>

            {paths.length === 0 ? (
              <p className="image-convert-empty">{t('imageConvert.empty')}</p>
            ) : (
              <ul className="image-convert-list">
                {paths.map((path) => (
                  <li key={path}>
                    <strong>{fileLabel(path)}</strong>
                    <button
                      type="button"
                      className="image-convert-remove"
                      onClick={() => {
                        setImageConvertPaths(paths.filter((item) => item !== path))
                      }}
                      aria-label={t('imageConvert.remove')}
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            )}

            <fieldset className="image-convert-targets">
              <legend>{t('imageConvert.target')}</legend>
              <div>
                {TARGETS.map((format) => (
                  <button
                    key={format}
                    type="button"
                    className={format === target ? 'is-active' : undefined}
                    onClick={() => setTarget(format)}
                  >
                    {format.toUpperCase()}
                  </button>
                ))}
              </div>
            </fieldset>

            <label className="image-convert-slider">
              <span>
                {t('imageConvert.quality')}
                <em>{jpegQuality}</em>
              </span>
              <input
                type="range"
                min={40}
                max={95}
                step={1}
                value={jpegQuality}
                disabled={target !== 'jpg'}
                onChange={(event) => setJpegQuality(Number(event.target.value))}
              />
            </label>

            <fieldset className="image-convert-targets">
              <legend>{t('imageConvert.maxEdge')}</legend>
              <div>
                {MAX_EDGES.map((edge) => (
                  <button
                    key={edge}
                    type="button"
                    className={edge === maxEdge ? 'is-active' : undefined}
                    onClick={() => setMaxEdge(edge)}
                  >
                    {edge === 0 ? t('imageConvert.maxEdgeOriginal') : `${edge}px`}
                  </button>
                ))}
              </div>
            </fieldset>

            <div className="image-convert-folder">
              <Button type="button" variant="outline" size="sm" onClick={() => void pickFolder()}>
                <FolderOpen className="h-3.5 w-3.5" />
                {t('imageConvert.pickFolder')}
              </Button>
              <em>{outputDir ? fileLabel(outputDir) : t('imageConvert.folderDefault')}</em>
            </div>

            {pageReady && replaceSrc ? (
              <label className="image-convert-insert">
                <input
                  type="checkbox"
                  checked={replaceInNote}
                  onChange={(event) => setReplaceInNote(event.target.checked)}
                />
                {t('imageConvert.replaceInNote')}
              </label>
            ) : null}

            {pageReady && !replaceSrc ? (
              <label className="image-convert-insert">
                <input
                  type="checkbox"
                  checked={insertIntoPage}
                  onChange={(event) => setInsertIntoPage(event.target.checked)}
                />
                {t('imageConvert.insertIntoPage')}
              </label>
            ) : null}
          </div>

          <DialogFooter>
            <Button variant="ghost" onClick={() => closeImageConvertDialog()}>
              {t('common.cancel')}
            </Button>
            <Button disabled={!canConvert} onClick={() => void runConvert()}>
              {busy ? t('imageConvert.converting') : t('imageConvert.convert')}
            </Button>
          </DialogFooter>
        </DialogContent>
      ) : null}
    </Dialog>
  )
}
