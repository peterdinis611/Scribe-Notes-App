//! Lightweight symbolic derivative + simplify on AST.

use crate::ast::{BinaryOp, Expr, UnaryOp};
use crate::error::{MathError, MathResult};
use crate::parser;

pub fn derivative_of_string(expr: &str, var: &str) -> MathResult<String> {
    let ast = parser::parse(expr)?;
    let d = differentiate(&ast, var)?;
    Ok(format_expr(&simplify(&d)))
}

pub fn simplify_string(expr: &str) -> MathResult<String> {
    let ast = parser::parse(expr)?;
    Ok(format_expr(&simplify(&ast)))
}

pub fn differentiate(expr: &Expr, var: &str) -> MathResult<Expr> {
    Ok(match expr {
        Expr::Number(_) | Expr::Quantity { .. } | Expr::StringLit(_) => Expr::Number(0.0),
        Expr::Ident(name) => {
            if name == var {
                Expr::Number(1.0)
            } else {
                Expr::Number(0.0)
            }
        }
        Expr::Unary { op, expr } => match op {
            UnaryOp::Neg => Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(differentiate(expr, var)?),
            },
            UnaryOp::Pos => differentiate(expr, var)?,
        },
        Expr::Binary { op, left, right } => match op {
            BinaryOp::Add => Expr::Binary {
                op: BinaryOp::Add,
                left: Box::new(differentiate(left, var)?),
                right: Box::new(differentiate(right, var)?),
            },
            BinaryOp::Sub => Expr::Binary {
                op: BinaryOp::Sub,
                left: Box::new(differentiate(left, var)?),
                right: Box::new(differentiate(right, var)?),
            },
            BinaryOp::Mul => {
                // product rule: u'v + uv'
                Expr::Binary {
                    op: BinaryOp::Add,
                    left: Box::new(Expr::Binary {
                        op: BinaryOp::Mul,
                        left: Box::new(differentiate(left, var)?),
                        right: right.clone(),
                    }),
                    right: Box::new(Expr::Binary {
                        op: BinaryOp::Mul,
                        left: left.clone(),
                        right: Box::new(differentiate(right, var)?),
                    }),
                }
            }
            BinaryOp::Div => {
                // (u'v - uv') / v^2
                let num = Expr::Binary {
                    op: BinaryOp::Sub,
                    left: Box::new(Expr::Binary {
                        op: BinaryOp::Mul,
                        left: Box::new(differentiate(left, var)?),
                        right: right.clone(),
                    }),
                    right: Box::new(Expr::Binary {
                        op: BinaryOp::Mul,
                        left: left.clone(),
                        right: Box::new(differentiate(right, var)?),
                    }),
                };
                let den = Expr::Binary {
                    op: BinaryOp::Pow,
                    left: right.clone(),
                    right: Box::new(Expr::Number(2.0)),
                };
                Expr::Binary {
                    op: BinaryOp::Div,
                    left: Box::new(num),
                    right: Box::new(den),
                }
            }
            BinaryOp::Pow => {
                // d/dx [u^n] for constant n: n * u^(n-1) * u'
                if let Expr::Number(n) = right.as_ref() {
                    let coeff = Expr::Binary {
                        op: BinaryOp::Mul,
                        left: Box::new(Expr::Number(*n)),
                        right: Box::new(Expr::Binary {
                            op: BinaryOp::Pow,
                            left: left.clone(),
                            right: Box::new(Expr::Number(n - 1.0)),
                        }),
                    };
                    Expr::Binary {
                        op: BinaryOp::Mul,
                        left: Box::new(coeff),
                        right: Box::new(differentiate(left, var)?),
                    }
                } else {
                    return Err(MathError::new(
                        "Symbolic derivative of variable exponents is not supported",
                    ));
                }
            }
        },
        Expr::Call { callee, args } => {
            // Chain rule for common unary functions
            if args.len() == 1 {
                let u = &args[0];
                let du = differentiate(u, var)?;
                let outer = match callee.as_str() {
                    "sin" => Expr::Call {
                        callee: "cos".into(),
                        args: vec![u.clone()],
                    },
                    "cos" => Expr::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(Expr::Call {
                            callee: "sin".into(),
                            args: vec![u.clone()],
                        }),
                    },
                    "exp" => Expr::Call {
                        callee: "exp".into(),
                        args: vec![u.clone()],
                    },
                    "ln" | "log" => Expr::Binary {
                        op: BinaryOp::Div,
                        left: Box::new(Expr::Number(1.0)),
                        right: Box::new(u.clone()),
                    },
                    "sqrt" => Expr::Binary {
                        op: BinaryOp::Div,
                        left: Box::new(Expr::Number(1.0)),
                        right: Box::new(Expr::Binary {
                            op: BinaryOp::Mul,
                            left: Box::new(Expr::Number(2.0)),
                            right: Box::new(Expr::Call {
                                callee: "sqrt".into(),
                                args: vec![u.clone()],
                            }),
                        }),
                    },
                    _ => {
                        return Err(MathError::new(format!(
                            "Cannot differentiate function '{callee}'"
                        )));
                    }
                };
                Expr::Binary {
                    op: BinaryOp::Mul,
                    left: Box::new(outer),
                    right: Box::new(du),
                }
            } else {
                return Err(MathError::new(format!(
                    "Cannot differentiate call '{callee}'"
                )));
            }
        }
        Expr::List(_)
        | Expr::Range { .. }
        | Expr::Assign { .. }
        | Expr::FuncDef { .. }
        | Expr::Block(_) => {
            return Err(MathError::new(
                "Cannot differentiate this expression form",
            ));
        }
    })
}

