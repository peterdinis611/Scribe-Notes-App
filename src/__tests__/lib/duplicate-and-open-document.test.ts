import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Document } from '@/lib/db/api'
import { store } from '@/store/index'
import { editorRefs } from '@/store/editorRefs'
import { setActiveDocumentId } from '@/store/documentsSlice'

vi.mock('@/lib/db/api', () => ({
  duplicateDocument: vi.fn(),
  fetchDocumentFresh: vi.fn(),
  getDocument: vi.fn(),
  updateDocument: vi.fn(),
}))

vi.mock('@/lib/cache/document-cache', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/cache/document-cache')>()
  return {
    ...actual,
    cacheDocument: (doc: Document) => doc,
  }
})

import { duplicateDocument, fetchDocumentFresh, updateDocument } from '@/lib/db/api'
import { duplicateAndOpenDocument } from '@/lib/duplicate-and-open-document'

const filledBody = JSON.stringify({
  type: 'doc',
  content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hello clone' }] }],
})
const emptyBody = JSON.stringify({
  type: 'doc',
  content: [{ type: 'paragraph' }],
})

function makeDocument(overrides: Partial<Document> = {}): Document {
  return {
    id: 'src-1',
    title: 'Notes',
    contentJson: filledBody,
    folderId: null,
    filePath: null,
    createdAt: 1,
    updatedAt: 1,
    tags: [],
    ...overrides,
  }
}

describe('duplicateAndOpenDocument', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    editorRefs.flushAutoSave = null
    store.dispatch(setActiveDocumentId(null))
  })

  it('opens the cloned page with the source body', async () => {
    const source = makeDocument()
    const copy = makeDocument({ id: 'copy-1', title: 'Notes (kópia)', contentJson: filledBody })
    vi.mocked(fetchDocumentFresh).mockResolvedValue(source)
    vi.mocked(duplicateDocument).mockResolvedValue(copy)

    const navigate = vi.fn()
    const result = await duplicateAndOpenDocument({
      sourceId: source.id,
      title: copy.title,
      dispatch: store.dispatch,
      navigate,
    })

    expect(updateDocument).not.toHaveBeenCalled()
    expect(result.contentJson).toBe(filledBody)
    expect(store.getState().documents.activeDocumentId).toBe('copy-1')
    expect(store.getState().documents.activeDocument?.contentJson).toBe(filledBody)
    expect(navigate).toHaveBeenCalledOnce()
  })

  it('rewrites a blank clone when the source page still has content', async () => {
    const source = makeDocument()
    const blankCopy = makeDocument({
      id: 'copy-2',
      title: 'Notes (kópia)',
      contentJson: emptyBody,
    })
    const repaired = { ...blankCopy, contentJson: filledBody }
    vi.mocked(fetchDocumentFresh).mockResolvedValue(source)
    vi.mocked(duplicateDocument).mockResolvedValue(blankCopy)
    vi.mocked(updateDocument).mockResolvedValue(repaired)

    const result = await duplicateAndOpenDocument({
      sourceId: source.id,
      title: blankCopy.title,
      dispatch: store.dispatch,
      navigate: vi.fn(),
    })

    expect(updateDocument).toHaveBeenCalledWith({
      id: 'copy-2',
      title: 'Notes (kópia)',
      contentJson: filledBody,
    })
    expect(result.contentJson).toBe(filledBody)
    expect(store.getState().documents.activeDocument?.contentJson).toBe(filledBody)
  })

  it('flushes the open editor before copying the active page', async () => {
    const flush = vi.fn().mockResolvedValue(true)
    editorRefs.flushAutoSave = flush
    store.dispatch(setActiveDocumentId('src-1'))

    const source = makeDocument()
    vi.mocked(fetchDocumentFresh).mockResolvedValue(source)
    vi.mocked(duplicateDocument).mockResolvedValue(
      makeDocument({ id: 'copy-3', title: 'Notes (kópia)' }),
    )

    await duplicateAndOpenDocument({
      sourceId: 'src-1',
      title: 'Notes (kópia)',
      dispatch: store.dispatch,
      navigate: vi.fn(),
    })

    expect(flush).toHaveBeenCalledOnce()
    expect(fetchDocumentFresh).toHaveBeenCalledWith('src-1')
  })
})
