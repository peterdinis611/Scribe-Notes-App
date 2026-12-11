import type { MathEvaluation } from '@/lib/math/types'

const MAX_ENTRIES = 256
const cache = new Map<string, MathEvaluation>()

function touch(key: string, value: MathEvaluation): MathEvaluation {
  cache.delete(key)
  cache.set(key, value)
  while (cache.size > MAX_ENTRIES) {
    const oldest = cache.keys().next().value
    if (oldest === undefined) break
    cache.delete(oldest)
  }
  return value
}

export function getCachedMathEvaluation(expression: string): MathEvaluation | undefined {
  const key = expression.trim()
  if (!key) return undefined
  const hit = cache.get(key)
  if (!hit) return undefined
  return touch(key, hit)
}

export function setCachedMathEvaluation(
  expression: string,
  evaluation: MathEvaluation,
): MathEvaluation {
  const key = expression.trim()
  if (!key) return evaluation
  return touch(key, evaluation)
}

export function clearMathEvaluationCache(): void {
  cache.clear()
}
