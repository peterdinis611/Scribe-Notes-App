import { describe, expect, it } from 'vitest'
import { normalizeNativeMathEvaluation } from '@/lib/math'

describe('normalizeNativeMathEvaluation', () => {
  it('maps successful native payloads', () => {
    expect(
      normalizeNativeMathEvaluation({
        ok: true,
        expression: '2 + 2',
        result: '4',
      }),
    ).toEqual({ ok: true, expression: '2 + 2', result: '4' })
  })

  it('maps failed native payloads', () => {
    expect(
      normalizeNativeMathEvaluation({
        ok: false,
        expression: '2 +*',
        error: 'Unexpected token',
      }),
    ).toEqual({ ok: false, expression: '2 +*', error: 'Unexpected token' })
  })

  it('fills a default error when missing', () => {
    expect(
      normalizeNativeMathEvaluation({
        ok: true,
        expression: 'x',
        result: null,
      }),
    ).toEqual({ ok: false, expression: 'x', error: 'Invalid expression' })
  })
})
