import { flushSync } from 'react-dom'
import { cacheDocument, isEmptyDocumentContent, peekCachedDocument } from '@/lib/cache/document-cache'
import {
  duplicateDocument,
  fetchDocumentFresh,
  getDocument,
  updateDocument,
  type Document,
} from '@/lib/db/api'
import { prependDocumentSummary } from '@/lib/db/library-sync'
import { ROUTES } from '@/lib/routes'
import { editorRefs } from '@/store/editorRefs'
import { store, type AppDispatch } from '@/store/index'
import {
  setActiveDocument,
  setActiveDocumentId,
  setSaveStatus,
  updateDocuments,
} from '@/store/documentsSlice'

type NavigateFn = (route: ReturnType<typeof ROUTES.document>) => void | Promise<void>

async function loadCloneSource(sourceId: string): Promise<Document | null> {
  try {
    return await fetchDocumentFresh(sourceId)
  } catch {
    return peekCachedDocument(sourceId) ?? (await getDocument(sourceId).catch(() => null))
  }
}

/** Persist the open editor, copy the page, then open the clone with its body. */
export async function duplicateAndOpenDocument(args: {
  sourceId: string
  title: string
  dispatch: AppDispatch
  navigate: NavigateFn
}): Promise<Document> {
  const activeId = store.getState().documents.activeDocumentId
  if (activeId === args.sourceId) {
    await editorRefs.flushAutoSave?.()
  }

  const source = await loadCloneSource(args.sourceId)
  let copy = await duplicateDocument(args.sourceId, args.title)

  // If the clone landed empty while the source still has a body, write the source
  // content onto the copy so opening it does not show a blank page.
  if (
    source &&
    !isEmptyDocumentContent(source.contentJson) &&
    isEmptyDocumentContent(copy.contentJson)
  ) {
    copy = await updateDocument({
      id: copy.id,
      title: copy.title,
      contentJson: source.contentJson,
    })
  }

  copy = cacheDocument(copy)

  flushSync(() => {
    args.dispatch(updateDocuments((prev) => prependDocumentSummary(prev, copy)))
    args.dispatch(setActiveDocumentId(copy.id))
    args.dispatch(setActiveDocument(copy))
    args.dispatch(setSaveStatus('saved'))
  })
  await args.navigate(ROUTES.document(copy.id))
  return copy
}
