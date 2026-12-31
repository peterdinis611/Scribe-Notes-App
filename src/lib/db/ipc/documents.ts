import { invoke } from '@/lib/tauri'
import { cacheDocument, getCachedDocument, invalidateDocumentCache, peekCachedDocument } from '@/lib/cache/document-cache'
import { isVaultCipherJson } from '@/lib/vault/crypto'
import { maybeDecryptDocument, maybeEncryptContentJson } from '@/lib/vault/document-crypto'

export interface DocumentSummary {
  id: string
  title: string
  folderId: string | null
  filePath: string | null
  updatedAt: number
  isFavorite: boolean
  isPinned: boolean
  tags: string[]
  deletedAt: number | null
  isPasswordProtected?: boolean
}

export interface Folder {
  id: string
  name: string
  parentId: string | null
  createdAt: number
  updatedAt: number
  isPinned: boolean
  isVault?: boolean
  vaultVerifier?: string | null
  color?: string | null
  icon?: string | null
  sortOrder?: number
  isArchived?: boolean
}

export interface SearchHit {
  documentId: string
  title: string
  snippet: string
  rank: number
  matchKind?: 'fts' | 'semantic' | 'both' | 'vault-ram'
  chunkIndex?: number
}

export interface DocumentRevision {
  id: string
  documentId: string
  title: string
  createdAt: number
  label: string | null
  pinned: boolean
}

export interface DocumentRevisionDetail extends DocumentRevision {
  contentJson: string
}

export interface Document {
  id: string
  title: string
  contentJson: string
  folderId: string | null
  filePath: string | null
  createdAt: number
  updatedAt: number
  vaultVerifier?: string | null
  /** Runtime-only: true when ciphertext could not be decrypted (locked). */
  vaultLocked?: boolean
  tags?: string[]
}

export interface CreateDocumentInput {
  title: string
  folderId?: string | null
  contentJson?: string
}

export interface UpdateDocumentInput {
  id: string
  title?: string
  contentJson?: string
  vaultVerifier?: string
  clearVaultVerifier?: boolean
}

export interface LibraryFindReplaceInput {
  query: string
  replacement: string
  dryRun: boolean
  folderId?: string | null
  matchCase?: boolean
}

export interface LibraryFindReplaceHit {
  documentId: string
  title: string
  matchCount: number
  preview: string
}

export interface StorageSettings {
  documentsDir: string
  folderAccessGranted: boolean
}

export interface StorageDiskUsage {
  documentsDir: string
  path: string
  totalBytes: number
  fileCount: number
  dirCount: number
}

export interface ExportResult {
  path: string
}

export const listDocuments = (input?: { folderId?: string | null; limit?: number }) =>
  invoke<DocumentSummary[]>('list_documents', {
    input: input
      ? {
          folderId: input.folderId ?? null,
          limit: input.limit,
        }
      : null,
  })

async function vaultContext() {
  const { store } = await import('@/store/index')
  const state = store.getState()
  return {
    folders: state.folders.folders,
    documents: state.documents.documents,
  }
}

const getDocumentInflight = new Map<string, Promise<Document>>()

export const getDocument = async (id: string) => {
  // Promote LRU on intentional fetch so open docs stay warm.
  const cached = getCachedDocument(id)

  // Prefer warm plaintext cache (typical after unlock / save).
  if (cached && !isVaultCipherJson(cached.contentJson)) {
    return cached
  }

  const pending = getDocumentInflight.get(id)
  if (pending) return pending

  const request = (async () => {
    const { folders } = await vaultContext()
    const warm = peekCachedDocument(id)
    if (warm && !isVaultCipherJson(warm.contentJson)) {
      return warm
    }

    const raw =
      warm ??
      (await (async () => {
        const fetched = await invoke<Document>('get_document', { id })
        cacheDocument(fetched)
        return fetched
      })())

    const decrypted = await maybeDecryptDocument(raw, folders)
    // While unlocked, keep plaintext warm so tab switches skip decrypt + IPC.
    if (!isVaultCipherJson(decrypted.contentJson)) {
      cacheDocument(decrypted)
    }
    return decrypted
  })().finally(() => {
    if (getDocumentInflight.get(id) === request) getDocumentInflight.delete(id)
  })

  getDocumentInflight.set(id, request)
  return request
}

