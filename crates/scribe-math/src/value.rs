use crate::ast::Expr;
use crate::error::{MathError, MathResult};
use crate::matrix;
use crate::units::Quantity;
use std::fmt;
use std::sync::Arc;

/// Runtime value produced by evaluation.
#[derive(Debug, Clone)]
pub enum Value {
    Number(f64),
    Rational {
        num: i64,
        den: i64,
    },
    Quantity(Quantity),
    Matrix(Vec<Vec<Value>>),
    /// Homogeneous list (e.g. mean argument).
    List(Vec<Value>),
    /// User-defined function: params + body AST.
    Function {
        params: Vec<String>,
        body: Arc<Expr>,
    },
    /// Symbolic expression result (formatted AST).
    Symbolic(String),
    Undefined,
}

impl Value {
    pub fn number(n: f64) -> Self {
        Self::Number(n)
    }

    pub fn rational(num: i64, den: i64) -> MathResult<Self> {
        if den == 0 {
            return Err(MathError::new("Division by zero in fraction"));
        }
        let (n, d) = reduce(num, den);
        Ok(Self::Rational { num: n, den: d })
    }

    pub fn as_f64(&self) -> MathResult<f64> {
        match self {
            Self::Number(n) => Ok(*n),
            Self::Rational { num, den } => Ok(*num as f64 / *den as f64),
            Self::Quantity(q) => Ok(q.in_unit(q.display)),
            Self::Symbolic(s) => Err(MathError::new(format!(
                "Cannot coerce symbolic value '{s}' to number"
            ))),
            Self::Matrix(_) => Err(MathError::new("Cannot coerce matrix to number")),
            Self::List(_) => Err(MathError::new("Cannot coerce list to number")),
            Self::Function { .. } => Err(MathError::new("Cannot coerce function to number")),
            Self::Undefined => Err(MathError::new("Undefined value")),
        }
    }

    pub fn is_truthy_number(&self) -> bool {
        matches!(self, Self::Number(_) | Self::Rational { .. })
    }

    pub fn add(&self, other: &Value) -> MathResult<Value> {
        match (self, other) {
            (Self::Quantity(a), Self::Quantity(b)) => Ok(Self::Quantity(a.add(*b))),
            (Self::Rational { num: a, den: d1 }, Self::Rational { num: b, den: d2 }) => {
                Value::rational(a * d2 + b * d1, d1 * d2)
            }
            (Self::Rational { num, den }, Self::Number(n))
            | (Self::Number(n), Self::Rational { num, den }) => {
                Ok(Self::Number((*num as f64 / *den as f64) + n))
            }
            _ => Ok(Self::Number(self.as_f64()? + other.as_f64()?)),
        }
    }

    pub fn sub(&self, other: &Value) -> MathResult<Value> {
        match (self, other) {
            (Self::Quantity(a), Self::Quantity(b)) => Ok(Self::Quantity(a.sub(*b))),
            (Self::Rational { num: a, den: d1 }, Self::Rational { num: b, den: d2 }) => {
                Value::rational(a * d2 - b * d1, d1 * d2)
            }
            _ => Ok(Self::Number(self.as_f64()? - other.as_f64()?)),
        }
    }

    pub fn mul(&self, other: &Value) -> MathResult<Value> {
        match (self, other) {
            (Self::Quantity(q), v) | (v, Self::Quantity(q)) if v.is_truthy_number() => {
                Ok(Self::Quantity(q.mul_scalar(v.as_f64()?)))
            }
            (Self::Rational { num: a, den: d1 }, Self::Rational { num: b, den: d2 }) => {
                Value::rational(a * b, d1 * d2)
            }
            (Self::Rational { num, den }, Self::Number(n))
            | (Self::Number(n), Self::Rational { num, den }) => {
                Ok(Self::Number((*num as f64 / *den as f64) * n))
            }
            _ => Ok(Self::Number(self.as_f64()? * other.as_f64()?)),
        }
    }

    pub fn div(&self, other: &Value) -> MathResult<Value> {
        match (self, other) {
            (Self::Quantity(q), v) if v.is_truthy_number() => {
                Ok(Self::Quantity(q.div_scalar(v.as_f64()?)?))
            }
            (Self::Rational { num: a, den: d1 }, Self::Rational { num: b, den: d2 }) => {
                Value::rational(a * d2, d1 * b)
            }
            _ => {
                let d = other.as_f64()?;
                if d == 0.0 {
                    return Err(MathError::new("Division by zero"));
                }
                Ok(Self::Number(self.as_f64()? / d))
            }
        }
    }

    pub fn pow(&self, other: &Value) -> MathResult<Value> {
        Ok(Self::Number(self.as_f64()?.powf(other.as_f64()?)))
    }

    pub fn neg(&self) -> MathResult<Value> {
        match self {
            Self::Number(n) => Ok(Self::Number(-n)),
            Self::Rational { num, den } => Value::rational(-num, *den),
            Self::Quantity(q) => Ok(Self::Quantity(q.mul_scalar(-1.0))),
            _ => Ok(Self::Number(-self.as_f64()?)),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{}", format_number(*n)),
            Self::Rational { num, den } => {
                if *den == 1 {
                    write!(f, "{num}")
                } else {
                    write!(f, "{num}/{den}")
                }
            }
            Self::Quantity(q) => write!(f, "{}", q.format_value()),
            Self::Matrix(rows) => write!(f, "{}", matrix::format_matrix(rows)),
            Self::List(items) => {
                let parts: Vec<String> = items.iter().map(|v| v.to_string()).collect();
                write!(f, "[{}]", parts.join(", "))
            }
            Self::Function { params, .. } => {
                write!(f, "function({})", params.join(", "))
            }
            Self::Symbolic(s) => write!(f, "{s}"),
            Self::Undefined => write!(f, "undefined"),
        }
    }
}

fn reduce(mut num: i64, mut den: i64) -> (i64, i64) {
    if den < 0 {
        num = -num;
        den = -den;
    }
    let g = gcd(num.unsigned_abs(), den.unsigned_abs());
    (num / g as i64, den / g as i64)
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

pub fn format_number(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    // Match math.js-ish precision defaults used in FE format.
    let abs = n.abs();
    if abs != 0.0 && (abs < 1e-9 || abs >= 1e15) {
        return format!("{:.14e}", n)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
    }
    let s = format!("{:.14}", n);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
