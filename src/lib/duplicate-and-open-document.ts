import { flushSync } from 'react-dom'
import { duplicateDocument, type Document } from '@/lib/db/api'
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

  const copy = await duplicateDocument(args.sourceId, args.title)

  flushSync(() => {
    args.dispatch(updateDocuments((prev) => prependDocumentSummary(prev, copy)))
    args.dispatch(setActiveDocumentId(copy.id))
    args.dispatch(setActiveDocument(copy))
    args.dispatch(setSaveStatus('saved'))
  })
  await args.navigate(ROUTES.document(copy.id))
  return copy
}
