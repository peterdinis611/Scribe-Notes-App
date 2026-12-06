//! Math evaluate / compile — canonical logic in `scribe-math`.

#[tauri::command]
pub fn evaluate_math_expression(expression: String) -> crate::math::MathEvaluation {
    crate::math::evaluate(&expression)
}

#[tauri::command]
pub fn compile_math_expression(expression: String) -> Result<String, String> {
    crate::math::compile(&expression)
        .map(|c| c.source)
        .map_err(|e| e.message)
}
