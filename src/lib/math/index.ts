/**
 * Math evaluate / compile for the FE.
 *
 * - Sync path: math.js (`evaluateMathExpression`) for TipTap node views + tests
 * - Native path: `scribe-math` over Tauri (`evaluateMathExpressionNative`)
 * - Prefer native when the webview bridge is up (`evaluateMathExpressionPreferNative`)
 */

export type { MathEvaluation, NativeMathEvaluation } from '@/lib/math/types'
export { normalizeNativeMathEvaluation } from '@/lib/math/types'

export {
  canUseNativeMath,
  compileMathExpressionNative,
  evaluateMathExpressionNative,
} from '@/lib/math/ipc'

export {
  evaluateMathExpression,
  formatMathResult,
  unwrapMathResult,
  MATH_JS_EXAMPLES,
  MATH_EXAMPLES,
  math,
} from '@/lib/editor/math-js'

import { evaluateMathExpression } from '@/lib/editor/math-js'
import { canUseNativeMath, evaluateMathExpressionNative } from '@/lib/math/ipc'
import type { MathEvaluation } from '@/lib/math/types'

/**
 * Prefer Rust `scribe-math` in Tauri; fall back to math.js on IPC failure
 * or when running outside the webview (Vite browser / unit tests).
 */
export async function evaluateMathExpressionPreferNative(
  expression: string,
): Promise<MathEvaluation> {
  if (!canUseNativeMath()) {
    return evaluateMathExpression(expression)
  }
  try {
    return await evaluateMathExpressionNative(expression)
  } catch {
    return evaluateMathExpression(expression)
  }
}
