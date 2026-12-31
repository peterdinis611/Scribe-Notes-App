import { useEffect, useMemo, useState } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { useTranslation } from 'react-i18next'
import {
  Box,
  FileImage,
  FileOutput,
  FileQuestion,
  Film,
  FolderOpen,
  HardDrive,
  Image as ImageIcon,
  Link2,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  deleteLibraryAsset,
  deleteLibraryAssetFolder,
  listLibraryAssets,
  listLibraryVideosNative,
  revealInFinder,
  saveDocumentImageFromPath,
  type LibraryAsset,
} from '@/lib/db/api'
import { queuePendingImageInsert } from '@/lib/editor/pending-image-insert'
import { queuePendingVideoInsert } from '@/lib/editor/pending-video-insert'
import {
  filterLibraryAssets,
  formatBytes,
  isOrphanAsset as isOrphanTitle,
  isPreviewableKind,
  LIBRARY_ASSET_KIND_FILTERS,
} from '@/lib/storage/library-assets'
import { convertFileSrc } from '@/lib/tauri'
import { ROUTES } from '@/lib/routes'
import { cn } from '@/lib/utils'
import { toast } from '@/lib/toast'
import { goToHome } from '@/lib/navigation'
import { useAppDispatch, useAppSelector } from '@/store/hooks'
import { setActiveDocumentId } from '@/store/documentsSlice'
import { StorageLocalApiPanel } from '@/components/storage/StorageLocalApiPanel'
import { promptInput } from '@/lib/input-dialog'
import { openImageConvertDialog } from '@/lib/image-convert-dialog'
import { confirm } from '@tauri-apps/plugin-dialog'

type AssetFilter = 'all' | 'orphans' | (typeof LIBRARY_ASSET_KIND_FILTERS)[number]

function KindIcon({ kind }: { kind: string }) {
  if (kind === 'image') return <ImageIcon className="h-5 w-5" />
  if (kind === 'svg') return <FileImage className="h-5 w-5" />
  if (kind === 'lottie') return <Sparkles className="h-5 w-5" />
  if (kind === 'model3d') return <Box className="h-5 w-5" />
  if (kind === 'video') return <Film className="h-5 w-5" />
  return <FileQuestion className="h-5 w-5" />
}

function isOrphanAsset(asset: LibraryAsset) {
  return isOrphanTitle(asset.documentTitle)
}

