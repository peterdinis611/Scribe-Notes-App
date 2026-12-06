use crate::ast::{BinaryOp, Expr, UnaryOp};
use crate::builtins::{self, expand_range, list_to_matrix_if_nested};
use crate::error::{MathError, MathResult};
use crate::units::{LengthUnit, Quantity};
use crate::value::Value;
use crate::Scope;
use std::sync::Arc;

pub fn eval_expr(expr: &Expr, scope: &mut Scope) -> MathResult<Value> {
    match expr {
        Expr::Number(n) => Ok(Value::Number(*n)),
        Expr::StringLit(s) => Ok(Value::Symbolic(s.clone())),
        Expr::Ident(name) => {
            if let Some(v) = scope.get(name) {
                return Ok(v);
            }
            if let Some(v) = builtins::resolve_constant(name) {
                return Ok(v);
            }
            Err(MathError::new(format!("Undefined variable '{name}'")))
        }
        Expr::Quantity { magnitude, unit } => {
            let u = LengthUnit::parse(unit)
                .ok_or_else(|| MathError::new(format!("Unknown unit '{unit}'")))?;
            Ok(Value::Quantity(Quantity::new(*magnitude, u)))
        }
        Expr::Unary { op, expr } => {
            let v = eval_expr(expr, scope)?;
            match op {
                UnaryOp::Neg => v.neg(),
                UnaryOp::Pos => Ok(v),
            }
        }
        Expr::Binary { op, left, right } => {
            let l = eval_expr(left, scope)?;
            let r = eval_expr(right, scope)?;
            match op {
                BinaryOp::Add => l.add(&r),
                BinaryOp::Sub => l.sub(&r),
                BinaryOp::Mul => l.mul(&r),
                BinaryOp::Div => l.div(&r),
                BinaryOp::Pow => l.pow(&r),
            }
        }
        Expr::Range { start, end } => {
            let a = eval_expr(start, scope)?.as_f64()?;
            let b = eval_expr(end, scope)?.as_f64()?;
            expand_range(a, b)
        }
        Expr::Call { callee, args } => {
            // User function in scope?
            if let Some(Value::Function { params, body }) = scope.get(callee) {
                if params.len() != args.len() {
                    return Err(MathError::new(format!(
                        "Function '{callee}' expects {} argument(s), got {}",
                        params.len(),
                        args.len()
                    )));
                }
                let mut arg_vals = Vec::with_capacity(args.len());
                for a in args {
                    arg_vals.push(eval_expr(a, scope)?);
                }
                scope.push_frame();
                for (p, v) in params.iter().zip(arg_vals) {
                    scope.set(p, v);
                }
                let result = eval_expr(&body, scope);
                scope.pop_frame();
                return result;
            }

            let mut arg_vals = Vec::with_capacity(args.len());
            for a in args {
                arg_vals.push(eval_expr(a, scope)?);
            }
            if let Some(v) = builtins::call_builtin(callee, &arg_vals, scope)? {
                return Ok(v);
            }
            Err(MathError::new(format!("Unknown function '{callee}'")))
        }
        Expr::List(items) => {
            let mut vals = Vec::with_capacity(items.len());
            for item in items {
                vals.push(eval_expr(item, scope)?);
            }
            Ok(list_to_matrix_if_nested(vals))
        }
        Expr::Assign { name, value } => {
            let v = eval_expr(value, scope)?;
            scope.set(name, v.clone());
            Ok(v)
        }
        Expr::FuncDef { name, params, body } => {
            let f = Value::Function {
                params: params.clone(),
                body: Arc::new((**body).clone()),
            };
            scope.set(name, f.clone());
            Ok(f)
        }
        Expr::Block(stmts) => {
            let mut last = Value::Undefined;
            let mut last_non_fn: Option<Value> = None;
            for stmt in stmts {
                last = eval_expr(stmt, scope)?;
                if !matches!(last, Value::Function { .. }) {
                    last_non_fn = Some(last.clone());
                }
            }
            Ok(last_non_fn.unwrap_or(last))
        }
    }
}
