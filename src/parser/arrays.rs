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

use super::Parser;
use super::variables::update_operator;
use crate::ast::{Expr, Literal, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_array_literal(&mut self) -> Result<Expr> {
        let open = self.advance();
        let mut elements = Vec::new();
        if !self.check(&TokenKind::RBracket) {
            loop {
                elements.push(self.parse_expression()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RBracket, "']' to close the array literal")?;
        Ok(Expr::Array {
            elements,
            pos: open.pos,
        })
    }

    pub(super) fn parse_postfix(&mut self) -> Result<Expr> {
        let start_depth = self.depth;
        let mut expr = self.parse_primary()?;
        loop {
            if matches!(
                self.peek_kind(),
                TokenKind::LBracket | TokenKind::Dot | TokenKind::LParen | TokenKind::QuestionDot
            ) {
                self.enter(1)?;
            }
            match self.peek_kind() {
                TokenKind::LBracket => {
                    let open = self.advance();
                    expr = self.parse_index_or_slice(expr, open.pos)?;
                }
                TokenKind::QuestionDot => {
                    self.advance();
                    let token = self.advance();
                    let name = match &token.kind {
                        TokenKind::Ident(name) => name.clone(),
                        other => {
                            return Err(ArgonError::new(
                                ErrorKind::UnexpectedSyntax,
                                format!("expected a member name after '?.', found {other}"),
                            )
                            .at(token.pos))
                        }
                    };
                    let args = if self.check(&TokenKind::LParen) {
                        Some(self.parse_call_arguments(&name)?)
                    } else {
                        None
                    };
                    expr = Expr::SafeAccess {
                        target: Box::new(expr),
                        name,
                        args,
                        pos: token.pos,
                    };
                }
                TokenKind::LParen => {
                    let open_pos = self.peek().pos;
                    let args = self.parse_call_arguments("a call")?;
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        args,
                        pos: open_pos,
                    };
                }
                TokenKind::Dot => {
                    self.advance();
                    let token = self.advance();
                    let name = match &token.kind {
                        TokenKind::Ident(name) => name.clone(),
                        other => {
                            return Err(ArgonError::new(
                                ErrorKind::UnexpectedSyntax,
                                format!("expected a member name after '.', found {other}"),
                            )
                            .at(token.pos))
                        }
                    };
                    expr = if self.check(&TokenKind::LParen) {
                        let args = self.parse_call_arguments(&name)?;
                        Expr::Method {
                            target: Box::new(expr),
                            name,
                            args,
                            pos: token.pos,
                        }
                    } else {
                        Expr::Property {
                            target: Box::new(expr),
                            name,
                            pos: token.pos,
                        }
                    };
                }
                _ => {
                    self.depth = start_depth;
                    return Ok(expr);
                }
            }
        }
    }

    fn parse_index_or_slice(&mut self, target: Expr, pos: crate::errors::Position) -> Result<Expr> {
        let range_ahead =
            |parser: &Self| matches!(parser.peek_kind(), TokenKind::DotDot | TokenKind::DotDotLess);
        let start = if range_ahead(self) {
            None
        } else {
            Some(self.parse_expression()?)
        };
        if !range_ahead(self) {
            let Some(index) = start else {
                return Err(ArgonError::new(ErrorKind::MissingExpression, "expected an index").at(pos));
            };
            self.expect(TokenKind::RBracket, "']' to close the index")?;
            return Ok(Expr::Index {
                target: Box::new(target),
                index: Box::new(index),
                pos,
            });
        }
        let operator = self.advance();
        let inclusive = operator.kind == TokenKind::DotDot;
        let end = if self.check(&TokenKind::RBracket) {
            None
        } else {
            Some(self.parse_expression()?)
        };
        self.expect(TokenKind::RBracket, "']' to close the slice")?;
        let bound = |bound: Option<Expr>| {
            bound.unwrap_or(Expr::Literal {
                value: Literal::Null,
                pos: operator.pos,
            })
        };
        Ok(Expr::Call {
            callee: Box::new(Expr::Variable {
                name: "#slice".to_string(),
                pos,
            }),
            args: vec![
                target,
                bound(start),
                bound(end),
                Expr::Literal {
                    value: Literal::Bool(inclusive),
                    pos: operator.pos,
                },
            ],
            pos,
        })
    }

    pub(super) fn parse_postfix_statement(&mut self) -> Result<Stmt> {
        let start = self.peek().clone();
        let expr = if self.await_ahead() {
            self.parse_unary()?
        } else {
            self.parse_postfix()?
        };

        if let Some((op, is_step)) = update_operator(self.peek_kind()) {
            let operator = self.advance();
            let amount = if is_step {
                Expr::Literal {
                    value: Literal::Int(1),
                    pos: operator.pos,
                }
            } else {
                self.parse_expression()?
            };
            return self.build_update(expr, op, amount, operator.pos);
        }

        if self.check(&TokenKind::Assign) {
            let assign = self.advance();
            return match expr {
                Expr::Index { target, index, pos } => {
                    let value = self.parse_expression()?;
                    Ok(Stmt::IndexAssign {
                        target: *target,
                        index: *index,
                        value,
                        pos,
                    })
                }
                Expr::Property { target, name, pos } if name != "length" => {
                    let value = self.parse_expression()?;
                    Ok(Stmt::FieldAssign {
                        target: *target,
                        name,
                        value,
                        pos,
                    })
                }
                _ => Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    "invalid assignment target: only variables, array elements and struct fields can be assigned to",
                )
                .at(assign.pos)),
            };
        }

        match expr {
            Expr::Method { .. }
            | Expr::Call { .. }
            | Expr::GenericCall { .. }
            | Expr::GenericVariant { .. }
            | Expr::Await { .. } => Ok(Stmt::Expr {
                expr,
                pos: start.pos,
            }),
            Expr::Variable { name, .. } => Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!(
                    "unexpected {}: expected a statement (use '{name} = ...' to assign or 'outln({name})' to print)",
                    start.kind
                ),
            )
            .at(start.pos)),
            _ => Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "expected a statement: only assignments and calls can stand on their own",
            )
            .at(start.pos)),
        }
    }
}
