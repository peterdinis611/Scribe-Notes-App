//! Compiled mathematical expressions for Scribe.
//!
//! Pure domain crate — no Tauri / DOM. FE still uses math.js in the editor;
//! this crate mirrors evaluate / compile for host, CLI, MCP, and offline use.
//!
//! ```
//! use scribe_math::{compile, evaluate, Scope};
//!
//! let result = evaluate("2 + 3 * 4");
//! assert!(result.ok);
//! assert_eq!(result.result.as_deref(), Some("14"));
//!
//! let expr = compile("x^2 + 1").unwrap();
//! let mut scope = Scope::new();
//! scope.set_number("x", 3.0);
//! assert_eq!(expr.evaluate(&mut scope).unwrap().to_string(), "10");
//! ```

mod ast;
mod builtins;
mod compile;
mod error;
mod eval;
mod integrate;
mod lexer;
mod matrix;
mod parser;
mod symbolic;
mod units;
mod value;

pub use compile::{compile, CompiledExpr, Scope};
pub use error::{MathError, MathResult};
pub use value::Value;

use serde::{Deserialize, Serialize};

/// Result of [`evaluate`], shaped like the FE `MathEvaluation` contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MathEvaluation {
    pub ok: bool,
    pub expression: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl MathEvaluation {
    pub fn success(expression: impl Into<String>, result: impl Into<String>) -> Self {
        Self {
            ok: true,
            expression: expression.into(),
            result: Some(result.into()),
            error: None,
        }
    }

    pub fn failure(expression: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            expression: expression.into(),
            result: None,
            error: Some(error.into()),
        }
    }
}

/// Evaluate an expression or multi-line script with a fresh scope.
pub fn evaluate(expression: &str) -> MathEvaluation {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return MathEvaluation::failure(trimmed, "Empty expression");
    }
    match compile(trimmed).and_then(|c| c.evaluate_default()) {
        Ok(value) => MathEvaluation::success(trimmed, value.to_string()),
        Err(err) => MathEvaluation::failure(trimmed, err.message),
    }
}

/// Evaluate with an existing scope (assignments / functions persist).
pub fn evaluate_with(expression: &str, scope: &mut Scope) -> MathEvaluation {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return MathEvaluation::failure(trimmed, "Empty expression");
    }
    match compile(trimmed).and_then(|c| c.evaluate(scope)) {
        Ok(value) => MathEvaluation::success(trimmed, value.to_string()),
        Err(err) => MathEvaluation::failure(trimmed, err.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_numeric_expressions() {
        let result = evaluate("2 + 3 * 4");
        assert!(result.ok);
        assert_eq!(result.result.as_deref(), Some("14"));
    }

    #[test]
    fn evaluates_sqrt_and_trig() {
        let sqrt = evaluate("sqrt(9)");
        assert!(sqrt.ok);
        assert_eq!(sqrt.result.as_deref(), Some("3"));

        let trig = evaluate("sin(pi / 2)");
        assert!(trig.ok);
        assert_eq!(trig.result.as_deref(), Some("1"));
    }

    #[test]
    fn evaluates_units_matrices_fractions() {
        let units = evaluate("5 cm + 2 mm");
        assert!(units.ok, "{units:?}");
        let text = units.result.unwrap();
        assert!(text.contains("cm"), "{text}");

        let matrix = evaluate("det([[1, 2], [3, 4]])");
        assert!(matrix.ok, "{matrix:?}");
        assert_eq!(matrix.result.as_deref(), Some("-2"));

        let fraction = evaluate("fraction(1, 3) + fraction(1, 6)");
        assert!(fraction.ok, "{fraction:?}");
        assert_eq!(fraction.result.as_deref(), Some("1/2"));
    }

    #[test]
    fn evaluates_multiline_scripts() {
        let result = evaluate("a = 2\nb = 8\na^b");
        assert!(result.ok, "{result:?}");
        assert_eq!(result.result.as_deref(), Some("256"));
    }

    #[test]
    fn evaluates_symbolic_derivative_and_simplify() {
        let derivative = evaluate("derivative(\"x^2 + 3x\", \"x\")");
        assert!(derivative.ok, "{derivative:?}");
        let d = derivative.result.unwrap();
        assert!(d.contains('x'), "{d}");

        let simplified = evaluate("simplify(\"(x^2 + 2x)/x\")");
        assert!(simplified.ok, "{simplified:?}");
        let s = simplified.result.unwrap();
        assert!(s.contains('x'), "{s}");
    }

    #[test]
    fn integrates_numerically() {
        let via_fn = evaluate("f(x) = x^2\nintegrate(f, 0, 1)");
        assert!(via_fn.ok, "{via_fn:?}");
        let n: f64 = via_fn.result.unwrap().parse().unwrap();
        assert!((n - 1.0 / 3.0).abs() < 1e-5, "{n}");

        let via_string = evaluate("integrate(\"x^2\", \"x\", 0, 1)");
        assert!(via_string.ok, "{via_string:?}");
        let n: f64 = via_string.result.unwrap().parse().unwrap();
        assert!((n - 1.0 / 3.0).abs() < 1e-5, "{n}");
    }

    #[test]
    fn sums_ranges() {
        let result = evaluate("sum(1:10)");
        assert!(result.ok, "{result:?}");
        assert_eq!(result.result.as_deref(), Some("55"));
    }

    #[test]
    fn mean_of_list() {
        let result = evaluate("mean([2, 4, 4, 6])");
        assert!(result.ok, "{result:?}");
        assert_eq!(result.result.as_deref(), Some("4"));
    }

    #[test]
    fn rejects_empty_and_invalid() {
        let empty = evaluate("   ");
        assert!(!empty.ok);
        assert_eq!(empty.error.as_deref(), Some("Empty expression"));

        let bad = evaluate("2 +* 3");
        assert!(!bad.ok);
    }

    #[test]
    fn compile_once_evaluate_many() {
        let expr = compile("x^2 + 1").unwrap();
        let mut scope = Scope::new();
        scope.set_number("x", 3.0);
        assert_eq!(expr.evaluate(&mut scope).unwrap().to_string(), "10");
        scope.set_number("x", 0.0);
        assert_eq!(expr.evaluate(&mut scope).unwrap().to_string(), "1");
    }
}
