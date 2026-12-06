use crate::error::{MathError, MathResult};
use crate::value::Value;

pub fn det(matrix: &[Vec<Value>]) -> MathResult<Value> {
    let n = matrix.len();
    if n == 0 {
        return Err(MathError::new("Empty matrix"));
    }
    for row in matrix {
        if row.len() != n {
            return Err(MathError::new("det requires a square matrix"));
        }
    }

    let mut a: Vec<Vec<f64>> = Vec::with_capacity(n);
    for row in matrix {
        let mut r = Vec::with_capacity(n);
        for cell in row {
            r.push(cell.as_f64()?);
        }
        a.push(r);
    }

    Ok(Value::Number(determinant(&mut a)))
}

fn determinant(a: &mut [Vec<f64>]) -> f64 {
    let n = a.len();
    if n == 1 {
        return a[0][0];
    }
    if n == 2 {
        return a[0][0] * a[1][1] - a[0][1] * a[1][0];
    }

    let mut sign = 1.0;
    let mut det = 1.0;
    for i in 0..n {
        let mut pivot = i;
        for r in i..n {
            if a[r][i].abs() > a[pivot][i].abs() {
                pivot = r;
            }
        }
        if a[pivot][i].abs() < 1e-15 {
            return 0.0;
        }
        if pivot != i {
            a.swap(i, pivot);
            sign = -sign;
        }
        let pivot_val = a[i][i];
        det *= pivot_val;
        for r in (i + 1)..n {
            let factor = a[r][i] / pivot_val;
            for c in i..n {
                a[r][c] -= factor * a[i][c];
            }
        }
    }
    det * sign
}

pub fn format_matrix(rows: &[Vec<Value>]) -> String {
    let inner: Vec<String> = rows
        .iter()
        .map(|row| {
            let cells: Vec<String> = row.iter().map(|v| v.to_string()).collect();
            format!("[{}]", cells.join(", "))
        })
        .collect();
    format!("[{}]", inner.join(", "))
}
