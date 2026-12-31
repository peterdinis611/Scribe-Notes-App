import { describe, expect, it, vi } from 'vitest'
import {
  applyAgentOptimize,
  createTeaching,
  normalizeAgentPrefs,
  teachingsToMemoryContext,
  DEFAULT_AGENT_PREFS,
} from '@/lib/library/agent-prefs'
import { planAgentGoal, runAgentGoal } from '@/lib/library/agent'
import { invokeMatchAgentIntents } from '@/lib/db/api'

vi.mock('@/lib/db/api', () => ({
  invokeMatchAgentIntents: vi.fn(async () => {
    throw new Error('no tauri')
  }),
  invokeMatchDocumentChatIntent: vi.fn(async () => null),
}))

vi.mock('@/lib/db/nlp-api', () => ({
  nlpPlanAgentGoal: vi.fn(async () => {
    throw new Error('no nlp')
  }),
  nlpAgentDocumentBrief: vi.fn(async () => ({
    goal: '',
    tools: [],
    sections: [],
    answer: '',
    count: 0,
    source: 'python',
  })),
}))

vi.mock('@/lib/library/library-chat', async () => {
  const actual = await vi.importActual<typeof import('@/lib/library/library-chat')>(
    '@/lib/library/library-chat',
  )
  return {
    ...actual,
    askLibrary: vi.fn(async () => ({ answer: 'library hit', citations: [] })),
    askDocument: vi.fn(async () => ({ answer: 'doc hit', citations: [] })),
    runDocumentChatAction: vi.fn(async (_id: string, action: string) => ({
      answer: `action:${action}`,
      citations: [],
    })),
  }
})

describe('normalizeAgentPrefs / teach', () => {
  it('defaults enabled with max 3 steps', () => {
    const prefs = normalizeAgentPrefs({})
    expect(prefs.enabled).toBe(true)
    expect(prefs.maxSteps).toBe(3)
    expect(prefs.preferFast).toBe(true)
    expect(prefs.teachings).toEqual([])
  })

  it('defaults digest spawn + autorun off, and registers wave-3 tools', async () => {
    const prefs = normalizeAgentPrefs({})
    expect(prefs.digestWriteMode).toBe('spawn')
    expect(prefs.autoApplyOnSave).toBe('off')
    expect(normalizeAgentPrefs({ digestWriteMode: 'append_journal' }).digestWriteMode).toBe(
      'append_journal',
    )
    expect(normalizeAgentPrefs({ autoApplyOnSave: 'section' }).autoApplyOnSave).toBe('section')
    const { AGENT_TOOL_IDS } = await import('@/lib/library/agent-prefs')
    for (const id of ['translate', 'timeline', 'research_pack', 'export_snippet'] as const) {
      expect(AGENT_TOOL_IDS).toContain(id)
    }
  })

  it('accepts maxSteps up to 6', () => {
    expect(normalizeAgentPrefs({ maxSteps: 6 }).maxSteps).toBe(6)
    expect(normalizeAgentPrefs({ maxSteps: 4 }).maxSteps).toBe(4)
    expect(normalizeAgentPrefs({ maxSteps: 99 }).maxSteps).toBe(3)
  })

  it('creates and injects teachings', () => {
    const teaching = createTeaching('Prefer Slovak answers')
    expect(teaching?.text).toBe('Prefer Slovak answers')
    const ctx = teachingsToMemoryContext([teaching!])
    expect(ctx[0].text).toContain('Prefer Slovak answers')
  })

  it('injects grammar teachings in a dedicated block', () => {
    const grammar = createTeaching('Prefer -ise endings', { topic: 'grammar' })
    const general = createTeaching('Focus on deadlines')
    const ctx = teachingsToMemoryContext([grammar!, general!])
    expect(ctx[0].text).toContain('Grammar & spelling preferences')
    expect(ctx[0].text).toContain('Prefer -ise endings')
    expect(ctx[0].text).toContain('Standing instructions')
    expect(ctx[0].text).toContain('Focus on deadlines')
  })

  it('can inject grammar teachings only', () => {
    const grammar = createTeaching('Keep product names capitalized', { topic: 'grammar' })
    const general = createTeaching('Answer in Slovak')
    const ctx = teachingsToMemoryContext([grammar!, general!], { grammarOnly: true })
    expect(ctx[0].text).toContain('Keep product names capitalized')
    expect(ctx[0].text).not.toContain('Answer in Slovak')
  })

  it('scopes teachings by specialist agentId', () => {
    const shared = createTeaching('Be concise', { agentId: 'general' })
    const librarian = createTeaching('Cite sources', { agentId: 'librarian' })
    const meeting = createTeaching('Action items only', { agentId: 'meeting' })
    const ctx = teachingsToMemoryContext([shared!, librarian!, meeting!], {
      agentId: 'librarian',
    })
    expect(ctx[0].text).toContain('Cite sources')
    expect(ctx[0].text).toContain('Be concise')
    expect(ctx[0].text).not.toContain('Action items only')
  })
})

