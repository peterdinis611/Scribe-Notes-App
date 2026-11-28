import { invoke } from '@/lib/tauri'

export type DocumentChatCitation = {
  documentId: string
  title: string
  snippet: string
}

export type DocumentChatMessage = {
  id: string
  documentId: string
  role: 'user' | 'assistant' | string
  text: string
  createdAt: number
  action?: string | null
  citations: DocumentChatCitation[]
}

export const listDocumentChatMessages = (documentId: string) =>
  invoke<DocumentChatMessage[]>('list_document_chat_messages', { documentId })

export const appendDocumentChatMessage = (input: {
  documentId: string
  role: 'user' | 'assistant'
  text: string
  action?: string | null
  citations?: DocumentChatCitation[]
}) => invoke<DocumentChatMessage>('append_document_chat_message', { input })

export const clearDocumentChatMessages = (documentId: string) =>
  invoke<number>('clear_document_chat_messages', { documentId })

export type AgentMessageStep = {
  tool: string
  status: string
  detail?: string | null
}

export type AgentMessage = {
  id: string
  documentId: string
  role: 'user' | 'assistant' | string
  text: string
  createdAt: number
  steps: AgentMessageStep[]
  citations: DocumentChatCitation[]
  agentId?: string
}

export const listAgentMessages = (documentId: string, agentId?: string | null) =>
  invoke<AgentMessage[]>('list_agent_messages', {
    documentId,
    agentId: agentId ?? null,
  })

export const appendAgentMessage = (input: {
  documentId: string
  role: 'user' | 'assistant'
  text: string
  steps?: AgentMessageStep[]
  citations?: DocumentChatCitation[]
  agentId?: string | null
}) => invoke<AgentMessage>('append_agent_message', { input })

export const clearAgentMessages = (documentId: string, agentId?: string | null) =>
  invoke<number>('clear_agent_messages', {
    documentId,
    agentId: agentId ?? null,
  })

export const invokeMatchAgentIntents = (question: string) =>
  invoke<string[]>('match_agent_intents', { question })

export type AgentSlashCommandDto = {
  id: string
  name: string
  aliases: string[]
  labelKey: string
  hintKey: string
  scopes: string[]
  tools?: string[]
  recipeId?: string | null
  passArgs?: boolean
  defaultGoalKey?: string | null
}

export type ParsedAgentSlashDto =
  | { kind: 'none' }
  | { kind: 'unknown'; token: string }
  | {
      kind: 'ok'
      commandId: string
      name: string
      args: string
      forceTools: string[]
      recipeId?: string | null
      defaultGoalKey?: string | null
      passArgs: boolean
      labelKey: string
      hintKey: string
    }

export const listAgentSlashCommands = (scope?: string | null) =>
  invoke<AgentSlashCommandDto[]>('list_agent_slash_commands', {
    scope: scope ?? null,
  })

export const filterAgentSlashCommands = (
  query: string,
  scope: string,
  limit = 10,
) =>
  invoke<AgentSlashCommandDto[]>('filter_agent_slash_commands', {
    query,
    scope,
    limit,
  })

export const parseAgentSlash = (raw: string, scope: string) =>
  invoke<ParsedAgentSlashDto>('parse_agent_slash', { raw, scope })

export const parseHandoffGoalNative = (goal: string, fromAgentId: string) =>
  invoke<{ toAgentId: string; summary: string } | null>('parse_handoff_goal', {
    goal,
    fromAgentId,
  })

export const applyAgentOptimizeNative = (
  tools: string[],
  prefs: {
    maxSteps: number
    preferFast: boolean
    preferredTools: string[]
    disabledTools: string[]
    quietHours: boolean
    allowedTools?: string[]
  },
  hour?: number | null,
) => invoke<string[]>('apply_agent_optimize', { tools, prefs, hour: hour ?? null })

export const listAgentRolesUi = () => invoke('list_agent_roles_ui')
export const listAgentRecipesUi = () => invoke('list_agent_recipes_ui')
export const suggestFollowupRecipesUi = (
  okTools: string[],
  scope: string,
  enabledRoles: string[],
) =>
  invoke<string[]>('suggest_followup_recipes_ui', {
    okTools,
    scope,
    enabledRoles,
  })

export const buildAgentGoalChipsUi = (input: {
  analysis?: unknown
  tasks: unknown[]
  title?: string | null
  slovak?: boolean
}) =>
  invoke<string[]>('build_agent_goal_chips_ui', {
    analysis: input.analysis ?? null,
    tasks: input.tasks,
    title: input.title ?? null,
    slovak: input.slovak ?? false,
  })

export const stripAnswerMarkdownUi = (source: string) =>
  invoke<string>('strip_answer_markdown_ui', { source })

