/**
 * Tauri IPC seam. Call sites keep importing from `@/lib/db/api`.
 * Domain adapters live in `./ipc` so a change in export or audit does not
 * sit in the same file as document save.
 */
export * from '@/lib/db/ipc/documents'
export * from '@/lib/db/ipc/agent-backend'
export * from '@/lib/db/ipc/audit'
export * from '@/lib/db/ipc/surface'
export * from '@/lib/db/ipc/transfer'
export * from '@/lib/db/ipc/library'