describe('applyAgentOptimize', () => {
  it('caps steps and drops heavy tools when preferFast', () => {
    const tools = applyAgentOptimize(['summarize', 'similar', 'flashcards', 'style'], {
      maxSteps: 2,
      preferFast: true,
      preferredTools: [],
      disabledTools: [],
      quietHours: false,
    })
    expect(tools).toEqual(['summarize'])
  })

  it('drops research_pack and timeline when preferFast', () => {
    const tools = applyAgentOptimize(['summarize', 'research_pack', 'timeline', 'translate'], {
      maxSteps: 4,
      preferFast: true,
      preferredTools: [],
      disabledTools: [],
      quietHours: false,
    })
    expect(tools).toEqual(['summarize', 'translate'])
  })

  it('boosts preferred and removes disabled', () => {
    const tools = applyAgentOptimize(['summarize', 'tasks', 'outline'], {
      maxSteps: 3,
      preferFast: false,
      preferredTools: ['tasks'],
      disabledTools: ['outline'],
      quietHours: false,
    })
    expect(tools[0]).toBe('tasks')
    expect(tools).not.toContain('outline')
  })
})

describe('agent runtime prefs', () => {
  it('refuses to run when disabled', async () => {
    await expect(
      planAgentGoal('Summarize', 'document', 'doc-1', {
        ...DEFAULT_AGENT_PREFS,
        enabled: false,
      }),
    ).rejects.toThrow('agent.disabled')
  })

  it('respects maxSteps=1', async () => {
    vi.mocked(invokeMatchAgentIntents).mockResolvedValueOnce([
      'summarize',
      'similar',
      'flashcards',
    ])
    const plan = await planAgentGoal(
      'Summarize and find related notes plus flashcards',
      'document',
      'doc-1',
      { ...DEFAULT_AGENT_PREFS, maxSteps: 1, askWhenUncertain: false, preferFast: false },
    )
    expect(plan.tools).toHaveLength(1)
    expect(plan.tools[0]).toBe('summarize')
  })

  it('asks when uncertain instead of guessing', async () => {
    const plan = await planAgentGoal('What themes appear?', 'library', null, {
      ...DEFAULT_AGENT_PREFS,
      askWhenUncertain: true,
    })
    expect(plan.needsClarification).toBe(true)
    expect(plan.tools).toEqual([])
  })

  it('passes teachings into document answer context', async () => {
    const { askDocument } = await import('@/lib/library/library-chat')
    await runAgentGoal('What is this about?', 'document', 'doc-1', [], {
      ...DEFAULT_AGENT_PREFS,
      askWhenUncertain: false,
      teachings: [{ id: 't1', text: 'Focus on deadlines', createdAt: 1 }],
    })
    expect(askDocument).toHaveBeenCalled()
    const call = vi.mocked(askDocument).mock.calls.at(-1)
    const context = call?.[2] as Array<{ text: string }>
    expect(context.some((item) => item.text.includes('Focus on deadlines'))).toBe(true)
  })
})
