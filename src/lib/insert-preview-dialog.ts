import type { ConvertedTextFile } from '@/lib/db/ipc/transfer'

export type InsertPreviewDialogState =
  | { open: true; files: ConvertedTextFile[] }
  | { open: false }

type Listener = () => void

let state: InsertPreviewDialogState = { open: false }
let pendingResolve: ((value: boolean) => void) | null = null
const listeners = new Set<Listener>()

function emit() {
  for (const listener of listeners) listener()
}

export function getInsertPreviewDialogState() {
  return state
}

export function subscribeInsertPreviewDialog(listener: Listener) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function resolveInsertPreviewDialog(value: boolean) {
  pendingResolve?.(value)
  pendingResolve = null
  state = { open: false }
  emit()
}

export function requestInsertPreviewDialog(files: ConvertedTextFile[]): Promise<boolean> {
  return new Promise((resolve) => {
    if (pendingResolve) pendingResolve(false)
    pendingResolve = resolve
    state = { open: true, files }
    emit()
  })
}
