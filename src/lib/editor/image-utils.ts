import { convertFileSrc, isTauriRuntime } from '@/lib/tauri'
import type { Editor } from '@tiptap/react'
import {
  pickDocumentImagePaths,
  saveDocumentImage,
  saveDocumentImageFromPath,
} from '@/lib/db/api'
import {
  fileNameForDocumentImage,
  sniffAnimatedImageKind,
  type AnimatedImageKind,
} from '@/lib/editor/animated-image'
import { yieldForNativeDialog } from '@/lib/fs/scoped-dialog'

const IMAGE_URL_EXT =
  /\.(?:png|jpe?g|gif|webp|svg|apng|avif|bmp|heic|heif)(?:\?[^#]*)?(?:#.*)?$/i

function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = reject
    reader.readAsDataURL(file)
  })
}

export function resolveImageSrc(src: string | null | undefined): string {
  if (!src) return ''
  if (src.startsWith('data:') || src.startsWith('http://') || src.startsWith('https://')) {
    return src
  }
  if (src.startsWith('asset://') || src.startsWith('file://')) {
    return src
  }
  return convertFileSrc(src)
}

/** Bare image URL or known CDN image host (paste-to-embed). */
export function isLikelyImageUrl(value: string): boolean {
  const trimmed = value.trim()
  if (!/^https?:\/\//i.test(trimmed)) return false
  try {
    const url = new URL(trimmed)
    if (IMAGE_URL_EXT.test(url.pathname)) return true
    const host = url.hostname.toLowerCase()
    return (
      host.includes('imgur.com') ||
      host.includes('cloudinary.com') ||
      host.includes('unsplash.com') ||
      host.includes('images.unsplash.com') ||
      host.includes('googleusercontent.com') ||
      host.includes('twimg.com') ||
      host.endsWith('notion.so') ||
      host.endsWith('notion.site')
    )
  } catch {
    return false
  }
}

function guessExtension(src: string, mime?: string): string {
  if (mime?.includes('png')) return 'png'
  if (mime?.includes('webp')) return 'webp'
  if (mime?.includes('gif')) return 'gif'
  if (mime?.includes('svg')) return 'svg'
  if (mime?.includes('jpeg') || mime?.includes('jpg')) return 'jpg'
  const match = src.match(/\.(png|jpe?g|gif|webp|svg)(?:\?|$)/i)
  return match?.[1]?.toLowerCase().replace('jpeg', 'jpg') ?? 'png'
}

export function insertEmptyImageBlock(editor: Editor, pos?: number) {
  let chain = editor.chain().focus()
  if (pos !== undefined) {
    chain = chain.setTextSelection(pos)
  }
  chain
    .insertContent({
      type: 'image',
      attrs: {
        src: null,
        alt: null,
        caption: null,
        width: '480px',
        align: 'center',
      },
    })
    .run()
}

export function insertImageFromUrl(editor: Editor, url: string, pos?: number) {
  const src = url.trim()
  if (!src) return false
  let chain = editor.chain().focus()
  if (pos !== undefined) {
    chain = chain.setTextSelection(pos)
  }
  return chain
    .insertContent({
      type: 'image',
      attrs: {
        src,
        alt: null,
        width: '480px',
        align: 'center',
      },
    })
    .run()
}

async function sniffedKindForFile(file: File): Promise<AnimatedImageKind | null> {
  const header = new Uint8Array(await file.slice(0, 256 * 1024).arrayBuffer())
  return sniffAnimatedImageKind(header)
}

function insertSavedImage(editor: Editor, src: string, alt: string, pos?: number) {
  let chain = editor.chain().focus()
  if (pos !== undefined) {
    chain = chain.setTextSelection(pos)
  }

  chain
    .insertContent({
      type: 'image',
      attrs: {
        src,
        alt,
        width: '480px',
        align: 'center',
      },
    })
    .run()
}

export type LocalPickedFile = File & { localPath?: string }

export function localPathOf(file: File): string | null {
  const path = (file as LocalPickedFile).localPath?.trim()
  return path ? path : null
}

function filesFromNativePaths(paths: string[]): File[] {
  return paths.map((path) => {
    const name = path.split(/[/\\]/).pop() ?? 'photo.jpg'
    const file = new File([], name) as LocalPickedFile
    file.localPath = path
    return file
  })
}

export async function insertImageFromFile(
  editor: Editor,
  documentId: string,
  file: File,
  pos?: number,
) {
  const localPath = localPathOf(file)
  if (localPath && isTauriRuntime()) {
    await insertImageFromPath(editor, documentId, localPath, pos)
    return
  }
  const sniffed = await sniffedKindForFile(file)
  const fileName = fileNameForDocumentImage(file, sniffed)
  const base64 = await fileToBase64(file)
  const path = await saveDocumentImage(documentId, fileName, base64)
  insertSavedImage(editor, path, file.name, pos)
}

export async function insertImageFromPath(
  editor: Editor,
  documentId: string,
  path: string,
  pos?: number,
) {
  const saved = await saveDocumentImageFromPath(documentId, path)
  const alt = path.split(/[/\\]/).pop() ?? 'photo'
  insertSavedImage(editor, saved, alt, pos)
}

export async function insertImagesFromFiles(
  editor: Editor,
  documentId: string,
  files: File[],
  pos?: number,
) {
  let insertPos = pos
  for (const file of files) {
    if (!isImageFile(file)) continue
    await insertImageFromFile(editor, documentId, file, insertPos)
    if (insertPos !== undefined) {
      insertPos += 1
    }
  }
}

export function isLottieFile(file: File): boolean {
  const name = file.name.toLowerCase()
  if (name.endsWith('.lottie') || name.endsWith('.json')) return true
  // Some OS paste/drop paths omit a filename extension.
  if (!/\.[a-z0-9]+$/i.test(file.name)) {
    return (
      file.type === 'application/json' ||
      file.type === 'application/zip' ||
      file.type === 'application/x-zip-compressed'
    )
  }
  return false
}

export function isModel3dFile(file: File): boolean {
  const name = file.name.toLowerCase()
  if (name.endsWith('.glb') || name.endsWith('.gltf') || name.endsWith('.usdz')) return true
  return (
    file.type === 'model/gltf-binary' ||
    file.type === 'model/gltf+json' ||
    file.type === 'model/vnd.usdz+zip'
  )
}

export function isImageFile(file: File): boolean {
  if (file.type.startsWith('image/')) return true
  return /\.(?:png|jpe?g|gif|webp|svg|apng|bmp|heic|heif)$/i.test(file.name)
}

export function isImagePath(path: string): boolean {
  return /\.(?:png|jpe?g|gif|webp|svg|apng|bmp|heic|heif)$/i.test(path.trim())
}

export function isDocumentMediaFile(file: File): boolean {
  return isImageFile(file) || isLottieFile(file) || isModel3dFile(file)
}

export function insertEmptyLottieBlock(editor: Editor, pos?: number) {
  editor.chain().focus().insertLottieAnimation({ pos, src: null }).run()
}

export function insertEmptyModel3dBlock(editor: Editor, pos?: number) {
  editor.chain().focus().insertModel3d({ pos, src: null }).run()
}

export function insertEmptyPaintPad(editor: Editor, pos?: number) {
  editor.chain().focus().insertPaintPad({ pos }).run()
}

export async function insertLottieFromFile(
  editor: Editor,
  documentId: string,
  file: File,
  pos?: number,
) {
  const localPath = localPathOf(file)
  const path =
    localPath && isTauriRuntime()
      ? await saveDocumentImageFromPath(documentId, localPath)
      : await saveDocumentImage(documentId, file.name, await fileToBase64(file))

  editor
    .chain()
    .focus()
    .insertLottieAnimation({
      pos,
      src: path,
      width: '480px',
      align: 'center',
    })
    .run()
}

export async function insertModel3dFromFile(
  editor: Editor,
  documentId: string,
  file: File,
  pos?: number,
) {
  const localPath = localPathOf(file)
  const path =
    localPath && isTauriRuntime()
      ? await saveDocumentImageFromPath(documentId, localPath)
      : await saveDocumentImage(documentId, file.name, await fileToBase64(file))

  editor
    .chain()
    .focus()
    .insertModel3d({
      pos,
      src: path,
      width: '480px',
      align: 'center',
    })
    .run()
}

/** Insert images, Lottie, and/or 3D models from a mixed file list. */
export async function insertDocumentMediaFromFiles(
  editor: Editor,
  documentId: string,
  files: File[],
  pos?: number,
) {
  let insertPos = pos
  for (const file of files) {
    if (isModel3dFile(file)) {
      await insertModel3dFromFile(editor, documentId, file, insertPos)
    } else if (isLottieFile(file) && !file.type.startsWith('image/')) {
      await insertLottieFromFile(editor, documentId, file, insertPos)
    } else if (isImageFile(file)) {
      await insertImageFromFile(editor, documentId, file, insertPos)
    } else {
      continue
    }
    if (insertPos !== undefined) {
      insertPos += 1
    }
  }
}

/** Insert photos from native picker / window-drop paths into the current page. */
export function isSavedDocumentAsset(path: string, documentId: string): boolean {
  const normalized = path.replace(/\\/g, '/')
  return normalized.includes(`/assets/${documentId}/`)
}

export async function insertDocumentImagesFromPaths(
  editor: Editor,
  documentId: string,
  paths: string[],
  pos?: number,
) {
  let insertPos = pos
  for (const path of paths) {
    if (!isImagePath(path)) continue
    if (isSavedDocumentAsset(path, documentId)) {
      insertSavedImage(editor, path, path.split(/[/\\]/).pop() ?? 'photo', insertPos)
    } else {
      await insertImageFromPath(editor, documentId, path, insertPos)
    }
    if (insertPos !== undefined) {
      insertPos += 1
    }
  }
}

/** Paste raw SVG markup as a saved document image. */
export function svgMarkupToFile(markup: string, fileName = `pasted-${Date.now()}.svg`): File {
  const trimmed = markup.trim()
  return new File([trimmed], fileName, { type: 'image/svg+xml' })
}

export function extractSvgMarkup(text: string, html = ''): string | null {
  for (const candidate of [text, html]) {
    const trimmed = candidate.trim()
    if (!trimmed) continue
    const match = trimmed.match(/<svg\b[\s\S]*?<\/svg>/i)
    if (match) return match[0]
  }
  return null
}

export async function replaceImageFromFile(documentId: string, file: File): Promise<string> {
  const localPath = localPathOf(file)
  if (localPath && isTauriRuntime()) {
    return saveDocumentImageFromPath(documentId, localPath)
  }
  const sniffed = await sniffedKindForFile(file)
  const fileName = fileNameForDocumentImage(file, sniffed)
  const base64 = await fileToBase64(file)
  return saveDocumentImage(documentId, fileName, base64)
}

export async function replaceImageFromPath(documentId: string, path: string): Promise<string> {
  return saveDocumentImageFromPath(documentId, path)
}

export async function saveCroppedImage(documentId: string, dataUrl: string): Promise<string> {
  return saveDocumentImage(documentId, `cropped-${Date.now()}.png`, dataUrl)
}

export async function removeImageBackgroundForDocument(
  documentId: string,
  imagePath: string,
  tolerance?: number,
): Promise<string> {
  const { removeImageBackground } = await import('@/lib/db/api')
  return removeImageBackground(documentId, imagePath, tolerance ?? null)
}

export async function downloadImageSrc(src: string, baseName = 'image'): Promise<void> {
  const resolved = resolveImageSrc(src)
  const response = await fetch(resolved)
  const blob = await response.blob()
  const ext = guessExtension(src, blob.type)
  const safeName = baseName.replace(/[^\w-]+/g, '_').replace(/^_+|_+$/g, '') || 'image'
  const objectUrl = URL.createObjectURL(blob)
  try {
    const link = document.createElement('a')
    link.href = objectUrl
    link.download = `${safeName}.${ext}`
    link.rel = 'noopener'
    document.body.appendChild(link)
    link.click()
    link.remove()
  } finally {
    URL.revokeObjectURL(objectUrl)
  }
}

export async function copyImageToClipboard(src: string): Promise<boolean> {
  const resolved = resolveImageSrc(src)
  try {
    if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) {
      await navigator.clipboard.writeText(src)
      return true
    }
    const response = await fetch(resolved)
    const blob = await response.blob()
    const type = blob.type || 'image/png'
    if (!type.startsWith('image/') || type === 'image/svg+xml') {
      await navigator.clipboard.writeText(src)
      return true
    }
    await navigator.clipboard.write([new ClipboardItem({ [type]: blob })])
    return true
  } catch {
    try {
      await navigator.clipboard.writeText(src)
      return true
    } catch {
      return false
    }
  }
}

