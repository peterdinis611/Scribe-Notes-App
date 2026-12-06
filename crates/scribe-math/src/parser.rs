use crate::ast::{BinaryOp, Expr, UnaryOp};
use crate::error::{MathError, MathResult};
use crate::lexer::{tokenize, Token};
use crate::units::is_unit_name;

pub fn parse(input: &str) -> MathResult<Expr> {
    let tokens = tokenize(input)?;
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_script()?;
    if !parser.is_at(Token::Eof) {
        return Err(MathError::new("Unexpected trailing tokens"));
    }
    Ok(expr)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn is_at(&self, expected: Token) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(&expected)
            || *self.peek() == expected
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().clone();
        if !matches!(t, Token::Eof) {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, expected: Token) -> MathResult<()> {
        let got = self.bump();
        if std::mem::discriminant(&got) != std::mem::discriminant(&expected) && got != expected {
            return Err(MathError::new(format!(
                "Expected {expected:?}, got {got:?}"
            )));
        }
        Ok(())
    }

    fn parse_script(&mut self) -> MathResult<Expr> {
        let mut stmts = Vec::new();
        loop {
            while matches!(self.peek(), Token::Newline) {
                self.bump();
            }
            if matches!(self.peek(), Token::Eof) {
                break;
            }
            stmts.push(self.parse_statement()?);
            if matches!(self.peek(), Token::Newline) {
                self.bump();
            } else if !matches!(self.peek(), Token::Eof) {
                // allow end without newline
                if matches!(
                    self.peek(),
                    Token::RParen | Token::RBracket | Token::Comma
                ) {
                    break;
                }
            }
        }
        match stmts.len() {
            0 => Err(MathError::new("Empty expression")),
            1 => Ok(stmts.pop().unwrap()),
            _ => Ok(Expr::Block(stmts)),
        }
    }

    fn ahead_is_func_def(&self) -> bool {
        // peek is Ident; next must be ( params ) =
        let mut i = self.pos + 1;
        if !matches!(self.tokens.get(i), Some(Token::LParen)) {
            return false;
        }
        i += 1;
        if matches!(self.tokens.get(i), Some(Token::RParen)) {
            i += 1;
            return matches!(self.tokens.get(i), Some(Token::Eq));
        }
        loop {
            match self.tokens.get(i) {
                Some(Token::Ident(_)) => i += 1,
                _ => return false,
            }
            match self.tokens.get(i) {
                Some(Token::Comma) => i += 1,
                Some(Token::RParen) => {
                    i += 1;
                    return matches!(self.tokens.get(i), Some(Token::Eq));
                }
                _ => return false,
            }
        }
    }

    fn parse_statement(&mut self) -> MathResult<Expr> {
        // f(x) = body  or  name = value
        if let Token::Ident(name) = self.peek().clone() {
            if self.ahead_is_func_def() {
                self.bump(); // name
                self.expect(Token::LParen)?;
                let mut params = Vec::new();
                if !matches!(self.peek(), Token::RParen) {
                    loop {
                        match self.bump() {
                            Token::Ident(p) => params.push(p),
                            other => {
                                return Err(MathError::new(format!(
                                    "Expected parameter name, got {other:?}"
                                )));
                            }
                        }
                        if matches!(self.peek(), Token::Comma) {
                            self.bump();
                            continue;
                        }
                        break;
                    }
                }
                self.expect(Token::RParen)?;
                self.expect(Token::Eq)?;
                let body = self.parse_expression()?;
                return Ok(Expr::FuncDef {
                    name,
                    params,
                    body: Box::new(body),
                });
            }

            let save = self.pos;
            self.bump();
            if matches!(self.peek(), Token::Eq) {
                self.bump();
                let value = self.parse_expression()?;
                return Ok(Expr::Assign {
                    name,
                    value: Box::new(value),
                });
            }
            self.pos = save;
        }
        self.parse_expression()
    }

    fn parse_expression(&mut self) -> MathResult<Expr> {
        self.parse_add()
    }

    fn parse_add(&mut self) -> MathResult<Expr> {
        let mut left = self.parse_mul()?;
        loop {
            match self.peek() {
                Token::Plus => {
                    self.bump();
                    let right = self.parse_mul()?;
                    left = Expr::Binary {
                        op: BinaryOp::Add,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Token::Minus => {
                    self.bump();
                    let right = self.parse_mul()?;
                    left = Expr::Binary {
                        op: BinaryOp::Sub,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> MathResult<Expr> {
        let mut left = self.parse_pow()?;
        loop {
            match self.peek() {
                Token::Star => {
                    self.bump();
                    let right = self.parse_pow()?;
                    left = Expr::Binary {
                        op: BinaryOp::Mul,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Token::Slash => {
                    self.bump();
                    let right = self.parse_pow()?;
                    left = Expr::Binary {
                        op: BinaryOp::Div,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                // Implicit multiplication: 2pi, 2(x+1), )(
                Token::Ident(_) | Token::LParen | Token::Number(_) | Token::LBracket => {
                    // Only if left ended in something that allows juxtaposition
                    // Avoid eating identifiers that start a new statement — only for number/paren left.
                    if matches!(
                        left,
                        Expr::Number(_)
                            | Expr::Quantity { .. }
                            | Expr::Call { .. }
                            | Expr::List(_)
                            | Expr::Unary { .. }
                    ) || matches!(self.peek(), Token::LParen | Token::Number(_))
                    {
                        // Don't treat `ident ident` as mul (ambiguous with statements).
                        if matches!(left, Expr::Ident(_)) && matches!(self.peek(), Token::Ident(_))
                        {
                            break;
                        }
                        let right = self.parse_pow()?;
                        left = Expr::Binary {
                            op: BinaryOp::Mul,
                            left: Box::new(left),
                            right: Box::new(right),
                        };
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_pow(&mut self) -> MathResult<Expr> {
        let left = self.parse_unary()?;
        if matches!(self.peek(), Token::Caret) {
            self.bump();
            // right-associative
            let right = self.parse_pow()?;
            return Ok(Expr::Binary {
                op: BinaryOp::Pow,
                left: Box::new(left),
                right: Box::new(right),
            });
        }
        // Range: a:b (same precedence band as postfix-ish)
        if matches!(self.peek(), Token::Colon) {
            self.bump();
            let end = self.parse_unary()?;
            return Ok(Expr::Range {
                start: Box::new(left),
                end: Box::new(end),
            });
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> MathResult<Expr> {
        match self.peek() {
            Token::Minus => {
                self.bump();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                })
            }
            Token::Plus => {
                self.bump();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Pos,
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> MathResult<Expr> {
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> MathResult<Expr> {
        match self.bump() {
            Token::Number(n) => {
                // Unit quantity: `5 cm`
                if let Token::Ident(unit) = self.peek().clone() {
                    if is_unit_name(&unit) {
                        self.bump();
                        return Ok(Expr::Quantity {
                            magnitude: n,
                            unit,
                        });
                    }
                }
                Ok(Expr::Number(n))
            }
            Token::Ident(name) => {
                if matches!(self.peek(), Token::LParen) {
                    self.bump();
                    let args = self.parse_arg_list(Token::RParen)?;
                    Ok(Expr::Call { callee: name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            Token::StringLit(s) => Ok(Expr::StringLit(s)),
            Token::LParen => {
                let expr = self.parse_expression()?;
                self.expect(Token::RParen)?;
                Ok(expr)
            }
            Token::LBracket => {
                let items = self.parse_arg_list(Token::RBracket)?;
                Ok(Expr::List(items))
            }
            other => Err(MathError::new(format!("Unexpected token {other:?}"))),
        }
    }

    fn parse_arg_list(&mut self, closing: Token) -> MathResult<Vec<Expr>> {
        let mut args = Vec::new();
        if std::mem::discriminant(self.peek()) == std::mem::discriminant(&closing) {
            self.bump();
            return Ok(args);
        }
        loop {
            args.push(self.parse_expression()?);
            match self.peek() {
                Token::Comma => {
                    self.bump();
                    continue;
                }
                t if std::mem::discriminant(t) == std::mem::discriminant(&closing) => {
                    self.bump();
                    break;
                }
                other => {
                    return Err(MathError::new(format!(
                        "Expected comma or closer, got {other:?}"
                    )));
                }
            }
        }
        Ok(args)
    }
}
