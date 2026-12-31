import { peekCachedDocument } from '@/lib/cache/document-cache'
import {
  fetchDocumentFresh,
  restoreDocumentsBatch,
  trashDocumentsBatch,
  type DocumentSummary,
} from '@/lib/db/api'
import { documentToSummary } from '@/lib/db/library-sync'
import { ROUTES } from '@/lib/routes'
import { toast } from '@/lib/toast'
import { editorRefs } from '@/store/editorRefs'
import type { AppDispatch } from '@/store/index'
import {
  setActiveDocument,
  setActiveDocumentId,
  setSecondaryDocumentId,
  updateDocuments,
} from '@/store/documentsSlice'

type TranslateFn = (key: string, options?: Record<string, unknown>) => string

type NavigateFn = (route: ReturnType<typeof ROUTES.home> | ReturnType<typeof ROUTES.document>) => void | Promise<void>

/** True when the id is still present in the open (non-trashed) library list. */
export function isOpenLibraryDocumentId(
  documents: DocumentSummary[],
  id: string | null | undefined,
): boolean {
  if (!id) return false
  return documents.some((doc) => doc.id === id && doc.deletedAt == null)
}

/**
 * Optimistically remove documents from the library UI and retarget the active editor.
 * Prefer the next open tab when trashing the active document.
 */
export function removeDocumentsFromLibraryUi(args: {
  ids: string[]
  documents: DocumentSummary[]
  activeId: string | null
  openDocumentIds: string[]
  secondaryDocumentId?: string | null
  dispatch: AppDispatch
  navigate: NavigateFn
}): DocumentSummary[] {
  const idSet = new Set(args.ids)
  const removed = args.documents.filter((doc) => idSet.has(doc.id))
  if (removed.length === 0) return []

  args.dispatch(updateDocuments((prev) => prev.filter((doc) => !idSet.has(doc.id))))

  if (args.secondaryDocumentId && idSet.has(args.secondaryDocumentId)) {
    args.dispatch(setSecondaryDocumentId(null))
  }

  if (!args.activeId || !idSet.has(args.activeId)) {
    return removed
  }

  const nextFromTabs =
    args.openDocumentIds.find((id) => id !== args.activeId && !idSet.has(id)) ?? null
  const nextId =
    nextFromTabs ??
    args.documents.find((doc) => !idSet.has(doc.id) && doc.deletedAt == null)?.id ??
    null

  args.dispatch(setActiveDocumentId(nextId))
  if (!nextId) {
    args.dispatch(setActiveDocument(null))
    void args.navigate(ROUTES.home())
  } else {
    const cached = peekCachedDocument(nextId)
    if (cached) args.dispatch(setActiveDocument(cached))
    void args.navigate(ROUTES.document(nextId))
  }

  return removed
}

export async function trashDocuments(args: {
  ids: string[]
  documents: DocumentSummary[]
  activeId: string | null
  openDocumentIds: string[]
  secondaryDocumentId?: string | null
  dispatch: AppDispatch
  navigate: NavigateFn
}): Promise<DocumentSummary[]> {
  const removed = removeDocumentsFromLibraryUi(args)
  if (removed.length === 0) return []

  try {
    await trashDocumentsBatch(removed.map((doc) => doc.id))
    return removed
  } catch (error) {
    args.dispatch(updateDocuments((prev) => [...prev, ...removed]))
    const restoredActive = removed.find((doc) => doc.id === args.activeId)
    if (restoredActive) {
      args.dispatch(setActiveDocumentId(restoredActive.id))
      const cached = peekCachedDocument(restoredActive.id)
      if (cached) args.dispatch(setActiveDocument(cached))
      void args.navigate(ROUTES.document(restoredActive.id))
    }
    throw error
  }
}

/** Move one page to trash, then offer undo. Permanent delete stays in the trash dialog. */
export async function trashDocumentWithUndo(args: {
  id: string
  documents: DocumentSummary[]
  activeId: string | null
  openDocumentIds: string[]
  secondaryDocumentId?: string | null
  dispatch: AppDispatch
  navigate: NavigateFn
  t: TranslateFn
}): Promise<boolean> {
  const source = args.documents.find((doc) => doc.id === args.id)
  if (!source) return false

  if (args.activeId === args.id) {
    await editorRefs.flushAutoSave?.()
  }

  try {
    const removed = await trashDocuments({
      ids: [args.id],
      documents: args.documents,
      activeId: args.activeId,
      openDocumentIds: args.openDocumentIds,
      secondaryDocumentId: args.secondaryDocumentId,
      dispatch: args.dispatch,
      navigate: args.navigate,
    })
    toast.success(
      args.t('toasts.documentTrashed'),
      source.title.trim() || args.t('common.untitled'),
      {
        action: {
          label: args.t('common.undo'),
          onClick: () => {
            void restoreTrashedDocuments({
              documents: removed,
              dispatch: args.dispatch,
              navigate: args.navigate,
              reopenId: args.id,
            }).catch((error) => toast.error(args.t('toasts.undoTrashError'), String(error)))
          },
        },
      },
    )
    return removed.length > 0
  } catch (error) {
    toast.error(args.t('toasts.trashError'), String(error))
    return false
  }
}

/** Restore soft-deleted documents back into the library (undo trash). */
export async function restoreTrashedDocuments(args: {
  documents: DocumentSummary[]
  dispatch: AppDispatch
  navigate?: NavigateFn
  reopenId?: string | null
}): Promise<void> {
  for (const item of args.documents) {
    const optimistic = { ...item, deletedAt: null }
    args.dispatch(
      updateDocuments((prev) => [optimistic, ...prev.filter((doc) => doc.id !== item.id)]),
    )
  }

  await restoreDocumentsBatch(args.documents.map((item) => item.id))

  for (const item of args.documents) {
    const optimistic = { ...item, deletedAt: null }
    const fresh = await fetchDocumentFresh(item.id)
    args.dispatch(
      updateDocuments((prev) => {
        const summary = documentToSummary(fresh, optimistic)
        return [summary, ...prev.filter((doc) => doc.id !== item.id)]
      }),
    )
  }

  const reopenId = args.reopenId ?? args.documents[0]?.id ?? null
  if (reopenId && args.navigate) {
    args.dispatch(setActiveDocumentId(reopenId))
    const cached = peekCachedDocument(reopenId)
    if (cached) args.dispatch(setActiveDocument(cached))
    void args.navigate(ROUTES.document(reopenId))
  }
}