const IMAGE_ACCEPT =
  'image/*,image/png,image/jpeg,image/gif,image/webp,image/apng,image/svg+xml,image/bmp,image/heic,image/heif,.svg,.gif,.webp,.apng,.bmp,.heic,.heif'

function pickViaHtmlInput(accept: string, multiple: boolean): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = accept
    input.multiple = multiple
    input.style.display = 'none'
    document.body.appendChild(input)
    const finish = (files: File[]) => {
      input.remove()
      resolve(files)
    }
    input.onchange = () => finish(Array.from(input.files ?? []))
    input.addEventListener('cancel', () => finish([]))
    input.click()
  })
}

/** `undefined` outside Tauri; `[]` when the native dialog is cancelled. */
async function pickNativeImageFiles(options?: {
  multiple?: boolean
  media?: boolean
}): Promise<File[] | undefined> {
  if (!isTauriRuntime()) return undefined
  await yieldForNativeDialog()
  const paths = await pickDocumentImagePaths({
    multiple: options?.multiple ?? true,
    media: options?.media ?? false,
  })
  return filesFromNativePaths(paths ?? [])
}

export async function pickImagePaths(options?: { multiple?: boolean }): Promise<string[]> {
  const files = await pickNativeImageFiles({ multiple: options?.multiple ?? true, media: false })
  return files?.map((file) => localPathOf(file)).filter((path): path is string => Boolean(path)) ?? []
}

