import { NodeViewWrapper } from '@tiptap/react'
import type { NodeViewProps } from '@tiptap/react'
import { useCallback, useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Copy,
  Crop,
  Download,
  Eraser,
  FileImage,
  Expand,
  ImageIcon,
  Link2,
  Maximize2,
  PanelLeft,
  PanelRight,
  Replace,
  Search,
  Settings2,
  Trash2,
  Upload,
  CopyPlus,
  Scan,
  StickyNote,
} from 'lucide-react'
import { cn } from '@/lib/utils'
import { IconTooltip } from '@/components/ui/tooltip'
import { useAnimatedImageSrc } from '@/hooks/useAnimatedImageSrc'
import {
  copyImageToClipboard,
  downloadImageSrc,
  pickImageFiles,
  removeImageBackgroundForDocument,
  replaceImageFromFile,
  saveCroppedImage,
} from '@/lib/editor/image-utils'
import { ImageCropDialog } from '@/components/editor/ImageCropDialog'
import { ImageLightbox } from '@/components/editor/ImageLightbox'
import { ImageLoupe } from '@/components/editor/ImageLoupe'
import { ImageUrlDialog } from '@/components/editor/ImageUrlDialog'
import { toast } from '@/lib/toast'
import { kvGet, kvSet } from '@/lib/storage/kv'
import { useNavigate } from '@tanstack/react-router'
import { useAppDispatch, useAppSelector } from '@/store/hooks'
import { saveDocumentOcr } from '@/lib/db/api'
import { openOcrCaptureNote } from '@/lib/capture/ocr-note'
import { scheduleNlpDocumentIndex } from '@/lib/nlp/auto-index'
import { openImageConvertDialog } from '@/lib/image-convert-dialog'

const MIN_WIDTH = 120
const DEFAULT_WIDTH = '480px'

type Align = 'left' | 'center' | 'right' | 'full' | 'float-left' | 'float-right'

