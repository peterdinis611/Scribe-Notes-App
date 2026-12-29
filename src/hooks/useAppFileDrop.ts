import { useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  filterImportableDocumentPaths,
  importDocumentsFromPathsOrFolders,
  toastImportDocumentsResult,
} from '@/lib/import-document'
import { expandDroppedImagePaths, type Document } from '@/lib/db/api'
import { isImagePath } from '@/lib/editor/image-utils'
import { filterInsertableTextPaths } from '@/lib/editor/insert-text-file'
import { isTauriRuntime } from '@/lib/tauri'

export type AppFileDropHandlers = {
  onImported: (docs: Document[]) => void | Promise<void>
  onInsertImages?: (paths: string[]) => void | Promise<void>
  onInsertTextFiles?: (paths: string[]) => void | Promise<void>
  t: (key: string, options?: Record<string, unknown>) => string
  toastSuccess: (title: string, detail?: string) => void
  toastError: (title: string, detail?: string) => void
  toastInfo: (title: string, detail?: string) => void
}

function droppedLooksLikeImages(paths: string[]): boolean {
  return paths.some((path) => isImagePath(path) || !/\.[a-z0-9]+$/i.test(path.split(/[/\\]/).pop() ?? ''))
}

/**
 * Native window file drag-and-drop (Tauri). Accepts files and folders
 * (folders expand to every supported document underneath). Photos and
 * photo folders are inserted into the open page.
 */
export function useAppFileDrop(handlers: AppFileDropHandlers) {
  const [active, setActive] = useState(false)
  const [busy, setBusy] = useState(false)
  const [hoverCount, setHoverCount] = useState(0)
  const handlersRef = useRef(handlers)
  handlersRef.current = handlers
  const enterPathsRef = useRef<string[]>([])
  const busyRef = useRef(false)

  useEffect(() => {
    if (!isTauriRuntime()) return

    let disposed = false
    let unlisten: (() => void) | undefined

    try {
      void getCurrentWindow()
        .onDragDropEvent((event) => {
          if (disposed) return
          const { payload } = event

          if (payload.type === 'enter') {
            enterPathsRef.current = payload.paths
            const importable = filterImportableDocumentPaths(payload.paths)
            const imageLike = droppedLooksLikeImages(payload.paths)
            setHoverCount(
              importable.length > 0
                ? importable.length
                : imageLike
                  ? payload.paths.length
                  : payload.paths.length,
            )
            setActive(importable.length > 0 || payload.paths.length > 0)
            return
          }

          if (payload.type === 'over') {
            setActive(true)
            return
          }

          if (payload.type === 'leave') {
            enterPathsRef.current = []
            setActive(false)
            setHoverCount(0)
            return
          }

          if (payload.type !== 'drop') return

          const paths = payload.paths.length > 0 ? payload.paths : enterPathsRef.current
          enterPathsRef.current = []
          setActive(false)
          setHoverCount(0)

          if (busyRef.current) {
            handlersRef.current.toastInfo(handlersRef.current.t('fileDrop.busy'))
            return
          }

          if (paths.length === 0) {
            handlersRef.current.toastError(
              handlersRef.current.t('fileDrop.unsupportedTitle'),
              handlersRef.current.t('fileDrop.unsupportedBody'),
            )
            return
          }

          busyRef.current = true
          setBusy(true)

          void (async () => {
            const h = handlersRef.current
            try {
              let imagePaths: string[] = []
              try {
                imagePaths = await expandDroppedImagePaths(paths)
              } catch {
                imagePaths = paths.filter(isImagePath)
              }

              if (imagePaths.length > 0 && h.onInsertImages) {
                await h.onInsertImages(imagePaths)
              }

              const textPaths = filterInsertableTextPaths(paths)
              if (textPaths.length > 0 && h.onInsertTextFiles) {
                await h.onInsertTextFiles(textPaths)
              }

              const inserted = new Set([...imagePaths, ...(h.onInsertTextFiles ? textPaths : [])])
              const remaining = paths.filter((path) => !inserted.has(path))
              const result = await importDocumentsFromPathsOrFolders(remaining)
              if (
                imagePaths.length === 0 &&
                textPaths.length === 0 &&
                result.imported.length === 0 &&
                result.failed.length === 0
              ) {
                h.toastError(
                  h.t('fileDrop.unsupportedTitle'),
                  h.t('fileDrop.unsupportedBody'),
                )
                return
              }
              if (result.imported.length > 0) {
                await h.onImported(result.imported)
              }
              if (result.imported.length > 0 || result.failed.length > 0) {
                toastImportDocumentsResult(result, h.t)
              }
            } catch (error) {
              h.toastError(h.t('fileDrop.error'), String(error))
            } finally {
              busyRef.current = false
              setBusy(false)
            }
          })()
        })
        .then((fn) => {
          if (disposed) fn()
          else unlisten = fn
        })
        .catch(() => {
          // Permissions / drag-drop unavailable.
        })
    } catch {
      // getCurrentWindow() throws sync when `__TAURI_INTERNALS__` is missing.
    }

    return () => {
      disposed = true
      unlisten?.()
    }
  }, [])

  return { active, busy, hoverCount }
}