export async function pickImageFiles(options?: { multiple?: boolean }): Promise<File[]> {
  const native = await pickNativeImageFiles({ multiple: options?.multiple ?? false, media: false })
  if (native !== undefined) return native
  return pickViaHtmlInput(IMAGE_ACCEPT, options?.multiple ?? true)
}

export async function pickLottieFiles(options?: { multiple?: boolean }): Promise<File[]> {
  const native = await pickNativeImageFiles({ multiple: options?.multiple ?? false, media: true })
  if (native !== undefined) {
    return native.filter((file) => isLottieFile(file) && !file.name.match(/\.(png|jpe?g|gif|webp|svg|bmp|heic|heif)$/i))
  }
  return pickViaHtmlInput('.json,.lottie,application/json,application/zip', options?.multiple ?? false)
}

export async function pickModel3dFiles(options?: { multiple?: boolean }): Promise<File[]> {
  const native = await pickNativeImageFiles({ multiple: options?.multiple ?? false, media: true })
  if (native !== undefined) return native.filter(isModel3dFile)
  return (await pickViaHtmlInput(
    '.glb,.gltf,.usdz,model/gltf-binary,model/gltf+json,model/vnd.usdz+zip',
    options?.multiple ?? false,
  )).filter(isModel3dFile)
}

/** Images + Lottie + 3D models in one picker (Insert toolbar / drop). */
export async function pickDocumentMediaFiles(options?: { multiple?: boolean }): Promise<File[]> {
  const native = await pickNativeImageFiles({ multiple: options?.multiple ?? true, media: true })
  if (native !== undefined) return native.filter(isDocumentMediaFile)
  return (
    await pickViaHtmlInput(
      'image/*,image/png,image/jpeg,image/gif,image/webp,image/apng,image/svg+xml,.svg,.gif,.webp,.apng,.bmp,.heic,.heif,.json,.lottie,.glb,.gltf,.usdz,application/json,model/gltf-binary,model/gltf+json',
      options?.multiple ?? true,
    )
  ).filter(isDocumentMediaFile)
}

export function extractImageFiles(dataTransfer: DataTransfer): File[] {
  return Array.from(dataTransfer.files).filter(isDocumentMediaFile)
}
