/** Shared math evaluation contract — keep aligned with `crates/scribe-math`. */

export type MathEvaluation =
  | { ok: true; expression: string; result: string }
  | { ok: false; expression: string; error: string }

/** Wire shape returned by `evaluate_math_expression` (serde struct). */
export type NativeMathEvaluation = {
  ok: boolean
  expression: string
  result?: string | null
  error?: string | null
}

export function normalizeNativeMathEvaluation(raw: NativeMathEvaluation): MathEvaluation {
  if (raw.ok && raw.result != null) {
    return { ok: true, expression: raw.expression, result: raw.result }
  }
  return {
    ok: false,
    expression: raw.expression,
    error: raw.error?.trim() || 'Invalid expression',
  }
}
