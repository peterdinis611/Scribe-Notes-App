import { useMemo, useState, useSyncExternalStore } from 'react'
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
import { toast } from '@/lib/toast'
import { editorRefs } from '@/store/editorRefs'
import { useAppSelector } from '@/store/hooks'

const TARGETS = ['png', 'jpg', 'webp', 'gif', 'bmp'] as const
const EMPTY_PATHS: string[] = []

function fileLabel(path: string): string {
  return path.split(/[/\\]/).pop() || path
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
  const [target, setTarget] = useState<(typeof TARGETS)[number]>('png')
  const [outputDir, setOutputDir] = useState<string | null>(null)
  const [insertIntoPage, setInsertIntoPage] = useState(false)
  const [busy, setBusy] = useState(false)

  const canConvert = paths.length > 0 && Boolean(outputDir) && !busy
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
    if (folder) setOutputDir(folder)
  }

  async function runConvert() {
    if (!outputDir || paths.length === 0) return
    setBusy(true)
    try {
      const result = await convertImageFiles(paths, target, outputDir)
      if (result.failed.length > 0) {
        toast.error(
          t('imageConvert.partial', { count: result.failed.length }),
          result.failed.map((item) => item.error).join('\n'),
        )
      }
      toast.success(t('imageConvert.done', { count: result.converted.length, format: target.toUpperCase() }))

      if (insertIntoPage && documentId && result.converted.length > 0) {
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

            <div className="image-convert-folder">
              <Button type="button" variant="outline" size="sm" onClick={() => void pickFolder()}>
                <FolderOpen className="h-3.5 w-3.5" />
                {t('imageConvert.pickFolder')}
              </Button>
              <em>{outputDir ? fileLabel(outputDir) : t('imageConvert.folderHint')}</em>
            </div>

            {pageReady ? (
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
