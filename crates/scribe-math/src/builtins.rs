use crate::ast::Expr;
use crate::error::{MathError, MathResult};
use crate::integrate::numeric_integrate;
use crate::matrix;
use crate::parser;
use crate::symbolic;
use crate::value::Value;
use crate::Scope;
use std::f64::consts::{E, PI};
use std::sync::Arc;

pub fn resolve_constant(name: &str) -> Option<Value> {
    match name {
        "pi" | "PI" => Some(Value::Number(PI)),
        "e" | "E" => Some(Value::Number(E)),
        _ => None,
    }
}

pub fn call_builtin(
    name: &str,
    args: &[Value],
    scope: &mut Scope,
) -> MathResult<Option<Value>> {
    let result = match name {
        "sqrt" => Value::Number(unary(args)?.sqrt()),
        "sin" => Value::Number(unary(args)?.sin()),
        "cos" => Value::Number(unary(args)?.cos()),
        "tan" => Value::Number(unary(args)?.tan()),
        "asin" | "arcsin" => Value::Number(unary(args)?.asin()),
        "acos" | "arccos" => Value::Number(unary(args)?.acos()),
        "atan" | "arctan" => Value::Number(unary(args)?.atan()),
        "abs" => Value::Number(unary(args)?.abs()),
        "exp" => Value::Number(unary(args)?.exp()),
        "ln" => Value::Number(unary(args)?.ln()),
        "log" => {
            if args.len() == 1 {
                Value::Number(unary(args)?.log10())
            } else if args.len() == 2 {
                let n = args[0].as_f64()?;
                let base = args[1].as_f64()?;
                Value::Number(n.log(base))
            } else {
                return Err(MathError::new("log expects 1 or 2 arguments"));
            }
        }
        "floor" => Value::Number(unary(args)?.floor()),
        "ceil" => Value::Number(unary(args)?.ceil()),
        "round" => Value::Number(unary(args)?.round()),
        "min" => {
            ensure_min_args(name, args, 1)?;
            let mut m = args[0].as_f64()?;
            for a in &args[1..] {
                m = m.min(a.as_f64()?);
            }
            Value::Number(m)
        }
        "max" => {
            ensure_min_args(name, args, 1)?;
            let mut m = args[0].as_f64()?;
            for a in &args[1..] {
                m = m.max(a.as_f64()?);
            }
            Value::Number(m)
        }
        "fraction" => {
            ensure_args(name, args, 2)?;
            let num = args[0].as_f64()?;
            let den = args[1].as_f64()?;
            if num.fract() != 0.0 || den.fract() != 0.0 {
                return Err(MathError::new("fraction expects integer arguments"));
            }
            Value::rational(num as i64, den as i64)?
        }
        "det" => {
            ensure_args(name, args, 1)?;
            match &args[0] {
                Value::Matrix(rows) => matrix::det(rows)?,
                Value::List(rows) => {
                    let mut matrix_rows = Vec::new();
                    for row in rows {
                        match row {
                            Value::List(cells) => matrix_rows.push(cells.clone()),
                            Value::Matrix(inner) if inner.len() == 1 => {
                                matrix_rows.push(inner[0].clone())
                            }
                            other => {
                                // Row might be a single number list already flattened wrong —
                                // treat list-of-numbers as 1×n then fail square check in det
                                return Err(MathError::new(format!(
                                    "det expects a matrix, got {other}"
                                )));
                            }
                        }
                    }
                    matrix::det(&matrix_rows)?
                }
                _ => return Err(MathError::new("det expects a matrix")),
            }
        }
        "sum" => {
            ensure_args(name, args, 1)?;
            let nums = flatten_numeric(&args[0])?;
            Value::Number(nums.iter().sum())
        }
        "mean" => {
            ensure_args(name, args, 1)?;
            let nums = flatten_numeric(&args[0])?;
            if nums.is_empty() {
                return Err(MathError::new("mean of empty list"));
            }
            Value::Number(nums.iter().sum::<f64>() / nums.len() as f64)
        }
        "derivative" => {
            ensure_args(name, args, 2)?;
            let expr = value_as_string(&args[0])?;
            let var = value_as_string(&args[1])?;
            Value::Symbolic(symbolic::derivative_of_string(&expr, &var)?)
        }
        "simplify" => {
            ensure_args(name, args, 1)?;
            let expr = value_as_string(&args[0])?;
            Value::Symbolic(symbolic::simplify_string(&expr)?)
        }
        "integrate" => integrate_builtin(args, scope)?,
        _ => return Ok(None),
    };
    Ok(Some(result))
}