export function ImageBlock({
  node,
  updateAttributes,
  selected,
  editor,
  deleteNode,
  getPos,
}: NodeViewProps) {
  const { t } = useTranslation()
  const dispatch = useAppDispatch()
  const navigate = useNavigate()
  const documentId = useAppSelector((state) => state.documents.activeDocumentId)
  const imgRef = useRef<HTMLImageElement>(null)
  const frameRef = useRef<HTMLDivElement>(null)
  const captionRef = useRef<HTMLTextAreaElement>(null)
  const loupePointerRef = useRef<{ x: number; y: number } | null>(null)
  const [resizing, setResizing] = useState(false)
  const [showAlt, setShowAlt] = useState(false)
  const [cropOpen, setCropOpen] = useState(false)
  const [urlOpen, setUrlOpen] = useState(false)
  const [lightboxOpen, setLightboxOpen] = useState(false)
  const [loupeMode, setLoupeMode] = useState(false)
  const [altHeld, setAltHeld] = useState(false)
  const [pointerOverImage, setPointerOverImage] = useState(false)
  const [busy, setBusy] = useState(false)
  const [broken, setBroken] = useState(false)
  const [captionFocused, setCaptionFocused] = useState(false)
  const [altDraft, setAltDraft] = useState((node.attrs.alt as string) ?? '')
  const [captionDraft, setCaptionDraft] = useState((node.attrs.caption as string) ?? '')
  const [ocrText, setOcrText] = useState<string | null>(null)
  const [ocrLoading, setOcrLoading] = useState(false)
  const [bgTolerance, setBgTolerance] = useState(() => {
    const raw = kvGet('scribe-bg-tolerance')
    const value = raw != null ? Number(raw) : 48
    return Number.isFinite(value) ? Math.min(120, Math.max(16, value)) : 48
  })

  const rawSrc = (node.attrs.src as string) ?? ''
  const { displaySrc, animated, kind: animatedKind } = useAnimatedImageSrc(rawSrc)
  const src = displaySrc
  const align = ((node.attrs.align as Align) ?? 'center') as Align
  const width = (node.attrs.width as string) ?? DEFAULT_WIDTH
  const caption = (node.attrs.caption as string) ?? ''
  const editable = editor.isEditable
  const isFull = align === 'full'
  const isEmpty = !rawSrc || broken
  const showChrome = (selected || captionFocused || showAlt || isEmpty) && editable

  useEffect(() => {
    setBroken(false)
  }, [rawSrc])

  useEffect(() => {
    setAltDraft((node.attrs.alt as string) ?? '')
    setCaptionDraft((node.attrs.caption as string) ?? '')
  }, [node.attrs.alt, node.attrs.caption])

  useEffect(() => {
    if (!selected && !captionFocused) setShowAlt(false)
  }, [captionFocused, selected])

  useEffect(() => {
    if (!selected) setLoupeMode(false)
  }, [selected])

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'Alt') setAltHeld(true)
    }
    function onKeyUp(event: KeyboardEvent) {
      if (event.key === 'Alt') setAltHeld(false)
    }
    function onBlur() {
      setAltHeld(false)
    }
    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('keyup', onKeyUp)
    window.addEventListener('blur', onBlur)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('keyup', onKeyUp)
      window.removeEventListener('blur', onBlur)
    }
  }, [])

  const loupeEnabled =
    !isEmpty &&
    !resizing &&
    !lightboxOpen &&
    !busy &&
    (loupeMode || (altHeld && pointerOverImage))

  useEffect(() => {
    const el = captionRef.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${el.scrollHeight}px`
  }, [captionDraft])

  const maxWidthForEditor = useCallback(() => {
    const parent = frameRef.current?.closest('.tiptap') as HTMLElement | null
    const measured = parent?.clientWidth ?? imgRef.current?.parentElement?.clientWidth
    return measured && measured > MIN_WIDTH ? measured : 960
  }, [])

  const onResizeStart = useCallback(
    (edge: 'left' | 'right' | 'corner') => (event: MouseEvent) => {
      if (!editable || isFull || isEmpty) return
      event.preventDefault()
      event.stopPropagation()
      setResizing(true)

      const startX = event.clientX
      const startWidth = imgRef.current?.getBoundingClientRect().width ?? 480
      const maxWidth = maxWidthForEditor()

      function onMove(moveEvent: globalThis.MouseEvent) {
        const delta =
          edge === 'left' ? startX - moveEvent.clientX : moveEvent.clientX - startX
        const next = Math.max(MIN_WIDTH, Math.min(maxWidth, startWidth + delta))
        updateAttributes({
          width: `${Math.round(next)}px`,
          align: align === 'full' ? 'center' : align,
        })
      }

      function onUp() {
        setResizing(false)
        window.removeEventListener('mousemove', onMove)
        window.removeEventListener('mouseup', onUp)
      }

      window.addEventListener('mousemove', onMove)
      window.addEventListener('mouseup', onUp)
    },
    [align, editable, isEmpty, isFull, maxWidthForEditor, updateAttributes],
  )

  useEffect(() => {
    if (!selected || !editable) return
    function onKey(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea')) return
      if (event.key === 'Escape') {
        event.preventDefault()
        const pos = getPos()
        if (typeof pos === 'number') {
          editor.chain().focus().setTextSelection(pos + node.nodeSize).run()
        } else {
          editor.commands.focus()
        }
        return
      }
      if (event.key === 'Delete' || event.key === 'Backspace') {
        event.preventDefault()
        deleteNode()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [deleteNode, editable, editor, getPos, node.nodeSize, selected])

  function setAlign(next: Align) {
    if (next === 'full') {
      updateAttributes({ align: 'full', width: '100%' })
      return
    }
    const nextWidth = width === '100%' ? DEFAULT_WIDTH : width
    updateAttributes({ align: next, width: nextWidth })
  }

  async function handleUpload() {
    if (!documentId || busy) return
    const files = await pickImageFiles({ multiple: false })
    const file = files[0]
    if (!file) return
    setBusy(true)
    try {
      const path = await replaceImageFromFile(documentId, file)
      updateAttributes({ src: path, alt: file.name })
      setBroken(false)
    } catch (error) {
      toast.error(t('image.uploadError'), String(error))
    } finally {
      setBusy(false)
    }
  }

  async function handleReplace() {
    await handleUpload()
  }

  async function handleDownload() {
    if (!rawSrc || busy) return
    setBusy(true)
    try {
      const name = ((node.attrs.alt as string) || 'image').replace(/\.[^.]+$/, '')
      await downloadImageSrc(rawSrc, name)
    } finally {
      setBusy(false)
    }
  }

  async function handleCopy() {
    if (!rawSrc || busy) return
    setBusy(true)
    try {
      const ok = await copyImageToClipboard(rawSrc)
      if (ok) toast.success(t('image.copied'))
      else toast.error(t('image.copyFailed'))
    } finally {
      setBusy(false)
    }
  }

  async function handleRemoveBackground() {
    if (!documentId || !rawSrc || busy || animated) return
    setBusy(true)
    try {
      const path = await removeImageBackgroundForDocument(documentId, rawSrc, bgTolerance)
      updateAttributes({ src: path })
      setBroken(false)
      toast.success(t('image.bgRemoved'))
    } catch (error) {
      toast.error(t('image.bgRemoveFailed'), String(error))
    } finally {
      setBusy(false)
    }
  }

  function handleDuplicate() {
    const pos = typeof getPos === 'function' ? getPos() : null
    if (typeof pos !== 'number') return
    editor
      .chain()
      .focus()
      .insertContentAt(pos + node.nodeSize, node.toJSON())
      .run()
  }

  function commitCaption() {
    const next = captionDraft.trim() || null
    if (next !== ((node.attrs.caption as string) ?? null)) {
      updateAttributes({ caption: next })
    }
  }

  function commitAlt() {
    updateAttributes({ alt: altDraft.trim() || null })
  }

  return (
    <NodeViewWrapper
      className={cn(
        'image-block',
        `image-align-${align}`,
        selected && 'is-selected',
        resizing && 'is-resizing',
        isFull && 'is-full',
        busy && 'is-busy',
        isEmpty && 'is-empty',
        animated && 'is-animated',
      )}
      data-align={align}
    >
      <div ref={frameRef} className="image-block-inner">
        {showChrome && !isEmpty && (
          <div className="image-toolbar" contentEditable={false}>
            <div className="image-toolbar-group" role="group" aria-label={t('image.alignGroup')}>
              <ToolbarBtn active={align === 'left'} onClick={() => setAlign('left')} title={t('image.alignLeft')}>
                <AlignLeft className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn active={align === 'center'} onClick={() => setAlign('center')} title={t('image.alignCenter')}>
                <AlignCenter className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn active={align === 'right'} onClick={() => setAlign('right')} title={t('image.alignRight')}>
                <AlignRight className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn active={align === 'full'} onClick={() => setAlign('full')} title={t('image.fullWidth')}>
                <Maximize2 className="h-3.5 w-3.5" />
              </ToolbarBtn>
            </div>

            <span className="image-toolbar-sep" />

            <div className="image-toolbar-group" role="group" aria-label={t('image.wrapGroup')}>
              <ToolbarBtn active={align === 'float-left'} onClick={() => setAlign('float-left')} title={t('image.floatLeft')}>
                <PanelLeft className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn active={align === 'float-right'} onClick={() => setAlign('float-right')} title={t('image.floatRight')}>
                <PanelRight className="h-3.5 w-3.5" />
              </ToolbarBtn>
            </div>

            <span className="image-toolbar-sep" />

            <div className="image-toolbar-group">
              <ToolbarBtn onClick={() => setLightboxOpen(true)} title={t('image.expand')}>
                <Expand className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn
                active={loupeMode}
                onClick={() => setLoupeMode((value) => !value)}
                title={t('image.loupe')}
              >
                <Search className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn
                onClick={async () => {
                  if (!rawSrc) return
                  setOcrLoading(true)
                  try {
                    const { invoke } = await import('@/lib/tauri')
                    const res = await invoke<{ text: string }>('extract_image_ocr', { imagePath: rawSrc })
                    setOcrText(res.text)
                    if (documentId && res.text.trim()) {
                      await saveDocumentOcr(documentId, rawSrc, res.text)
                      scheduleNlpDocumentIndex(documentId)
                    }
                    toast.success(t('image.ocrSaved'))
                  } catch {
                    toast.error(t('image.ocrFailed'))
                  } finally {
                    setOcrLoading(false)
                  }
                }}
                title={t('image.ocrExtract')}
                disabled={ocrLoading}
              >
                <Scan className="h-3.5 w-3.5 text-amber-500" />
              </ToolbarBtn>
              {!animated ? (
                <ToolbarBtn onClick={() => setCropOpen(true)} title={t('image.crop')}>
                  <Crop className="h-3.5 w-3.5" />
                </ToolbarBtn>
              ) : null}
              {!animated ? (
                <>
                  <label
                    className="image-toolbar-tolerance"
                    title={t('image.bgTolerance')}
                    onMouseDown={(event) => event.stopPropagation()}
                  >
                    <span className="sr-only">{t('image.bgTolerance')}</span>
                    <input
                      type="range"
                      min={16}
                      max={120}
                      step={4}
                      value={bgTolerance}
                      disabled={busy || !documentId}
                      onChange={(event) => {
                        const next = Number(event.target.value)
                        setBgTolerance(next)
                        kvSet('scribe-bg-tolerance', String(next))
                      }}
                    />
                  </label>
                  <ToolbarBtn
                    onClick={() => void handleRemoveBackground()}
                    title={`${t('image.removeBackground')} (${bgTolerance})`}
                    disabled={busy || !documentId}
                  >
                    <Eraser className="h-3.5 w-3.5" />
                  </ToolbarBtn>
                </>
              ) : null}
              <ToolbarBtn onClick={() => void handleReplace()} title={t('image.replace')} disabled={busy}>
                <Replace className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn onClick={() => setUrlOpen(true)} title={t('image.fromUrl')}>
                <Link2 className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn onClick={() => void handleCopy()} title={t('image.copy')} disabled={busy}>
                <Copy className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn onClick={handleDuplicate} title={t('image.duplicate')}>
                <CopyPlus className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn onClick={() => void handleDownload()} title={t('image.download')} disabled={busy}>
                <Download className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn
                onClick={() => {
                  if (!rawSrc || rawSrc.startsWith('data:') || /^https?:/i.test(rawSrc)) {
                    toast.error(t('imageConvert.localOnly'))
                    return
                  }
                  openImageConvertDialog([rawSrc], { replaceSrc: rawSrc })
                }}
                title={t('image.convert')}
                disabled={busy}
              >
                <FileImage className="h-3.5 w-3.5" />
              </ToolbarBtn>
              <ToolbarBtn
                active={showAlt}
                onClick={() => setShowAlt((value) => !value)}
                title={t('image.properties')}
              >
                <Settings2 className="h-3.5 w-3.5" />
              </ToolbarBtn>
            </div>

            <span className="image-toolbar-sep" />

            <ToolbarBtn className="image-toolbar-btn--danger" onClick={() => deleteNode()} title={t('image.delete')}>
              <Trash2 className="h-3.5 w-3.5" />
            </ToolbarBtn>
          </div>
        )}

        <div className="image-media" contentEditable={false} {...(!isEmpty ? { 'data-drag-handle': '' } : {})}>
          {isEmpty ? (
            <div className="image-placeholder image-placeholder--page">
              <ImageIcon className="h-8 w-8" />
              <span>{broken ? t('image.missing') : t('image.emptyTitle')}</span>
              <span className="image-placeholder-hint">{t('image.emptyHint')}</span>
              {editable ? (
                <div className="image-placeholder-actions">
                  <button type="button" className="image-placeholder-btn" onClick={() => void handleUpload()} disabled={busy}>
                    <Upload className="h-3.5 w-3.5" />
                    {t('image.upload')}
                  </button>
                  <button type="button" className="image-placeholder-btn" onClick={() => setUrlOpen(true)} disabled={busy}>
                    <Link2 className="h-3.5 w-3.5" />
                    {t('image.fromUrl')}
                  </button>
                </div>
              ) : null}
            </div>
          ) : (
            <>
              <img
                ref={imgRef}
                src={src}
                alt={(node.attrs.alt as string) ?? ''}
                title={(node.attrs.title as string) ?? undefined}
                style={{ width: isFull ? '100%' : width }}
                className={cn(loupeEnabled && 'is-loupe-armed')}
                draggable={false}
                decoding={animated ? 'sync' : 'async'}
                loading="eager"
                onPointerEnter={(event) => {
                  setPointerOverImage(true)
                  loupePointerRef.current = { x: event.clientX, y: event.clientY }
                }}
                onPointerMove={(event) => {
                  loupePointerRef.current = { x: event.clientX, y: event.clientY }
                }}
                onPointerLeave={() => {
                  setPointerOverImage(false)
                  loupePointerRef.current = null
                }}
                onDoubleClick={() => setLightboxOpen(true)}
                onError={() => setBroken(true)}
              />
              {animated && animatedKind ? (
                <span className="image-animated-badge" aria-label={t('image.animatedHint')}>
                  {animatedKind === 'gif' ? t('image.animatedBadge') : animatedKind.toUpperCase()}
                </span>
              ) : null}
              <ImageLoupe
                imgRef={imgRef}
                src={src}
                enabled={loupeEnabled}
                label={t('image.loupeActive')}
                pointerRef={loupePointerRef}
              />
            </>
          )}

          {showChrome && !isFull && !isEmpty && (
            <>
              <IconTooltip label={t('image.resize')}>
                <span
                  tabIndex={0}
                  className="image-resize-edge image-resize-edge--left"
                  onMouseDown={onResizeStart('left')}
                  aria-label={t('image.resize')}
                />
              </IconTooltip>
              <IconTooltip label={t('image.resize')}>
                <span
                  tabIndex={0}
                  className="image-resize-edge image-resize-edge--right"
                  onMouseDown={onResizeStart('right')}
                  aria-label={t('image.resize')}
                />
              </IconTooltip>
              <IconTooltip label={t('image.resize')}>
                <span
                  tabIndex={0}
                  className="image-resize-corner image-resize-corner--se"
                  onMouseDown={onResizeStart('corner')}
                  aria-label={t('image.resize')}
                />
              </IconTooltip>
              <IconTooltip label={t('image.resize')}>
                <span
                  tabIndex={0}
                  className="image-resize-corner image-resize-corner--sw"
                  onMouseDown={onResizeStart('left')}
                  aria-label={t('image.resize')}
                />
              </IconTooltip>
            </>
          )}
        </div>

        {(editable || caption) && !isEmpty && (
          <div className="image-caption-wrap" contentEditable={false}>
            <textarea
              ref={captionRef}
              className={cn('image-caption', !captionDraft && 'is-empty')}
              value={captionDraft}
              readOnly={!editable}
              rows={1}
              placeholder={editable ? t('image.captionEmpty') : undefined}
              onChange={(event) => setCaptionDraft(event.target.value)}
              onFocus={() => setCaptionFocused(true)}
              onBlur={() => {
                setCaptionFocused(false)
                commitCaption()
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey) {
                  event.preventDefault()
                  commitCaption()
                  captionRef.current?.blur()
                  editor.commands.focus()
                }
                event.stopPropagation()
              }}
              aria-label={t('image.caption')}
            />
          </div>
        )}

        {ocrText && (
          <div className="mt-1.5 p-2 rounded bg-muted/60 border border-border/60 text-xs font-mono select-text" contentEditable={false}>
            <div className="flex items-center justify-between gap-2 font-sans font-semibold text-[10px] text-muted-foreground uppercase tracking-wider mb-1">
              <span>{t('image.ocrExtracted')}</span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  className="inline-flex items-center gap-1 hover:text-foreground normal-case tracking-normal"
                  onClick={() => {
                    void openOcrCaptureNote(dispatch, navigate, {
                      text: ocrText,
                      sourceTitle: (node.attrs.alt as string) || undefined,
                    })
                      .then(() => toast.success(t('image.ocrNoteCreated')))
                      .catch((error) => toast.error(t('image.ocrNoteFailed'), String(error)))
                  }}
                >
                  <StickyNote className="h-3 w-3" />
                  {t('image.ocrToNote')}
                </button>
                <button type="button" onClick={() => setOcrText(null)} className="hover:text-foreground">
                  {t('common.close')}
                </button>
              </div>
            </div>
            <div className="whitespace-pre-wrap">{ocrText}</div>
          </div>
        )}

        {showChrome && showAlt && !isEmpty && (
          <div className="image-props-panel" contentEditable={false}>
            <label className="image-props-field">
              <span>{t('image.alt')}</span>
              <input
                value={altDraft}
                onChange={(event) => setAltDraft(event.target.value)}
                onBlur={commitAlt}
                onKeyDown={(event) => event.stopPropagation()}
                placeholder={t('image.altPlaceholder')}
              />
            </label>
          </div>
        )}
      </div>

      <ImageCropDialog
        open={cropOpen}
        src={src}
        onClose={() => setCropOpen(false)}
        onCropped={(dataUrl) => {
          void (async () => {
            setCropOpen(false)
            if (!documentId) {
              updateAttributes({ src: dataUrl })
              return
            }
            setBusy(true)
            try {
              const path = await saveCroppedImage(documentId, dataUrl)
              updateAttributes({ src: path })
            } catch {
              updateAttributes({ src: dataUrl })
            } finally {
              setBusy(false)
            }
          })()
        }}
      />

      <ImageUrlDialog
        open={urlOpen}
        initialUrl={rawSrc.startsWith('http') ? rawSrc : ''}
        onClose={() => setUrlOpen(false)}
        onSubmit={(url) => {
          updateAttributes({ src: url })
          setBroken(false)
        }}
      />

      <ImageLightbox
        open={lightboxOpen}
        src={rawSrc}
        displaySrc={src}
        animated={animated}
        alt={(node.attrs.alt as string) ?? undefined}
        onClose={() => setLightboxOpen(false)}
      />
    </NodeViewWrapper>
  )
}

function ToolbarBtn({
  children,
  title,
  onClick,
  active,
  disabled,
  className,
}: {
  children: ReactNode
  title: string
  onClick: () => void
  active?: boolean
  disabled?: boolean
  className?: string
}) {
  return (
    <IconTooltip label={title}>
      <button
        type="button"
        className={cn('image-toolbar-btn', active && 'is-active', className)}
        onClick={(event) => {
          event.preventDefault()
          event.stopPropagation()
          onClick()
        }}
        aria-label={title}
        aria-pressed={active}
        disabled={disabled}
      >
        {children}
      </button>
    </IconTooltip>
  )
}
