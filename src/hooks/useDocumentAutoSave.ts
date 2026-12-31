import { useCallback, useEffect, useRef } from 'react'
import type { Editor } from '@tiptap/react'
import {
  cacheDocument,
  hashContent,
  isEmptyDocumentContent,
  peekCachedDocument,
} from '@/lib/cache/document-cache'
import { flushPendingWrites, updateDocument } from '@/lib/db/api'
import { applyDiskPersistResult } from '@/lib/disk-sync'
import { useDebouncer } from '@/lib/pacer'
import { toast } from '@/lib/toast'
import { extractTitleFromContent } from '@/lib/utils'
import { store } from '@/store/index'
import { useAppDispatch } from '@/store/hooks'
import {
  clearDocumentDirty,
  markDocumentDirty,
  setActiveDocument,
  setSaveStatus,
  updateDocuments,
} from '@/store/documentsSlice'
import { setEditorContent } from '@/lib/editor/view-ready'
import i18n from '@/i18n'
import { editorRefs } from '@/store/editorRefs'
import type { Document } from '@/lib/db/api'
import { isOpenLibraryDocumentId } from '@/lib/trash-document'
import { createLogger } from '@/lib/debug'

const saveLog = createLogger('save')

const AUTO_SAVE_DELAY_MS = 600

type UseDocumentAutoSaveOptions = {
  editor: Editor | null
  activeId: string | null
  viewMode: 'rich' | 'markdown'
  markdownDraftRef: React.MutableRefObject<string>
  manualTitleIdsRef: React.MutableRefObject<Set<string>>
  activeDocumentRef: React.MutableRefObject<Document | null>
}

