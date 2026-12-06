use crate::ast::Expr;
use crate::error::MathResult;
use crate::eval;
use crate::parser;
use crate::value::Value;
use std::collections::HashMap;

/// Variable / function binding environment.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    frames: Vec<HashMap<String, Value>>,
}

impl Scope {
    pub fn new() -> Self {
        Self {
            frames: vec![HashMap::new()],
        }
    }

    pub fn set(&mut self, name: impl Into<String>, value: Value) {
        let name = name.into();
        if let Some(frame) = self.frames.last_mut() {
            frame.insert(name, value);
        }
    }

    pub fn set_number(&mut self, name: impl Into<String>, value: f64) {
        self.set(name, Value::Number(value));
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        for frame in self.frames.iter().rev() {
            if let Some(v) = frame.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    pub fn push_frame(&mut self) {
        self.frames.push(HashMap::new());
    }

    pub fn pop_frame(&mut self) {
        if self.frames.len() > 1 {
            self.frames.pop();
        }
    }
}

/// Expression compiled once to an AST, evaluable with different scopes.
#[derive(Debug, Clone)]
pub struct CompiledExpr {
    pub(crate) ast: Expr,
    pub source: String,
}

impl CompiledExpr {
    pub fn evaluate(&self, scope: &mut Scope) -> MathResult<Value> {
        eval::eval_expr(&self.ast, scope)
    }

    pub fn evaluate_default(&self) -> MathResult<Value> {
        let mut scope = Scope::new();
        self.evaluate(&mut scope)
    }

    pub fn ast(&self) -> &Expr {
        &self.ast
    }
}

/// Parse and compile an expression (or multi-line script) to a reusable AST.
pub fn compile(expression: &str) -> MathResult<CompiledExpr> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return Err(crate::error::MathError::new("Empty expression"));
    }
    let ast = parser::parse(trimmed)?;
    Ok(CompiledExpr {
        ast,
        source: trimmed.to_string(),
    })
}