fn integrate_builtin(args: &[Value], scope: &mut Scope) -> MathResult<Value> {
    match args.len() {
        3 => {
            // integrate(f, a, b) where f is a function value
            let a = args[1].as_f64()?;
            let b = args[2].as_f64()?;
            match &args[0] {
                Value::Function { params, body } => {
                    if params.len() != 1 {
                        return Err(MathError::new(
                            "integrate(f, a, b) expects a unary function",
                        ));
                    }
                    let param = params[0].clone();
                    let body = Arc::clone(body);
                    let result = numeric_integrate(
                        |x| {
                            scope.push_frame();
                            scope.set(&param, Value::Number(x));
                            let v = crate::eval::eval_expr(&body, scope)?;
                            scope.pop_frame();
                            v.as_f64()
                        },
                        a,
                        b,
                        512,
                    )?;
                    Ok(Value::Number(result))
                }
                _ => Err(MathError::new(
                    "integrate(f, a, b) expects a function as first argument",
                )),
            }
        }
        4 | 5 => {
            // integrate("x^2", "x", a, b [, steps])
            let expr = value_as_string(&args[0])?;
            let var = value_as_string(&args[1])?;
            let a = args[2].as_f64()?;
            let b = args[3].as_f64()?;
            let steps = if args.len() == 5 {
                args[4].as_f64()?.round().max(2.0) as usize
            } else {
                512
            };
            let compiled = parser::parse(&expr)?;
            let result = numeric_integrate(
                |x| {
                    scope.push_frame();
                    scope.set(&var, Value::Number(x));
                    let v = crate::eval::eval_expr(&compiled, scope)?;
                    scope.pop_frame();
                    v.as_f64()
                },
                a,
                b,
                steps,
            )?;
            Ok(Value::Number(result))
        }
        _ => Err(MathError::new(
            "integrate expects (f, a, b) or (expr, var, a, b[, steps])",
        )),
    }
}

fn unary(args: &[Value]) -> MathResult<f64> {
    ensure_args("fn", args, 1)?;
    args[0].as_f64()
}

fn ensure_args(name: &str, args: &[Value], n: usize) -> MathResult<()> {
    if args.len() != n {
        return Err(MathError::new(format!(
            "{name} expects {n} argument(s), got {}",
            args.len()
        )));
    }
    Ok(())
}

fn ensure_min_args(name: &str, args: &[Value], n: usize) -> MathResult<()> {
    if args.len() < n {
        return Err(MathError::new(format!(
            "{name} expects at least {n} argument(s)"
        )));
    }
    Ok(())
}

fn value_as_string(v: &Value) -> MathResult<String> {
    match v {
        Value::Symbolic(s) => Ok(s.clone()),
        Value::Number(n) => Ok(crate::value::format_number(*n)),
        other => {
            // Identifiers / string literals arrive as Symbolic when from StringLit,
            // but StringLit eval produces Symbolic. Also allow displaying.
            let s = other.to_string();
            if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
                Ok(s[1..s.len() - 1].to_string())
            } else {
                Ok(s)
            }
        }
    }
}

fn flatten_numeric(v: &Value) -> MathResult<Vec<f64>> {
    match v {
        Value::List(items) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(flatten_numeric(item)?);
            }
            Ok(out)
        }
        Value::Matrix(rows) => {
            let mut out = Vec::new();
            for row in rows {
                for cell in row {
                    out.push(cell.as_f64()?);
                }
            }
            Ok(out)
        }
        other => Ok(vec![other.as_f64()?]),
    }
}

/// Materialize a range into a list of numbers (inclusive).
pub fn expand_range(start: f64, end: f64) -> MathResult<Value> {
    if start.fract() != 0.0 || end.fract() != 0.0 {
        return Err(MathError::new("Range bounds must be integers"));
    }
    let a = start as i64;
    let b = end as i64;
    let mut items = Vec::new();
    if a <= b {
        for i in a..=b {
            items.push(Value::Number(i as f64));
        }
    } else {
        for i in (b..=a).rev() {
            items.push(Value::Number(i as f64));
        }
    }
    Ok(Value::List(items))
}

pub fn list_to_matrix_if_nested(items: Vec<Value>) -> Value {
    if items
        .iter()
        .all(|v| matches!(v, Value::List(_) | Value::Matrix(_)))
    {
        let mut rows = Vec::new();
        for v in items {
            match v {
                Value::List(cells) => rows.push(cells),
                Value::Matrix(inner) if inner.len() == 1 => rows.push(inner[0].clone()),
                Value::Matrix(inner) => {
                    // Already a matrix nested oddly — flatten rows
                    for row in inner {
                        rows.push(row);
                    }
                }
                _ => unreachable!(),
            }
        }
        Value::Matrix(rows)
    } else {
        Value::List(items)
    }
}

#[allow(dead_code)]
pub fn function_value(params: Vec<String>, body: Expr) -> Value {
    Value::Function {
        params,
        body: Arc::new(body),
    }
}
