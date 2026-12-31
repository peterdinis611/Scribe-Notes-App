import { noteCaught } from '@/lib/debug'
import { invoke } from '@/lib/tauri'
import { cacheDocument } from '@/lib/cache/document-cache'
import type {
  Document,
  DocumentRevision,
  DocumentRevisionDetail,
  Folder,
  SearchHit,
} from '@/lib/db/ipc/documents'

export const listFolders = (includeArchived = false) =>
  invoke<Folder[]>('list_folders', { includeArchived })

export const createFolder = (input: {
  name: string
  parentId?: string | null
  isVault?: boolean
  vaultVerifier?: string | null
  color?: string | null
  icon?: string | null
}) =>
  invoke<Folder>('create_folder', {
    input: {
      name: input.name,
      parentId: input.parentId ?? null,
      isVault: input.isVault ?? false,
      vaultVerifier: input.vaultVerifier ?? null,
      color: input.color ?? null,
      icon: input.icon ?? null,
    },
  })

export const renameFolder = (id: string, name: string) =>
  invoke<Folder>('rename_folder', { input: { id, name } })

export interface DeleteFolderResult {
  deletedDocumentIds: string[]
  deletedFolderIds: string[]
}

export interface TrashFolderDocumentsResult {
  trashedDocumentIds: string[]
}

export const deleteFolder = (id: string) => invoke<DeleteFolderResult>('delete_folder', { id })

export const trashFolderDocuments = (folderId: string) =>
  invoke<TrashFolderDocumentsResult>('trash_folder_documents', { folderId })

export const moveFolder = (id: string, parentId: string | null) =>
  invoke<Folder>('move_folder', { input: { id, parentId } })

export const moveDocumentToFolder = (documentId: string, folderId: string | null) =>
  invoke<void>('move_document_to_folder', { input: { documentId, folderId } })

export const moveDocumentsToFolder = (documentIds: string[], folderId: string | null) =>
  invoke<{ movedIds: string[] }>('move_documents_to_folder', {
    input: { documentIds, folderId },
  })

export const setFolderAppearance = (
  id: string,
  appearance: { color?: string | null; icon?: string | null },
) =>
  invoke<Folder>('set_folder_appearance', {
    input: {
      id,
      color: appearance.color ?? null,
      icon: appearance.icon ?? null,
    },
  })

export const setFolderArchived = (id: string, archived: boolean) =>
  invoke<string[]>('set_folder_archived', { id, archived })

export const reorderFolders = (orderedIds: string[]) =>
  invoke<void>('reorder_folders', { input: { orderedIds } })

export const folderStats = (id: string) =>
  invoke<{ subfolderCount: number; documentCount: number }>('folder_stats', { id })

export const folderDocumentCounts = () =>
  invoke<{ folderId: string; count: number }[]>('folder_document_counts')

export const duplicateFolderStructure = (id: string) =>
  invoke<Folder[]>('duplicate_folder_structure', { id })

export const searchDocuments = (
  query: string,
  limit = 20,
  filter?: {
    folderId?: string
    tag?: string
    fromDate?: string
    toDate?: string
    libraryId?: string
  },
) =>
  invoke<SearchHit[]>('search_documents', {
    query,
    limit,
    folderId: filter?.folderId,
    tag: filter?.tag,
    fromDate: filter?.fromDate,
    toDate: filter?.toDate,
    libraryId: filter?.libraryId,
  })

export const listDocumentRevisions = (documentId: string, limit = 20) =>
  invoke<DocumentRevision[]>('list_document_revisions', { documentId, limit })

export const getDocumentRevision = (revisionId: string) =>
  invoke<DocumentRevisionDetail>('get_document_revision', { revisionId })

export const createNamedRevision = (documentId: string, label: string, pinned = true) =>
  invoke<DocumentRevision>('create_named_revision', {
    input: { documentId, label, pinned },
  })

export const renameDocumentRevision = (
  revisionId: string,
  label: string | null,
  pinned?: boolean,
) =>
  invoke<DocumentRevision>('rename_document_revision', {
    input: { revisionId, label, pinned },
  })

export const deleteDocumentRevision = (revisionId: string) =>
  invoke<void>('delete_document_revision', { revisionId })

export const restoreDocumentRevision = (revisionId: string) =>
  invoke<Document>('restore_document_revision', { revisionId })

export interface ScanScribeResult {
  scannedCount: number
  importedCount: number
  updatedCount: number
}

export interface ReconcileResult {
  scannedCount: number
  importedCount: number
  updatedFromDiskCount: number
  syncedToDiskCount: number
  conflictCount: number
}

export interface DiskPersistError {
  documentId: string
  message: string
}

export interface FlushPendingWritesResult {
  flushed: number
  errors: DiskPersistError[]
}

export interface BackendStats {
  schemaVersion: number
  documentsCount: number
  foldersCount: number
  revisionsCount: number
  linksCount: number
  walEnabled: boolean
  deferredDiskWrites: boolean
  dbPath: string
  documentsDir: string
  appVersion: string
  pendingDiskJobs: number
}

