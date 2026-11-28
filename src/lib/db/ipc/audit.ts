import { invoke } from '@/lib/tauri'

export type AuditAdminStatus = {
  configured: boolean
  unlocked: boolean
  eventCount: number
  keepLimit: number
}

export type AuditEvent = {
  id: string
  createdAt: number
  source: string
  category: string
  action: string
  actor: string
  resourceType?: string | null
  resourceId?: string | null
  summary: string
  detailJson?: string | null
  outcome: string
  correlationId?: string | null
  sessionId?: string | null
  appVersion?: string | null
}

export type AuditCountBucket = {
  key: string
  count: number
}

export type AuditStats = {
  total: number
  keepLimit: number
  oldestAt?: number | null
  newestAt?: number | null
  byCategory: AuditCountBucket[]
  bySource: AuditCountBucket[]
  byOutcome: AuditCountBucket[]
  byAction: AuditCountBucket[]
  byActor: AuditCountBucket[]
}

export type AuditListInput = {
  limit?: number
  category?: string | null
  source?: string | null
  outcome?: string | null
  action?: string | null
  actor?: string | null
  resourceType?: string | null
  resourceId?: string | null
  q?: string | null
  correlationId?: string | null
  since?: number | null
  until?: number | null
}

export const getAuditSchemaVersion = () => invoke<number>('get_audit_schema_version')

export const getAuditDbPath = () => invoke<string | null>('get_audit_db_path')

export const auditAdminStatus = () => invoke<AuditAdminStatus>('audit_admin_status')

export const auditAdminSetup = (password: string) =>
  invoke<AuditAdminStatus>('audit_admin_setup', { password })

export const auditAdminUnlock = (password: string) =>
  invoke<AuditAdminStatus>('audit_admin_unlock', { password })

export const auditAdminLock = () => invoke<AuditAdminStatus>('audit_admin_lock')

export const auditAdminChangePassword = (currentPassword: string, newPassword: string) =>
  invoke<AuditAdminStatus>('audit_admin_change_password', {
    currentPassword,
    newPassword,
  })

function auditListPayload(input?: AuditListInput) {
  return {
    limit: input?.limit ?? 100,
    category: input?.category ?? null,
    source: input?.source ?? null,
    outcome: input?.outcome ?? null,
    action: input?.action ?? null,
    actor: input?.actor ?? null,
    resourceType: input?.resourceType ?? null,
    resourceId: input?.resourceId ?? null,
    q: input?.q ?? null,
    correlationId: input?.correlationId ?? null,
    since: input?.since ?? null,
    until: input?.until ?? null,
  }
}

export const listAuditEvents = (input?: AuditListInput) =>
  invoke<AuditEvent[]>('list_audit_events', {
    input: auditListPayload(input),
  })

export const getAuditStats = () => invoke<AuditStats>('get_audit_stats')

export const exportAuditEventsJsonl = (input?: AuditListInput) =>
  invoke<string>('export_audit_events_jsonl', {
    input: auditListPayload({ ...input, limit: input?.limit ?? 2000 }),
  })

export const purgeAuditEventsBefore = (before: number) =>
  invoke<number>('purge_audit_events_before', { before })

export const setAuditEventsKeep = (keep: number) =>
  invoke<AuditAdminStatus>('set_audit_events_keep', { keep })

export const clearAuditEvents = () => invoke<number>('clear_audit_events')