export const fetchDocumentFresh = async (id: string) => {
  const { folders } = await vaultContext()
  // Do not invalidate first — overwrite after fetch so UI can keep using the
  // warm entry until the IPC round-trip completes.
  const raw = await invoke<Document>('get_document', { id })
  const decrypted = await maybeDecryptDocument(raw, folders)
  cacheDocument(isVaultCipherJson(decrypted.contentJson) ? raw : decrypted)
  return decrypted
}

export const createDocument = async (input: CreateDocumentInput) =>
  cacheDocument(await invoke<Document>('create_document', { input }))

export const duplicateDocument = async (id: string, title?: string) => {
  const raw = await invoke<Document>('duplicate_document', { input: { id, title } })
  const { folders } = await vaultContext()

  // Password-protected notes keep a per-id unlock session. Copy it onto the clone
  // so the duplicate can decrypt with the same password instead of opening blank.
  if (raw.vaultVerifier) {
    const { getDocumentPassword, isDocumentUnlocked, unlockDocument } = await import(
      '@/lib/vault/session'
    )
    if (isDocumentUnlocked(id)) {
      const password = getDocumentPassword(id)
      if (password) {
        await unlockDocument(raw.id, password, raw.vaultVerifier)
      }
    }
  }

  const decrypted = await maybeDecryptDocument(raw, folders)
  return cacheDocument(isVaultCipherJson(decrypted.contentJson) ? raw : decrypted)
}

export const updateDocument = async (input: UpdateDocumentInput) => {
  const next = { ...input }
  const { folders, documents } = await vaultContext()
  if (typeof next.contentJson === 'string') {
    next.contentJson = await maybeEncryptContentJson(next.id, next.contentJson, folders, documents)
  }
  const saved = await invoke<Document>('update_document', { input: next })
  const decrypted = await maybeDecryptDocument(saved, folders)
  // Cache what the UI needs: plaintext when unlocked, ciphertext only when locked.
  cacheDocument(isVaultCipherJson(decrypted.contentJson) ? saved : decrypted)
  const folder = folders.find((item) => item.id === decrypted.folderId)
  void import('@/lib/vault/session').then(async ({ isVaultUnlocked, isDocumentUnlocked, documentVaultRamFolderId }) => {
    const { vaultRamRemove, vaultRamUpsert, vaultRamTextFromDocument } = await import(
      '@/lib/vault/ram-index'
    )
    const docProtected = Boolean(decrypted.vaultVerifier)
    if (
      docProtected &&
      isDocumentUnlocked(decrypted.id) &&
      !isVaultCipherJson(decrypted.contentJson)
    ) {
      await vaultRamUpsert({
        documentId: decrypted.id,
        folderId: documentVaultRamFolderId(decrypted.id),
        title: decrypted.title,
        text: vaultRamTextFromDocument(decrypted.title, decrypted.contentJson),
      })
    } else if (
      folder?.isVault &&
      isVaultUnlocked(folder.id) &&
      !isVaultCipherJson(decrypted.contentJson)
    ) {
      await vaultRamUpsert({
        documentId: decrypted.id,
        folderId: folder.id,
        title: decrypted.title,
        text: vaultRamTextFromDocument(decrypted.title, decrypted.contentJson),
      })
    } else {
      await vaultRamRemove(decrypted.id)
    }
  })
  return decrypted
}

export const libraryFindReplace = (input: LibraryFindReplaceInput) =>
  invoke<LibraryFindReplaceHit[]>('library_find_replace', { input })