export const titleFromMarkdownUi = (markdown: string, fallback: string) =>
  invoke<string>('title_from_markdown_ui', { markdown, fallback })

export const pickCanvasTemplateIdUi = (goal: string) =>
  invoke<string>('pick_canvas_template_id_ui', { goal })

export type AgentBackendDigestSchedule = {
  enabled: boolean
  timeLocal: string
  period: string
  weekday: number
  lastRunDate: string
}

export type AgentBackendCustomRecipe = {
  id: string
  label: string
  tools: string[]
  documentPreferred?: boolean
  roleId?: string | null
}

export type AgentBackendPrefs = {
  enabled: boolean
  maxSteps: number
  preferFast: boolean
  preferredTools: string[]
  disabledTools: string[]
  digestSchedule?: AgentBackendDigestSchedule
  customRecipes?: AgentBackendCustomRecipe[]
  extras?: Record<string, unknown>
}

export const getAgentSchemaVersion = () => invoke<number>('get_agent_schema_version')

export type AgentBackendTeaching = {
  id: string
  text: string
  createdAt: number
  topic?: 'general' | 'grammar'
  agentId?: string
}

export type AgentBackendRun = {
  id: string
  scope: string
  documentId?: string | null
  goal: string
  stepsJson?: string | null
  answer?: string | null
  createdAt: number
  agentId?: string
}

export type AgentBackendRoleState = {
  agentId: string
  enabled: boolean
}

export const getAgentPrefs = () => invoke<AgentBackendPrefs>('get_agent_prefs')

export const setAgentPrefsBackend = (input: AgentBackendPrefs) =>
  invoke<AgentBackendPrefs>('set_agent_prefs', {
    input: {
      enabled: input.enabled,
      maxSteps: input.maxSteps,
      preferFast: input.preferFast,
      preferredTools: input.preferredTools,
      disabledTools: input.disabledTools,
      digestSchedule: input.digestSchedule ?? null,
      customRecipes: input.customRecipes ?? null,
      extras: input.extras ?? null,
    },
  })

export const listAgentRoleStates = () =>
  invoke<AgentBackendRoleState[]>('list_agent_role_states')

export const setAgentRoleStatesBackend = (roles: AgentBackendRoleState[]) =>
  invoke<AgentBackendRoleState[]>('set_agent_role_states', { input: { roles } })

export const listAgentTeachings = (agentId?: string | null) =>
  invoke<AgentBackendTeaching[]>('list_agent_teachings', {
    agentId: agentId ?? null,
  })

export const addAgentTeachingBackend = (
  text: string,
  topic?: 'general' | 'grammar',
  agentId?: string | null,
) =>
  invoke<AgentBackendTeaching>('add_agent_teaching', {
    text,
    topic: topic ?? null,
    agentId: agentId ?? null,
  })

export const removeAgentTeachingBackend = (id: string) =>
  invoke<boolean>('remove_agent_teaching', { id })

export const clearAgentTeachingsBackend = (agentId?: string | null) =>
  invoke<number>('clear_agent_teachings', { agentId: agentId ?? null })

export const appendAgentRun = (input: {
  scope: string
  documentId?: string | null
  goal: string
  stepsJson?: string | null
  answer?: string | null
  agentId?: string | null
}) => invoke<AgentBackendRun>('append_agent_run', { input })

export const listAgentRuns = (limit = 40, agentId?: string | null) =>
  invoke<AgentBackendRun[]>('list_agent_runs', {
    limit,
    agentId: agentId ?? null,
  })

export const getAgentDbPath = () => invoke<string | null>('get_agent_db_path')

export type AgentBackendHandoff = {
  id: string
  fromAgentId: string
  toAgentId: string
  documentId?: string | null
  summary: string
  payloadJson?: string | null
  status: 'pending' | 'acknowledged' | 'dismissed' | string
  createdAt: number
  updatedAt: number
}

export const sendAgentHandoff = (input: {
  fromAgentId: string
  toAgentId: string
  summary: string
  documentId?: string | null
  payloadJson?: string | null
}) =>
  invoke<AgentBackendHandoff>('send_agent_handoff', {
    input: {
      fromAgentId: input.fromAgentId,
      toAgentId: input.toAgentId,
      summary: input.summary,
      documentId: input.documentId ?? null,
      payloadJson: input.payloadJson ?? null,
    },
  })

export const listAgentHandoffs = (
  toAgentId: string,
  status?: string | null,
  limit = 24,
) =>
  invoke<AgentBackendHandoff[]>('list_agent_handoffs', {
    toAgentId,
    status: status ?? null,
    limit,
  })

export const setAgentHandoffStatus = (id: string, status: string) =>
  invoke<AgentBackendHandoff | null>('set_agent_handoff_status', { id, status })
