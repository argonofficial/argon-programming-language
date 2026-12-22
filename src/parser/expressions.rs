/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use super::common::binary_op_info;
use super::Parser;
use crate::ast::{BinaryOp, Expr, Literal, UnaryOp};
use crate::errors::{Position, ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

const MAX_LINEAR_PARTS: usize = 64;

/// Concatenation is associative, so long strings are joined as a tree to keep it shallow.
fn join_parts(mut parts: Vec<Expr>, pos: Position) -> Expr {
    let join = |left: Expr, right: Expr| Expr::Binary {
        op: BinaryOp::Add,
        left: Box::new(left),
        right: Box::new(right),
        pos,
    };
    if parts.len() > MAX_LINEAR_PARTS {
        let right = parts.split_off(parts.len() / 2);
        return join(join_parts(parts, pos), join_parts(right, pos));
    }
    parts.into_iter().reduce(join).unwrap_or(Expr::Literal {
        value: Literal::Str(String::new()),
        pos,
    })
}

impl Parser {
    pub(super) fn parse_expression(&mut self) -> Result<Expr> {
        self.enter(super::NESTING_COST)?;
        let expr = self.parse_binary(1)?;
        self.depth -= super::NESTING_COST;
        Ok(expr)
    }

    fn parse_binary(&mut self, min_precedence: u8) -> Result<Expr> {
        let start_depth = self.depth;
        let left = self.parse_unary()?;
        let expr = self.parse_binary_rest(left, min_precedence)?;
        self.depth = start_depth;
        Ok(expr)
    }

    fn parse_binary_rest(&mut self, mut left: Expr, min_precedence: u8) -> Result<Expr> {
        loop {
            if self.check(&TokenKind::MinusMinus)
                && self.peek().pos.line == self.prev_line()
                && min_precedence <= 5
            {
                self.enter(1)?;
                let operator = self.advance();
                let operand = self.parse_unary()?;
                let negated = Expr::Unary {
                    op: UnaryOp::Negate,
                    operand: Box::new(operand),
                    pos: operator.pos,
                };
                let right = self.parse_binary_rest(negated, 6)?;
                left = Expr::Binary {
                    op: BinaryOp::Sub,
                    left: Box::new(left),
                    right: Box::new(right),
                    pos: operator.pos,
                };
                continue;
            }
            let Some((precedence, op)) = binary_op_info(self.peek_kind()) else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            self.enter(1)?;
            let operator = self.advance();
            let right = self.parse_binary(precedence + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos: operator.pos,
            };
        }
        Ok(left)
    }

    pub(super) fn parse_unary(&mut self) -> Result<Expr> {
        if self.await_ahead() {
            let keyword = self.advance();
            self.enter(1)?;
            let operand = self.parse_unary()?;
            self.depth -= 1;
            return Ok(Expr::Await {
                operand: Box::new(operand),
                pos: keyword.pos,
            });
        }
        if self.check(&TokenKind::MinusMinus) {
            let operator = self.advance();
            self.enter(2)?;
            let operand = self.parse_unary()?;
            self.depth -= 2;
            let inner = Expr::Unary {
                op: UnaryOp::Negate,
                operand: Box::new(operand),
                pos: operator.pos,
            };
            return Ok(Expr::Unary {
                op: UnaryOp::Negate,
                operand: Box::new(inner),
                pos: operator.pos,
            });
        }
        let op = match self.peek_kind() {
            TokenKind::Minus => UnaryOp::Negate,
            TokenKind::Bang => UnaryOp::Not,
            _ => return self.parse_postfix(),
        };
        let operator = self.advance();
        if op == UnaryOp::Negate && matches!(self.peek_kind(), TokenKind::Int(i64::MIN)) {
            let literal = self.advance();
            return Ok(Expr::Literal {
                value: Literal::Int(i64::MIN),
                pos: literal.pos,
            });
        }
        self.enter(1)?;
        let operand = self.parse_unary()?;
        self.depth -= 1;
        Ok(Expr::Unary {
            op,
            operand: Box::new(operand),
            pos: operator.pos,
        })
    }

    fn parse_if_expression(&mut self) -> Result<Expr> {
        let keyword = self.advance();
        self.enter(1)?;
        let condition = self.parse_expression()?;
        let then_value = self.parse_branch_value()?;
        if !self.check(&TokenKind::Else) {
            let pos = self.peek().pos;
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "an 'if' used as a value needs an 'else' branch",
            )
            .at(pos)
            .with_help("write 'if condition { a } else { b }'"));
        }
        self.advance();
        let else_value = if self.check(&TokenKind::If) {
            self.parse_if_expression()?
        } else {
            self.parse_branch_value()?
        };
        self.depth -= 1;
        Ok(Expr::If {
            condition: Box::new(condition),
            then_value: Box::new(then_value),
            else_value: Box::new(else_value),
            pos: keyword.pos,
        })
    }

    fn parse_branch_value(&mut self) -> Result<Expr> {
        self.expect(TokenKind::LBrace, "'{' to start the branch")?;
        let value = self.parse_expression()?;
        self.expect(
            TokenKind::RBrace,
            "'}' to close the branch (a branch of an 'if' used as a value is one expression)",
        )?;
        Ok(value)
    }

    fn parse_interpolated(&mut self) -> Result<Expr> {
        let begin = self.advance();
        let mut parts = Vec::new();
        loop {
            let token = self.peek().clone();
            let part = match token.kind {
                TokenKind::InterpText(text) => {
                    self.advance();
                    Expr::Literal {
                        value: Literal::Str(text),
                        pos: token.pos,
                    }
                }
                TokenKind::InterpExprStart => {
                    self.advance();
                    let inner = self.parse_expression()?;
                    self.expect(TokenKind::InterpExprEnd, "'}' to close the interpolation")?;
                    Expr::Call {
                        callee: Box::new(Expr::Variable {
                            name: "#str".to_string(),
                            pos: token.pos,
                        }),
                        args: vec![inner],
                        pos: token.pos,
                    }
                }
                TokenKind::InterpEnd => {
                    self.advance();
                    break;
                }
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        format!("unexpected {other} in an interpolated string"),
                    )
                    .at(token.pos))
                }
            };
            parts.push(part);
        }
        Ok(join_parts(parts, begin.pos))
    }

    pub(super) fn parse_primary(&mut self) -> Result<Expr> {
        if self.check(&TokenKind::InterpBegin) {
            return self.parse_interpolated();
        }
        if self.check(&TokenKind::If) {
            return self.parse_if_expression();
        }
        if self.check(&TokenKind::In) {
            return self.parse_input_expr();
        }
        if self.check(&TokenKind::Switch) {
            return self.parse_switch_expression();
        }
        if self.map_literal_ahead() {
            return self.parse_map_literal(None);
        }
        if self.untyped_map_ahead() {
            let pos = self.peek().pos;
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                "'Map' is missing its type arguments: write 'Map of K, V { ... }' (or only '{ ... }' to infer them)",
            )
            .at(pos));
        }
        if (matches!(self.peek_kind(), TokenKind::Ident(_))
            && matches!(self.peek_next_kind(), TokenKind::Ident(word) if word == "of"))
            || self.qualified_generic_ahead()
        {
            return self.parse_generic_instantiation();
        }
        if self.check(&TokenKind::LBracket) {
            return self.parse_array_literal();
        }
        if self.check(&TokenKind::Fn) {
            return self.parse_function_expression();
        }
        if self.async_fn_ahead() {
            self.skip_async();
            return self.parse_function_expression();
        }
        let token = self.peek().clone();
        let pos = token.pos;
        let literal = |value| Expr::Literal { value, pos };
        let expr = match token.kind {
            TokenKind::Int(i64::MIN) => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    "integer literal '9223372036854775808' is out of range (only '-9223372036854775808' fits)",
                )
                .at(pos))
            }
            TokenKind::Int(n) => literal(Literal::Int(n)),
            TokenKind::Float(n) => literal(Literal::Float(n)),
            TokenKind::Num(kind, text) => literal(Literal::Num(kind, text)),
            TokenKind::Str(s) => literal(Literal::Str(s)),
            TokenKind::True => literal(Literal::Bool(true)),
            TokenKind::False => literal(Literal::Bool(false)),
            TokenKind::Null => literal(Literal::Null),
            TokenKind::Ident(name) => Expr::Variable { name, pos },
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expression()?;
                self.expect(TokenKind::RParen, "')' to close the parenthesized expression")?;
                return Ok(inner);
            }
            other => {
                return Err(ArgonError::new(
                    ErrorKind::MissingExpression,
                    format!("expected an expression, found {other}"),
                )
                .at(pos))
            }
        };
        self.advance();
        Ok(expr)
    }
}
