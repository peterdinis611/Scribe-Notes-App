export type ImageConvertDialogState =
  | { open: true; paths: string[]; replaceSrc: string | null }
  | { open: false }

type Listener = () => void

let state: ImageConvertDialogState = { open: false }
const listeners = new Set<Listener>()

function emit() {
  for (const listener of listeners) listener()
}

export function getImageConvertDialogState() {
  return state
}

export function subscribeImageConvertDialog(listener: Listener) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function isImageConvertDialogOpen() {
  return state.open
}

export function openImageConvertDialog(
  paths: string[] = [],
  options?: { replaceSrc?: string | null },
) {
  const unique = [...new Set(paths.map((path) => path.trim()).filter(Boolean))]
  const replaceSrc = options?.replaceSrc?.trim() || null
  state = { open: true, paths: unique, replaceSrc }
  emit()
}

export function addImageConvertPaths(paths: string[]) {
  if (!state.open) {
    openImageConvertDialog(paths)
    return
  }
  const seen = new Set(state.paths)
  const next = [...state.paths]
  for (const path of paths) {
    const trimmed = path.trim()
    if (!trimmed || seen.has(trimmed)) continue
    seen.add(trimmed)
    next.push(trimmed)
  }
  state = { open: true, paths: next, replaceSrc: state.replaceSrc }
  emit()
}

export function setImageConvertPaths(paths: string[]) {
  if (!state.open) return
  const unique = [...new Set(paths.map((path) => path.trim()).filter(Boolean))]
  state = { open: true, paths: unique, replaceSrc: state.replaceSrc }
  emit()
}

export function closeImageConvertDialog() {
  state = { open: false }
  emit()
}
