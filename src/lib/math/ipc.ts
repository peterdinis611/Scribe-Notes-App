import { invoke, isTauriRuntime } from '@/lib/tauri'
import {
  normalizeNativeMathEvaluation,
  type MathEvaluation,
  type NativeMathEvaluation,
} from '@/lib/math/types'

/** Evaluate via `scribe-math` (Tauri). Throws if IPC is unavailable. */
export async function evaluateMathExpressionNative(
  expression: string,
): Promise<MathEvaluation> {
  const raw = await invoke<NativeMathEvaluation>('evaluate_math_expression', {
    expression,
  })
  return normalizeNativeMathEvaluation(raw)
}

/** Compile-check via `scribe-math`. Returns the trimmed source on success. */
export async function compileMathExpressionNative(expression: string): Promise<string> {
  return invoke<string>('compile_math_expression', { expression })
}

export function canUseNativeMath(): boolean {
  return isTauriRuntime()
}
