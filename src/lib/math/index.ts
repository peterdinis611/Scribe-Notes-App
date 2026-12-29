/**
 * Math evaluate / compile for the FE.
 *
 * In Tauri, `scribe-math` is canonical (IPC + result cache).
 * math.js remains the offline / unit-test / Vite-browser fallback.
 */

export type { MathEvaluation, NativeMathEvaluation } from '@/lib/math/types'
export { normalizeNativeMathEvaluation } from '@/lib/math/types'

export {
  canUseNativeMath,
  compileMathExpressionNative,
  evaluateMathExpressionNative,
} from '@/lib/math/ipc'

export {
  getCachedMathEvaluation,
  setCachedMathEvaluation,
  clearMathEvaluationCache,
} from '@/lib/math/cache'

export {
  evaluateMathExpression as evaluateMathExpressionLocal,
  formatMathResult,
  unwrapMathResult,
  MATH_JS_EXAMPLES,
  MATH_EXAMPLES,
  math,
} from '@/lib/editor/math-js'

import { evaluateMathExpression as evaluateLocal } from '@/lib/editor/math-js'
import {
  getCachedMathEvaluation,
  setCachedMathEvaluation,
} from '@/lib/math/cache'
import { canUseNativeMath, evaluateMathExpressionNative } from '@/lib/math/ipc'
import type { MathEvaluation } from '@/lib/math/types'

/**
 * Sync evaluate: cache → native-unavailable local math.js.
 * TipTap first paint uses this; Tauri fills via PreferNative / cache.
 */
export function evaluateMathExpression(expression: string): MathEvaluation {
  const cached = getCachedMathEvaluation(expression)
  if (cached) return cached
  return evaluateLocal(expression)
}

/**
 * Prefer Rust `scribe-math` in Tauri; fall back to math.js on IPC failure
 * or when running outside the webview (Vite browser / unit tests).
 * Successful native results are cached for sync TipTap paints.
 */
export async function evaluateMathExpressionPreferNative(
  expression: string,
): Promise<MathEvaluation> {
  if (!canUseNativeMath()) {
    return evaluateLocal(expression)
  }
  try {
    const native = await evaluateMathExpressionNative(expression)
    return setCachedMathEvaluation(expression, native)
  } catch {
    return evaluateLocal(expression)
  }
}
