/** Queue insertable file paths to insert when the editor for a note is ready. */

import { noteCaught } from '@/lib/debug'

export type PendingTextInsert = {
  paths: string[]
  documentId: string
}

const KEY = 'scribe-pending-text-insert'

export function queuePendingTextInsert(payload: PendingTextInsert) {
  try {
    sessionStorage.setItem(KEY, JSON.stringify(payload))
  } catch (error) {
    noteCaught('fe', 'queue pending text insert failed', error)
  }
}

export function takePendingTextInsert(documentId: string): PendingTextInsert | null {
  try {
    const raw = sessionStorage.getItem(KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as PendingTextInsert
    if (!parsed?.documentId || parsed.documentId !== documentId) return null
    if (!Array.isArray(parsed.paths) || parsed.paths.length === 0) return null
    sessionStorage.removeItem(KEY)
    return parsed
  } catch {
    return null
  }
}