export function StorageModeView() {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const dispatch = useAppDispatch()
  const documents = useAppSelector((state) => state.documents.documents)
  const [assets, setAssets] = useState<LibraryAsset[]>([])
  const [loading, setLoading] = useState(true)
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<AssetFilter>('all')
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [busy, setBusy] = useState(false)

  async function loadAssets() {
    setLoading(true)
    try {
      const next = await listLibraryAssets()
      setAssets(next)
      setSelected(new Set())
    } catch (error) {
      toast.error(t('storageMode.loadError'), String(error))
      setAssets([])
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => {
    void loadAssets()
  }, [])

  const orphanCount = useMemo(() => assets.filter(isOrphanAsset).length, [assets])

  const filtered = useMemo(
    () => filterLibraryAssets(assets, filter, query),
    [assets, filter, query],
  )

  const grouped = useMemo(() => {
    const map = new Map<string, LibraryAsset[]>()
    for (const asset of filtered) {
      const key = asset.documentId || `orphan:${asset.path}`
      const list = map.get(key) ?? []
      list.push(asset)
      map.set(key, list)
    }
    return [...map.entries()].map(([key, items]) => ({
      key,
      documentId: items[0]?.documentId ?? '',
      title: items[0]?.documentTitle ?? null,
      folderFileCount: items.filter((item) => item.kind !== 'video').length,
      items,
    }))
  }, [filtered])

  const filters: { id: AssetFilter; label: string }[] = [
    { id: 'all', label: t('storageMode.filterAll') },
    {
      id: 'orphans',
      label: t('storageMode.filterOrphans', { count: orphanCount }),
    },
    { id: 'image', label: t('storageMode.filterImages') },
    { id: 'svg', label: t('storageMode.filterSvg') },
    { id: 'lottie', label: t('storageMode.filterLottie') },
    { id: 'model3d', label: t('storageMode.filterModel3d') },
    { id: 'video', label: t('storageMode.filterVideos') },
    { id: 'other', label: t('storageMode.filterOther') },
  ]

  function toggleSelect(path: string) {
    setSelected((prev) => {
      const next = new Set(prev)
      if (next.has(path)) next.delete(path)
      else next.add(path)
      return next
    })
  }

  async function deletePaths(paths: string[]) {
    if (!paths.length) return
    const ok = await confirm(
      t('storageMode.deleteConfirm', { count: paths.length }),
      { title: t('storageMode.deleteTitle'), kind: 'warning' },
    )
    if (!ok) return
    setBusy(true)
    let deleted = 0
    try {
      for (const path of paths) {
        await deleteLibraryAsset(path)
        deleted += 1
      }
      toast.success(t('storageMode.deleted', { count: deleted }))
      await loadAssets()
    } catch (error) {
      toast.error(t('storageMode.deleteError'), String(error))
      await loadAssets()
    } finally {
      setBusy(false)
    }
  }

  async function deleteFolder(documentId: string, title: string | null, count: number) {
    if (!documentId) return
    const ok = await confirm(
      t('storageMode.deleteFolderConfirm', {
        name: title || t('storageMode.orphanDocument'),
        count,
      }),
      { title: t('storageMode.deleteFolderTitle'), kind: 'warning' },
    )
    if (!ok) return
    setBusy(true)
    try {
      const deleted = await deleteLibraryAssetFolder(documentId)
      toast.success(t('storageMode.folderDeleted', { count: deleted }))
      await loadAssets()
    } catch (error) {
      toast.error(t('storageMode.deleteFolderError'), String(error))
      await loadAssets()
    } finally {
      setBusy(false)
    }
  }

  async function insertImageIntoNote(asset: LibraryAsset) {
    const targetId =
      asset.documentId || documents.find((doc) => !doc.deletedAt)?.id || null
    if (!targetId) {
      toast.error(t('storageMode.insertImageNoDoc'))
      return
    }
    try {
      const saved =
        asset.documentId === targetId
          ? asset.path
          : await saveDocumentImageFromPath(targetId, asset.path)
      queuePendingImageInsert({ paths: [saved], documentId: targetId })
      dispatch(setActiveDocumentId(targetId))
      await navigate(ROUTES.document(targetId))
      toast.success(t('storageMode.insertImageQueued'))
    } catch (error) {
      toast.error(t('image.uploadError'), String(error))
    }
  }

  async function relinkAsset(asset: LibraryAsset) {
    const alive = documents.filter((doc) => doc.deletedAt == null)
    if (alive.length === 0) {
      toast.error(t('storageMode.relinkEmpty'))
      return
    }
    const title = await promptInput({
      title: t('storageMode.relinkTitle'),
      description: t('storageMode.relinkDescription'),
      placeholder: t('storageMode.relinkPlaceholder'),
      confirmLabel: t('storageMode.relinkOpen'),
    })
    if (!title) return
    const needle = title.trim().toLowerCase()
    const match = alive.find((doc) => doc.title.toLowerCase() === needle)
      ?? alive.find((doc) => doc.title.toLowerCase().includes(needle))
    if (!match) {
      toast.error(t('storageMode.relinkNotFound'))
      return
    }
    dispatch(setActiveDocumentId(match.id))
    void navigate(ROUTES.document(match.id))
    toast.success(t('storageMode.relinkHint', { title: match.title, file: asset.fileName }))
  }

  return (
    <div className="storage-mode flex h-full min-h-0 flex-1 flex-col overflow-hidden">
      <header className="storage-mode-header titlebar-no-drag">
        <div className="storage-mode-brand min-w-0">
          <div className="storage-mode-mark" aria-hidden="true">
            <HardDrive className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <p className="storage-mode-eyebrow">{t('storageMode.eyebrow')}</p>
            <h1 className="storage-mode-title">{t('storageMode.title')}</h1>
            <p className="storage-mode-lede">{t('storageMode.lede')}</p>
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {assets.some((asset) => asset.kind === 'image') ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="gap-1.5"
              disabled={busy}
              onClick={() => {
                const imagePaths = assets
                  .filter((asset) => asset.kind === 'image')
                  .map((asset) => asset.path)
                if (imagePaths.length === 0) {
                  toast.error(t('storageMode.convertNone'))
                  return
                }
                openImageConvertDialog(imagePaths)
              }}
            >
              <FileOutput className="h-3.5 w-3.5" />
              {t('storageMode.convertAllImages')}
            </Button>
          ) : null}
          {selected.size > 0 ? (
            <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-1.5"
                disabled={busy}
                onClick={() => {
                  const imagePaths = assets
                    .filter((asset) => selected.has(asset.path) && asset.kind === 'image')
                    .map((asset) => asset.path)
                  if (imagePaths.length === 0) {
                    toast.error(t('storageMode.convertNone'))
                    return
                  }
                  openImageConvertDialog(imagePaths)
                }}
              >
                <FileOutput className="h-3.5 w-3.5" />
                {t('storageMode.convertSelected')}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-1.5"
                disabled={busy}
                onClick={() => void deletePaths([...selected])}
              >
                <Trash2 className="h-3.5 w-3.5" />
                {t('storageMode.deleteSelected', { count: selected.size })}
              </Button>
            </>
          ) : null}
          {filter === 'orphans' && orphanCount > 0 ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="gap-1.5"
              disabled={busy}
              onClick={() =>
                void deletePaths(assets.filter(isOrphanAsset).map((a) => a.path))
              }
            >
              <Trash2 className="h-3.5 w-3.5" />
              {t('storageMode.deleteAllOrphans', { count: orphanCount })}
            </Button>
          ) : null}
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="gap-1.5"
            disabled={loading}
            onClick={() => void loadAssets()}
          >
            <RefreshCw className={cn('h-3.5 w-3.5', loading && 'animate-spin')} />
            {t('storageMode.refresh')}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => goToHome({ dispatch, navigate })}
          >
            {t('nav.home')}
          </Button>
        </div>
      </header>

      <div className="storage-mode-toolbar titlebar-no-drag">
        <label className="storage-mode-search">
          <Search className="h-3.5 w-3.5 shrink-0 opacity-70" aria-hidden="true" />
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t('storageMode.searchPlaceholder')}
            aria-label={t('storageMode.searchPlaceholder')}
            className="h-8 border-0 bg-transparent px-0 shadow-none focus-visible:ring-0"
          />
        </label>
        <div className="storage-mode-filters" role="tablist" aria-label={t('storageMode.filterAria')}>
          {filters.map((item) => (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={filter === item.id}
              className={cn('storage-mode-filter', filter === item.id && 'is-active')}
              onClick={() => setFilter(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>
        <p className="storage-mode-count">
          {t('storageMode.count', { count: filtered.length, total: assets.length })}
        </p>
      </div>

      <div className="storage-mode-main titlebar-no-drag">
        <div className="storage-mode-body">
          {loading ? (
            <p className="storage-mode-empty">{t('storageMode.loading')}</p>
          ) : filtered.length === 0 ? (
            <div className="storage-mode-empty-card">
              <HardDrive className="h-6 w-6 text-[var(--color-muted-foreground)]" />
              <p className="m-0 mt-2 text-[14px] font-semibold text-[var(--color-foreground)]">
                {assets.length === 0 ? t('storageMode.emptyTitle') : t('storageMode.emptyFilteredTitle')}
              </p>
              <p className="m-0 mt-1 max-w-[42ch] text-center text-[12.5px] leading-relaxed text-[var(--color-muted-foreground)]">
                {assets.length === 0 ? t('storageMode.emptyBody') : t('storageMode.emptyFilteredBody')}
              </p>
            </div>
          ) : (
            <div className="storage-mode-groups">
              {grouped.map((group) => (
                <section key={group.key} className="storage-mode-group">
                  <header className="storage-mode-group-head">
                    <div className="min-w-0">
                      <p className="storage-mode-group-title">
                        {group.title || t('storageMode.orphanDocument')}
                      </p>
                      <p className="storage-mode-group-meta">
                        {t('storageMode.folderCount', { count: group.items.length })}
                      </p>
                    </div>
                    {group.documentId && group.folderFileCount > 0 ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 gap-1 px-2 text-[11px]"
                        disabled={busy}
                        onClick={() =>
                          void deleteFolder(group.documentId, group.title, group.folderFileCount)
                        }
                      >
                        <Trash2 className="h-3 w-3" />
                        {t('storageMode.deleteFolder')}
                      </Button>
                    ) : null}
                  </header>
                  <ul className="storage-mode-grid">
                    {group.items.map((asset) => (
                      <li key={asset.path} className="storage-mode-card">
                        <div className="storage-mode-thumb">
                          {isPreviewableKind(asset.kind) ? (
                            <img
                              src={convertFileSrc(asset.path)}
                              alt={asset.fileName}
                              loading="lazy"
                              className="storage-mode-thumb-img"
                            />
                          ) : asset.kind === 'video' ? (
                            <video
                              src={convertFileSrc(asset.path)}
                              className="storage-mode-thumb-img"
                              muted
                              playsInline
                              preload="metadata"
                              aria-label={asset.fileName}
                            />
                          ) : (
                            <span className="storage-mode-thumb-fallback" aria-hidden="true">
                              <KindIcon kind={asset.kind} />
                            </span>
                          )}
                          <label className="storage-mode-select absolute left-2 top-2">
                            <input
                              type="checkbox"
                              checked={selected.has(asset.path)}
                              onChange={() => toggleSelect(asset.path)}
                              aria-label={t('storageMode.selectAsset')}
                            />
                          </label>
                        </div>
                        <div className="storage-mode-card-body">
                          <p className="storage-mode-file" title={asset.fileName}>
                            {asset.fileName}
                          </p>
                          <p className="storage-mode-meta">
                            {asset.extension ? asset.extension.toUpperCase() : 'FILE'} · {formatBytes(asset.sizeBytes)}
                            {isOrphanAsset(asset) ? ` · ${t('storageMode.orphanBadge')}` : ''}
                          </p>
                          <p className="storage-mode-doc" title={asset.documentTitle ?? asset.documentId}>
                            {asset.documentTitle || t('storageMode.orphanDocument')}
                          </p>
                          <div className="storage-mode-actions">
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-7 gap-1 px-2 text-[11px]"
                              onClick={() => void revealInFinder(asset.path).catch((error) => toast.error(String(error)))}
                            >
                              <FolderOpen className="h-3 w-3" />
                              {t('storageMode.reveal')}
                            </Button>
                            {asset.kind === 'image' || asset.kind === 'svg' ? (
                              <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="h-7 px-2 text-[11px]"
                                onClick={() => void insertImageIntoNote(asset)}
                              >
                                {t('storageMode.insertImage')}
                              </Button>
                            ) : null}
                            {asset.kind === 'video' ? (
                              <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="h-7 px-2 text-[11px]"
                                onClick={() => {
                                  void (async () => {
                                    const targetId =
                                      asset.documentId ||
                                      documents.find((doc) => !doc.deletedAt)?.id ||
                                      null
                                    if (!targetId) {
                                      toast.error(t('storageMode.insertVideoNoDoc'))
                                      return
                                    }
                                    let libraryVideoId: string | null = null
                                    try {
                                      const videos = await listLibraryVideosNative()
                                      const match = videos.find(
                                        (video) =>
                                          video.sourcePath === asset.path ||
                                          (video.relPath != null && asset.path.endsWith(video.relPath)),
                                      )
                                      libraryVideoId = match?.id ?? null
                                    } catch {
                                      libraryVideoId = null
                                    }
                                    queuePendingVideoInsert({
                                      path: asset.path,
                                      title: asset.fileName,
                                      libraryVideoId,
                                      documentId: targetId,
                                    })
                                    dispatch(setActiveDocumentId(targetId))
                                    await navigate(ROUTES.document(targetId))
                                    toast.success(t('storageMode.insertVideoQueued'))
                                  })()
                                }}
                              >
                                {t('storageMode.insertVideo')}
                              </Button>
                            ) : null}
                            {asset.documentTitle ? (
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-7 px-2 text-[11px]"
                                onClick={() => void navigate(ROUTES.document(asset.documentId))}
                              >
                                {t('storageMode.openDocument')}
                              </Button>
                            ) : (
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-7 gap-1 px-2 text-[11px]"
                                onClick={() => void relinkAsset(asset)}
                              >
                                <Link2 className="h-3 w-3" />
                                {t('storageMode.relink')}
                              </Button>
                            )}
                            <Button
                              type="button"
                              variant="ghost"
                              size="sm"
                              className="h-7 gap-1 px-2 text-[11px]"
                              disabled={busy}
                              onClick={() => void deletePaths([asset.path])}
                            >
                              <Trash2 className="h-3 w-3" />
                              {t('common.delete')}
                            </Button>
                          </div>
                        </div>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </div>
        <StorageLocalApiPanel />
      </div>
    </div>
  )
}
