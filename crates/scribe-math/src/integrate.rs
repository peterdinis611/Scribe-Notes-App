//! Numeric definite integral via Simpson's rule (mirrors FE math-js helper).

use crate::error::{MathError, MathResult};

pub fn numeric_integrate<F>(mut fn_x: F, a: f64, b: f64, steps: usize) -> MathResult<f64>
where
    F: FnMut(f64) -> MathResult<f64>,
{
    if !a.is_finite() || !b.is_finite() {
        return Err(MathError::new("Integration bounds must be finite numbers"));
    }
    if a == b {
        return Ok(0.0);
    }
    let mut n = steps.max(2);
    if n % 2 == 1 {
        n += 1;
    }
    let h = (b - a) / n as f64;
    let mut sum = fn_x(a)? + fn_x(b)?;
    for i in 1..n {
        let x = a + i as f64 * h;
        let coeff = if i % 2 == 0 { 2.0 } else { 4.0 };
        sum += fn_x(x)? * coeff;
    }
    Ok((h / 3.0) * sum)
}