export interface LinkGraphEdge {
  sourceId: string
  targetId: string
  sourceTitle: string
  targetTitle: string
}

export interface LinkGraphOrphan {
  id: string
  title: string
}

export interface LinkGraph {
  edges: LinkGraphEdge[]
  orphans: LinkGraphOrphan[]
}

export interface BackupExportResult {
  path: string
  documentsIncluded: number
}

export interface BackupImportResult {
  documentsImported: number
  /** Copy-mode library videos whose absolute paths were rewritten after restore. */
  videosRemapped?: number
  message: string
}

export const listLinkGraph = () => invoke<LinkGraph>('list_link_graph')

export interface WikiHealthOrphan {
  id: string
  title: string
}

export interface WikiHealthUnresolved {
  documentId: string
  documentTitle: string
  label: string
  targetId?: string | null
  suggestions?: TitleMatch[]
}

export interface TitleMatch {
  id: string
  title: string
  score: number
}

export interface ResolveWikiLinkResult {
  documentId: string
  label: string
  targetId: string
  targetTitle: string
  updated: number
}

export interface WikiHealthStub {
  id: string
  title: string
  wordCount: number
}

export interface WikiHealth {
  orphans: WikiHealthOrphan[]
  unresolved: WikiHealthUnresolved[]
  stubs: WikiHealthStub[]
}

export const listWikiHealth = (options?: {
  unresolvedLimit?: number
  stubMaxWords?: number
  stubLimit?: number
}) =>
  invoke<WikiHealth>('list_wiki_health', {
    unresolvedLimit: options?.unresolvedLimit ?? null,
    stubMaxWords: options?.stubMaxWords ?? null,
    stubLimit: options?.stubLimit ?? null,
  })

export interface GraphHub {
  id: string
  title: string
  backlinks: number
  outgoing: number
}

export const listGraphHubs = (limit = 12) =>
  invoke<GraphHub[]>('list_graph_hubs', { limit })

export const findDocumentsByTitle = (title: string, limit = 10) =>
  invoke<TitleMatch[]>('find_documents_by_title', { title, limit })

export const resolveWikiLink = (documentId: string, label: string, targetId: string) =>
  invoke<ResolveWikiLinkResult>('resolve_wiki_link', {
    documentId,
    label,
    targetId,
  })

export const exportLibraryArchive = (password?: string | null) =>
  invoke<BackupExportResult | null>('export_library_archive', {
    password: password?.trim() ? password.trim() : null,
  })

export const exportLibraryArchiveToDir = (directory: string) =>
  invoke<BackupExportResult>('export_library_archive_to_dir', { directory })

/** Default folder for automatic backups (~/Documents/Scribe/Backups). */
export const getDefaultAutoBackupDir = () =>
  invoke<string>('get_default_auto_backup_dir')

export interface AutoBackupConfig {
  enabled: boolean
  intervalHours: number
  directory: string | null
  lastAt: number | null
  /** True when AES password is configured for auto-backup zips. */
  encrypted?: boolean
}

export const getAutoBackupConfig = () => invoke<AutoBackupConfig>('get_auto_backup_config')

export const configureAutoBackup = (config: AutoBackupConfig) =>
  invoke<AutoBackupConfig>('configure_auto_backup', { config })

/** Set or clear AES password for automatic backup archives. Empty clears. */
export const setAutoBackupPassword = (password: string | null) =>
  invoke<AutoBackupConfig>('set_auto_backup_password', {
    password: password?.trim() ? password.trim() : null,
  })

export const setDocumentsWatchEnabled = (enabled: boolean) =>
  invoke<void>('set_documents_watch_enabled', { enabled })

export interface SmartFolderRecord {
  id: string
  libraryId: string
  name: string
  queryRule: string
  icon: string | null
  createdAt: number
  updatedAt: number
}

export interface SmartFolderMatch {
  documentId: string
  title: string
}

export interface SmartFolderEval {
  folder: SmartFolderRecord
  matches: SmartFolderMatch[]
}

export const listSmartFolders = () => invoke<SmartFolderRecord[]>('list_smart_folders')

export const upsertSmartFolder = (input: {
  id?: string | null
  name: string
  queryRule: string
  icon?: string | null
}) => invoke<SmartFolderRecord>('upsert_smart_folder', { input })

export const deleteSmartFolder = (id: string) => invoke<boolean>('delete_smart_folder', { id })

export const evaluateSmartFolder = (input: {
  id?: string | null
  queryRule?: string | null
  limit?: number
}) => invoke<SmartFolderEval>('evaluate_smart_folder', { input })

export const importLibraryArchive = (password?: string | null) =>
  invoke<BackupImportResult | null>('import_library_archive', {
    password: password?.trim() ? password.trim() : null,
  })