export const deleteDocument = async (id: string) => {
  await invoke<void>('delete_document', { id })
  invalidateDocumentCache(id)
  void import('@/lib/vault/ram-index').then(({ vaultRamRemove }) => vaultRamRemove(id))
}

export const trashDocumentsBatch = async (ids: string[]) => {
  const result = await invoke<{ trashedIds: string[] }>('trash_documents', { ids })
  for (const id of result.trashedIds) {
    invalidateDocumentCache(id)
    void import('@/lib/vault/ram-index').then(({ vaultRamRemove }) => vaultRamRemove(id))
  }
  return result
}

export const listTrashedDocuments = () => invoke<DocumentSummary[]>('list_trashed_documents')

export const restoreDocument = async (id: string) => {
  await invoke<void>('restore_document', { id })
  invalidateDocumentCache(id)
}

export const restoreDocumentsBatch = async (ids: string[]) => {
  const result = await invoke<{ restoredIds: string[] }>('restore_documents', { ids })
  for (const id of result.restoredIds) {
    invalidateDocumentCache(id)
  }
  return result
}

export const renameDocument = (id: string, title: string) =>
  invoke<{ id: string; title: string; updatedAt: number }>('rename_document', {
    input: { id, title },
  })

export const listDocumentTags = () =>
  invoke<{ tag: string; count: number }[]>('list_document_tags')

export const mergeDocuments = async (keepId: string, dropId: string) => {
  const merged = cacheDocument(
    await invoke<Document>('merge_documents', { input: { keepId, dropId } }),
  )
  invalidateDocumentCache(dropId)
  void import('@/lib/vault/ram-index').then(({ vaultRamRemove }) => vaultRamRemove(dropId))
  return merged
}

export const purgeDocument = async (id: string) => {
  await invoke<void>('purge_document', { id })
  invalidateDocumentCache(id)
}

export const emptyTrash = () => invoke<number>('empty_trash')

export const setDocumentFavorite = (id: string, favorite: boolean) =>
  invoke<void>('set_document_favorite', { id, favorite })

export const setDocumentPinned = (id: string, pinned: boolean) =>
  invoke<void>('set_document_pinned', { id, pinned })

export const setFolderPinned = (id: string, pinned: boolean) =>
  invoke<void>('set_folder_pinned', { id, pinned })

export const setDocumentTags = (id: string, tags: string[]) =>
  invoke<void>('set_document_tags', { id, tags })

export const addDocumentTag = (id: string, tag: string) =>
  invoke<string[]>('add_document_tag', { id, tag })

export const removeDocumentTag = (id: string, tag: string) =>
  invoke<string[]>('remove_document_tag', { id, tag })

export const listBacklinks = (id: string) =>
  invoke<DocumentSummary[]>('list_backlinks', { id })

export const listOutgoingLinks = (id: string) =>
  invoke<DocumentSummary[]>('list_outgoing_links', { id })

export interface Comment {
  id: string
  threadId: string
  author: string
  body: string
  createdAt: number
}

export interface CommentThread {
  id: string
  documentId: string
  quote: string
  resolved: boolean
  createdAt: number
  comments: Comment[]
}

export const listCommentThreads = (documentId: string) =>
  invoke<CommentThread[]>('list_comment_threads', { documentId })

export const createCommentThread = (input: {
  id?: string
  documentId: string
  quote: string
  author: string
  body: string
}) =>
  invoke<CommentThread>('create_comment_thread', {
    input: {
      id: input.id ?? null,
      documentId: input.documentId,
      quote: input.quote,
      author: input.author,
      body: input.body,
    },
  })

export const addCommentReply = (input: { threadId: string; author: string; body: string }) =>
  invoke<Comment>('add_comment_reply', { input })

export const resolveCommentThread = (threadId: string, resolved: boolean) =>
  invoke<void>('resolve_comment_thread', { threadId, resolved })

export const deleteCommentThread = (threadId: string) =>
  invoke<void>('delete_comment_thread', { threadId })