export function useDocumentAutoSave({
  editor,
  activeId,
  viewMode,
  markdownDraftRef,
  manualTitleIdsRef,
  activeDocumentRef,
}: UseDocumentAutoSaveOptions) {
  const dispatch = useAppDispatch()
  const latestDocIdRef = useRef<string | null>(null)
  const previousDocIdRef = useRef<string | null>(null)
  const editorContentHashRef = useRef<string | null>(null)
  const lastPersistedHashRef = useRef<string | null>(null)
  const saveInFlightRef = useRef<Promise<boolean> | null>(null)

  latestDocIdRef.current = activeId

  const getContentJson = useCallback(() => {
    if (!editor) return null

    if (viewMode === 'markdown') {
      setEditorContent(editor, markdownDraftRef.current, {
        contentType: 'markdown',
        emitUpdate: false,
      })
    }

    return JSON.stringify(editor.getJSON())
  }, [editor, markdownDraftRef, viewMode])

  const persistContent = useCallback(
    async (docId: string, contentJson: string): Promise<boolean> => {
      // Don't resurrect trashed docs via the flush-on-switch race.
      if (!isOpenLibraryDocumentId(store.getState().documents.documents, docId)) {
        return false
      }

      const contentHash = hashContent(contentJson)
      if (contentHash === lastPersistedHashRef.current) return true

      // TipTap can mount empty (immediatelyRender: false) before the cloned body
      // is applied. Never persist that blank editor over a page that still has content.
      if (lastPersistedHashRef.current == null) {
        const cached = peekCachedDocument(docId)
        if (
          cached &&
          !isEmptyDocumentContent(cached.contentJson) &&
          isEmptyDocumentContent(contentJson)
        ) {
          return true
        }
      }

      const title = manualTitleIdsRef.current.has(docId)
        ? activeDocumentRef.current?.title ?? extractTitleFromContent(contentJson)
        : extractTitleFromContent(contentJson)

      const started = performance.now()
      try {
        dispatch(setSaveStatus('saving'))
        saveLog.debug('persist:start', { docId, bytes: contentJson.length })
        const updated = cacheDocument(
          await updateDocument({
            id: docId,
            title,
            contentJson,
          }),
        )

        if (!isOpenLibraryDocumentId(store.getState().documents.documents, docId)) {
          return false
        }

        if (latestDocIdRef.current === docId) {
          lastPersistedHashRef.current = contentHash
          editorContentHashRef.current = contentHash
          dispatch(setActiveDocument(updated))
          dispatch(setSaveStatus('saved'))
        }

        dispatch(
          updateDocuments((prev) =>
            prev.map((item) =>
              item.id === updated.id
                ? {
                    ...item,
                    title: updated.title,
                    filePath: updated.filePath,
                    updatedAt: updated.updatedAt,
                  }
                : item,
            ),
          ),
        )
        dispatch(clearDocumentDirty(docId))

        const { scheduleNlpDocumentIndex } = await import('@/lib/nlp/auto-index')
        scheduleNlpDocumentIndex(docId)
        const { scheduleAgentAutoBrief } = await import('@/lib/library/agent-autorun')
        scheduleAgentAutoBrief(docId)

        saveLog.info('persist:ok', {
          docId,
          title: updated.title,
          ms: Number((performance.now() - started).toFixed(1)),
        })
        return true
      } catch (error) {
        saveLog.error('persist:fail', {
          docId,
          ms: Number((performance.now() - started).toFixed(1)),
          error: error instanceof Error ? error.message : String(error),
        })
        if (latestDocIdRef.current === docId) {
          dispatch(setSaveStatus('error'))
          toast.error(i18n.t('toasts.saveError'))
        }
        return false
      }
    },
    [activeDocumentRef, dispatch, manualTitleIdsRef],
  )

  const saveNow = useCallback(
    async (docId: string): Promise<boolean> => {
      if (!editor) return false

      const contentJson = getContentJson()
      if (!contentJson) return false

      const run = persistContent(docId, contentJson)
      saveInFlightRef.current = run
      const ok = await run
      if (saveInFlightRef.current === run) {
        saveInFlightRef.current = null
      }
      return ok
    },
    [editor, getContentJson, persistContent],
  )

  const saveDebouncer = useDebouncer(
    (docId: string) => {
      void saveNow(docId)
    },
    {
      wait: AUTO_SAVE_DELAY_MS,
      // Flush pending edits on unmount instead of dropping them.
      onUnmount: (debouncer) => debouncer.flush(),
    },
  )

  const flushSave = useCallback(async () => {
    if (!activeId || !editor) return false

    saveDebouncer.flush()
    await saveInFlightRef.current
    const ok = await saveNow(activeId)
    try {
      const result = await flushPendingWrites(activeId)
      applyDiskPersistResult(dispatch, result)
    } catch {
      // Disk flush failures should not roll back the in-app save.
    }
    return ok
  }, [activeId, dispatch, editor, saveDebouncer, saveNow])

  const markDirty = useCallback(() => {
    if (activeId) dispatch(markDocumentDirty(activeId))
    dispatch(setSaveStatus('dirty'))
  }, [activeId, dispatch])

  const queueSave = useCallback(
    (docId: string) => {
      if (!editor) return

      const contentJson = getContentJson()
      if (!contentJson) return

      const contentHash = hashContent(contentJson)
      if (contentHash === lastPersistedHashRef.current) return

      editorContentHashRef.current = contentHash
      markDirty()
      saveDebouncer.maybeExecute(docId)
    },
    [editor, getContentJson, markDirty, saveDebouncer],
  )

  useEffect(() => {
    editorRefs.flushAutoSave = flushSave
    return () => {
      editorRefs.flushAutoSave = null
    }
  }, [flushSave])

  useEffect(() => {
    const previousId = previousDocIdRef.current
    previousDocIdRef.current = activeId

    if (previousId && previousId !== activeId) {
      saveDebouncer.cancel()
      void (async () => {
        await saveInFlightRef.current
        await saveNow(previousId)
        try {
          const result = await flushPendingWrites(previousId)
          applyDiskPersistResult(dispatch, result)
        } catch {
          // Ignore disk flush transport errors when switching documents.
        }
      })()
    }
  }, [activeId, dispatch, saveDebouncer, saveNow])

  useEffect(() => {
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        void flushSave()
      }
    }

    document.addEventListener('visibilitychange', onVisibilityChange)

    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange)
      void flushSave()
    }
  }, [flushSave])

  return {
    queueSave,
    flushSave,
    editorContentHashRef,
    lastPersistedHashRef,
    markDirty,
  }
}
