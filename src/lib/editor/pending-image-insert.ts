/** Queue local photos to insert when the editor for a note is ready. */

import { noteCaught } from '@/lib/debug'

export type PendingImageInsert = {
  paths: string[]
  documentId: string
}

const KEY = 'scribe-pending-image-insert'

export function queuePendingImageInsert(payload: PendingImageInsert) {
  try {
    sessionStorage.setItem(KEY, JSON.stringify(payload))
  } catch (error) {
    noteCaught('fe', 'queue pending image insert failed', error)
  }
}

export function takePendingImageInsert(documentId: string): PendingImageInsert | null {
  try {
    const raw = sessionStorage.getItem(KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as PendingImageInsert
    if (!parsed?.documentId || parsed.documentId !== documentId) return null
    if (!Array.isArray(parsed.paths) || parsed.paths.length === 0) return null
    sessionStorage.removeItem(KEY)
    return parsed
  } catch {
    return null
  }
}
