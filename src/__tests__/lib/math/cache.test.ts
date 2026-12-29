import { describe, expect, it } from 'vitest'
import {
  clearMathEvaluationCache,
  getCachedMathEvaluation,
  setCachedMathEvaluation,
} from '@/lib/math'

describe('math evaluation cache', () => {
  it('stores and returns evaluations by trimmed expression', () => {
    clearMathEvaluationCache()
    const value = { ok: true as const, expression: '2+2', result: '4' }
    setCachedMathEvaluation('  2+2  ', value)
    expect(getCachedMathEvaluation('2+2')).toEqual(value)
    expect(getCachedMathEvaluation(' 2+2 ')).toEqual(value)
  })
})