pub fn simplify(expr: &Expr) -> Expr {
    match expr {
        Expr::Unary { op, expr } => {
            let inner = simplify(expr);
            match (op, &inner) {
                (UnaryOp::Pos, e) => e.clone(),
                (UnaryOp::Neg, Expr::Number(n)) => Expr::Number(-n),
                (UnaryOp::Neg, Expr::Unary { op: UnaryOp::Neg, expr }) => simplify(expr),
                _ => Expr::Unary {
                    op: *op,
                    expr: Box::new(inner),
                },
            }
        }
        Expr::Binary { op, left, right } => {
            let l = simplify(left);
            let r = simplify(right);
            match (op, &l, &r) {
                (BinaryOp::Add, Expr::Number(a), Expr::Number(b)) => Expr::Number(a + b),
                (BinaryOp::Sub, Expr::Number(a), Expr::Number(b)) => Expr::Number(a - b),
                (BinaryOp::Mul, Expr::Number(a), Expr::Number(b)) => Expr::Number(a * b),
                (BinaryOp::Div, Expr::Number(a), Expr::Number(b)) if *b != 0.0 => {
                    Expr::Number(a / b)
                }
                (BinaryOp::Pow, Expr::Number(a), Expr::Number(b)) => Expr::Number(a.powf(*b)),

                (BinaryOp::Add, Expr::Number(0.0), x) | (BinaryOp::Add, x, Expr::Number(0.0)) => {
                    x.clone()
                }
                (BinaryOp::Sub, x, Expr::Number(0.0)) => x.clone(),
                (BinaryOp::Mul, Expr::Number(1.0), x) | (BinaryOp::Mul, x, Expr::Number(1.0)) => {
                    x.clone()
                }
                (BinaryOp::Mul, Expr::Number(0.0), _) | (BinaryOp::Mul, _, Expr::Number(0.0)) => {
                    Expr::Number(0.0)
                }
                (BinaryOp::Div, x, Expr::Number(1.0)) => x.clone(),
                (BinaryOp::Pow, x, Expr::Number(1.0)) => x.clone(),
                (BinaryOp::Pow, _, Expr::Number(0.0)) => Expr::Number(1.0),

                // (x^2 + 2x)/x → x + 2  (simple cancel when dividing sum by factor)
                (BinaryOp::Div, Expr::Binary { op: BinaryOp::Add, left: a, right: b }, divisor) => {
                    let da = try_divide(a, divisor);
                    let db = try_divide(b, divisor);
                    match (da, db) {
                        (Some(xa), Some(xb)) => simplify(&Expr::Binary {
                            op: BinaryOp::Add,
                            left: Box::new(xa),
                            right: Box::new(xb),
                        }),
                        _ => Expr::Binary {
                            op: *op,
                            left: Box::new(l),
                            right: Box::new(r),
                        },
                    }
                }
                // x/x → 1, (c*x)/x → c
                (BinaryOp::Div, num, den) if expr_eq(num, den) => Expr::Number(1.0),

                _ => Expr::Binary {
                    op: *op,
                    left: Box::new(l),
                    right: Box::new(r),
                },
            }
        }
        Expr::Call { callee, args } => Expr::Call {
            callee: callee.clone(),
            args: args.iter().map(simplify).collect(),
        },
        other => other.clone(),
    }
}