export const scanScribeFiles = () => invoke<ScanScribeResult>('scan_scribe_files')

export const reconcileStorage = () => invoke<ReconcileResult>('reconcile_storage')

export const flushPendingWrites = (documentId?: string) =>
  invoke<FlushPendingWritesResult>('flush_pending_writes', {
    documentId: documentId ?? null,
  })

export const getBackendStats = () => invoke<BackendStats>('get_backend_stats')

/** Installed system font family names (empty when not in Tauri). */
export async function listSystemFontFamilies(): Promise<string[]> {
  try {
    return await invoke<string[]>('list_system_font_families')
  } catch (error) {
    noteCaught('ipc', 'list_system_font_families failed', error)
    return []
  }
}

export const forceSaveDocument = async (id: string) =>
  cacheDocument(await invoke<Document>('force_save_document', { id }))

export const saveDocumentImage = (
  documentId: string,
  fileName: string,
  dataBase64: string,
) =>
  invoke<string>('save_document_image', {
    documentId,
    fileName,
    dataBase64,
  })

export const saveDocumentImageFromPath = (documentId: string, path: string) =>
  invoke<string>('save_document_image_from_path', { documentId, path })

export const pickDocumentImagePaths = (options?: { multiple?: boolean; media?: boolean }) =>
  invoke<string[] | null>('pick_document_image_paths', {
    multiple: options?.multiple ?? true,
    media: options?.media ?? false,
  })

export const expandDroppedImagePaths = (paths: string[]) =>
  invoke<string[]>('expand_dropped_image_paths', { paths })

export type ConvertedImageFile = {
  sourcePath: string
  outputPath: string
  fileName: string
  extension: string
  byteSize: number
}

export type ConvertImagesResult = {
  converted: ConvertedImageFile[]
  failed: Array<{ sourcePath: string; error: string }>
}

export const convertImageFiles = (
  paths: string[],
  targetFormat: string,
  outputDir: string,
  options?: { jpegQuality?: number; maxEdge?: number },
) =>
  invoke<ConvertImagesResult>('convert_image_files', {
    paths,
    targetFormat,
    outputDir,
    jpegQuality: options?.jpegQuality ?? null,
    maxEdge: options?.maxEdge ?? null,
  })

/** Edge flood-fill background removal → new PNG path under the document assets. */
export const removeImageBackground = (
  documentId: string,
  imagePath: string,
  tolerance?: number | null,
) =>
  invoke<string>('remove_image_background', {
    documentId,
    imagePath,
    tolerance: tolerance ?? null,
  })

export type LibraryAssetKind = 'image' | 'svg' | 'lottie' | 'model3d' | 'video' | 'other'

export interface LibraryAsset {
  path: string
  fileName: string
  extension: string
  kind: LibraryAssetKind | string
  sizeBytes: number
  documentId: string
  documentTitle: string | null
  modifiedAt: number | null
}

export const listLibraryAssets = () => invoke<LibraryAsset[]>('list_library_assets')

export const deleteLibraryAsset = (path: string) =>
  invoke<void>('delete_library_asset', { path })

export const deleteLibraryAssetFolder = (documentId: string) =>
  invoke<number>('delete_library_asset_folder', { documentId })

export interface CustomTemplateCategoryRow {
  id: string
  name: string
  createdAt: number
}

export interface CustomTemplateRow {
  id: string
  name: string
  description: string
  category: string
  title: string
  contentJson: string
  createdAt: number
}

export const listCustomTemplateCategories = () =>
  invoke<CustomTemplateCategoryRow[]>('list_custom_template_categories')

export const createCustomTemplateCategory = (input: CustomTemplateCategoryRow) =>
  invoke<CustomTemplateCategoryRow>('create_custom_template_category', {
    input: {
      id: input.id,
      name: input.name,
      createdAt: input.createdAt,
    },
  })

export const deleteCustomTemplateCategory = (id: string) =>
  invoke<number>('delete_custom_template_category', { id })

export const listCustomTemplates = () => invoke<CustomTemplateRow[]>('list_custom_templates')

export const createCustomTemplate = (input: CustomTemplateRow) =>
  invoke<CustomTemplateRow>('create_custom_template', {
    input: {
      id: input.id,
      name: input.name,
      description: input.description,
      category: input.category,
      title: input.title,
      contentJson: input.contentJson,
      createdAt: input.createdAt,
    },
  })

export const updateCustomTemplate = (input: {
  id: string
  name: string
  description: string
  category: string
  title: string
  contentJson: string
  /** When false, backend leaves content_json untouched. */
  updateContent?: boolean
}) =>
  invoke<CustomTemplateRow>('update_custom_template', {
    input: {
      id: input.id,
      name: input.name,
      description: input.description,
      category: input.category,
      title: input.title,
      contentJson: input.contentJson,
      updateContent: input.updateContent ?? true,
    },
  })

export const deleteCustomTemplate = (id: string) =>
  invoke<void>('delete_custom_template', { id })
