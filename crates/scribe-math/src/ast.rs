/// Abstract syntax tree for compiled expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Ident(String),
    StringLit(String),
    /// Quantity literal: magnitude + unit name (e.g. `5 cm`).
    Quantity {
        magnitude: f64,
        unit: String,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// Inclusive integer range `a:b` used by sum/mean.
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
    },
    Call {
        callee: String,
        args: Vec<Expr>,
    },
    /// Nested list / matrix row: `[...]`.
    List(Vec<Expr>),
    Assign {
        name: String,
        value: Box<Expr>,
    },
    /// `f(x, y) = body`
    FuncDef {
        name: String,
        params: Vec<String>,
        body: Box<Expr>,
    },
    /// Multi-statement script; last value is the result.
    Block(Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}