fn try_divide(numer: &Expr, denom: &Expr) -> Option<Expr> {
    let numer = simplify(numer);
    let denom = simplify(denom);
    if expr_eq(&numer, &denom) {
        return Some(Expr::Number(1.0));
    }
    if let Expr::Binary {
        op: BinaryOp::Mul,
        left,
        right,
    } = &numer
    {
        if expr_eq(left, &denom) {
            return Some(simplify(right));
        }
        if expr_eq(right, &denom) {
            return Some(simplify(left));
        }
    }
    // c*x / x
    if let Expr::Binary {
        op: BinaryOp::Mul,
        left,
        right,
    } = &numer
    {
        if matches!(left.as_ref(), Expr::Number(_)) && expr_eq(right, &denom) {
            return Some(simplify(left));
        }
        if matches!(right.as_ref(), Expr::Number(_)) && expr_eq(left, &denom) {
            return Some(simplify(right));
        }
    }
    // x^n / x → x^(n-1)
    if let Expr::Binary {
        op: BinaryOp::Pow,
        left,
        right,
    } = &numer
    {
        if expr_eq(left, &denom) {
            if let Expr::Number(n) = right.as_ref() {
                return Some(simplify(&Expr::Binary {
                    op: BinaryOp::Pow,
                    left: left.clone(),
                    right: Box::new(Expr::Number(n - 1.0)),
                }));
            }
        }
    }
    None
}

fn expr_eq(a: &Expr, b: &Expr) -> bool {
    a == b
}

pub fn format_expr(expr: &Expr) -> String {
    format_prec(expr, 0)
}

fn format_prec(expr: &Expr, parent_prec: u8) -> String {
    match expr {
        Expr::Number(n) => crate::value::format_number(*n),
        Expr::Ident(name) => name.clone(),
        Expr::StringLit(s) => format!("\"{s}\""),
        Expr::Quantity { magnitude, unit } => {
            format!("{} {unit}", crate::value::format_number(*magnitude))
        }
        Expr::Unary { op, expr } => {
            let inner = format_prec(expr, 3);
            match op {
                UnaryOp::Neg => format!("-{inner}"),
                UnaryOp::Pos => inner,
            }
        }
        Expr::Binary { op, left, right } => {
            let prec = match op {
                BinaryOp::Add | BinaryOp::Sub => 1,
                BinaryOp::Mul | BinaryOp::Div => 2,
                BinaryOp::Pow => 3,
            };
            let op_s = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Pow => "^",
            };
            // Implicit 3x style for number * ident
            let body = if *op == BinaryOp::Mul {
                if let (Expr::Number(n), Expr::Ident(name)) = (left.as_ref(), right.as_ref()) {
                    format!("{}{name}", crate::value::format_number(*n))
                } else if let (Expr::Ident(name), Expr::Number(n)) = (left.as_ref(), right.as_ref())
                {
                    format!("{name}*{}", crate::value::format_number(*n))
                } else {
                    format!(
                        "{} {} {}",
                        format_prec(left, prec),
                        op_s,
                        format_prec(right, prec)
                    )
                }
            } else {
                format!(
                    "{} {} {}",
                    format_prec(left, prec),
                    op_s,
                    format_prec(right, if *op == BinaryOp::Pow { prec } else { prec })
                )
            };
            if prec < parent_prec {
                format!("({body})")
            } else {
                body
            }
        }
        Expr::Call { callee, args } => {
            let parts: Vec<String> = args.iter().map(|a| format_prec(a, 0)).collect();
            format!("{callee}({})", parts.join(", "))
        }
        Expr::List(items) => {
            let parts: Vec<String> = items.iter().map(|a| format_prec(a, 0)).collect();
            format!("[{}]", parts.join(", "))
        }
        Expr::Range { start, end } => {
            format!("{}:{}", format_prec(start, 0), format_prec(end, 0))
        }
        Expr::Assign { name, value } => format!("{name} = {}", format_prec(value, 0)),
        Expr::FuncDef { name, params, body } => {
            format!("{name}({}) = {}", params.join(", "), format_prec(body, 0))
        }
        Expr::Block(stmts) => {
            let parts: Vec<String> = stmts.iter().map(|s| format_prec(s, 0)).collect();
            parts.join("\n")
        }
    }
}
