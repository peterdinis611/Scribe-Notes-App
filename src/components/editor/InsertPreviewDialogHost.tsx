import { useMemo, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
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
  getInsertPreviewDialogState,
  resolveInsertPreviewDialog,
  subscribeInsertPreviewDialog,
} from '@/lib/insert-preview-dialog'
import type { ConvertedTextFile } from '@/lib/db/ipc/transfer'

const EMPTY_FILES: ConvertedTextFile[] = []

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`
  return `${bytes} B`
}

export function InsertPreviewDialogHost() {
  const { t } = useTranslation()
  const dialog = useSyncExternalStore(
    subscribeInsertPreviewDialog,
    getInsertPreviewDialogState,
    getInsertPreviewDialogState,
  )
  const files = dialog.open ? dialog.files : EMPTY_FILES
  const warnings = useMemo(
    () => files.map((file) => file.warning).filter((item): item is string => Boolean(item)),
    [files],
  )

  return (
    <Dialog
      open={dialog.open}
      onOpenChange={(open) => {
        if (!open) resolveInsertPreviewDialog(false)
      }}
    >
      {dialog.open ? (
        <DialogContent className="insert-preview-dialog max-w-xl" showClose>
          <DialogHeader>
            <p className="insert-preview-kicker">{t('fileDrop.previewKicker')}</p>
            <DialogTitle className="insert-preview-title">
              {t('fileDrop.previewTitle', { count: files.length })}
            </DialogTitle>
            <DialogDescription>{t('fileDrop.previewBody')}</DialogDescription>
          </DialogHeader>

          <div className="insert-preview-sheet">
            {files.map((file) => (
              <article key={file.path} className="insert-preview-file">
                <header>
                  <span className="insert-preview-stamp">{file.format}</span>
                  <strong>{file.fileName}</strong>
                  <em>{formatBytes(file.byteSize ?? 0)}</em>
                </header>
                {file.warning ? <p className="insert-preview-warning">{file.warning}</p> : null}
                <pre>{file.preview?.trim() || t('fileDrop.previewEmpty')}</pre>
              </article>
            ))}
          </div>

          {warnings.length > 0 ? (
            <p className="insert-preview-footnote">{t('fileDrop.previewWarnings')}</p>
          ) : null}

          <DialogFooter>
            <Button variant="ghost" onClick={() => resolveInsertPreviewDialog(false)}>
              {t('common.cancel')}
            </Button>
            <Button onClick={() => resolveInsertPreviewDialog(true)}>
              {t('fileDrop.previewInsert')}
            </Button>
          </DialogFooter>
        </DialogContent>
      ) : null}
    </Dialog>
  )
}
