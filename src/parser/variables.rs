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
use crate::ast::{BaseType, BinaryOp, Expr, Literal, Stmt, Type};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::lexer::TokenKind;

pub(super) fn update_operator(kind: &TokenKind) -> Option<(BinaryOp, bool)> {
    Some(match kind {
        TokenKind::PlusEq => (BinaryOp::Add, false),
        TokenKind::MinusEq => (BinaryOp::Sub, false),
        TokenKind::StarEq => (BinaryOp::Mul, false),
        TokenKind::SlashEq => (BinaryOp::Div, false),
        TokenKind::PercentEq => (BinaryOp::Mod, false),
        TokenKind::PlusPlus => (BinaryOp::Add, true),
        TokenKind::MinusMinus => (BinaryOp::Sub, true),
        _ => return None,
    })
}

fn is_repeatable(expr: &Expr) -> bool {
    match expr {
        Expr::Literal { .. } | Expr::Variable { .. } => true,
        Expr::Unary { operand, .. } => is_repeatable(operand),
        Expr::Binary { left, right, .. } => is_repeatable(left) && is_repeatable(right),
        Expr::Property { target, .. } => is_repeatable(target),
        Expr::Index { target, index, .. } => is_repeatable(target) && is_repeatable(index),
        _ => false,
    }
}

impl Parser {
    pub(super) fn parse_let(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let name = self.expect_identifier("a variable name after 'let'")?;

        let ty = if self.match_kind(&TokenKind::Colon) {
            let ty = self.parse_type()?;
            self.reject_extra_map_args(ty, false)?;
            Some(ty)
        } else {
            None
        };

        let init = if self.match_kind(&TokenKind::Assign) {
            Some(self.parse_expression()?)
        } else {
            None
        };
        Ok(Stmt::Let {
            name,
            ty,
            init,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_type(&mut self) -> Result<Type> {
        let token = self.advance();
        let ty = match &token.kind {
            TokenKind::Ident(type_name) => {
                let mut qualified = type_name.clone();
                if !self.plain_type_names
                    && Type::from_name(type_name).is_none()
                    && self.lookup_generic(type_name, token.pos)?.is_none()
                {
                    while matches!(self.token_kind_at(0), Some(TokenKind::Dot))
                        && matches!(self.token_kind_at(1), Some(TokenKind::Ident(_)))
                    {
                        self.advance();
                        if let TokenKind::Ident(part) = self.advance().kind {
                            qualified.push('.');
                            qualified.push_str(&part);
                        }
                    }
                }
                self.resolve_type_name(&qualified, token.pos)?
            }
            other => {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("expected a type name after ':', found {other}"),
                )
                .at(token.pos))
            }
        };
        if self.check(&TokenKind::LBracket) {
            return self.parse_array_type(ty);
        }
        if !self.check(&TokenKind::Question) {
            return Ok(ty);
        }
        let question = self.advance();
        let nullable = ty.make_nullable().ok_or_else(|| {
            let message = if ty == Type::Any {
                "'Any' already accepts null; remove the '?'".to_string()
            } else {
                format!("'{ty}?' is not supported: only Int, Float, String, Bool, LongInt, LongFloat, Decimal and LongDecimal have nullable forms")
            };
            ArgonError::new(ErrorKind::UnexpectedSyntax, message).at(question.pos)
        })?;
        if let Some(open) = self.check(&TokenKind::LBracket).then(|| self.peek().pos) {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "nullable element types are not supported in array types",
            )
            .at(open));
        }
        Ok(nullable)
    }

    fn parse_array_type(&mut self, element: Type) -> Result<Type> {
        self.advance();
        self.expect(TokenKind::RBracket, "']' to complete the array type")?;
        let array = match element {
            Type::Int | Type::Float | Type::String | Type::Bool | Type::LongInt | Type::LongFloat | Type::Decimal | Type::LongDecimal => {
                Type::ArrayOf(BaseType::from_type(element).unwrap_or(BaseType::Int))
            }
            Type::Any => Type::Array,
            Type::Param(_) => Type::generic_array_of(element),
            other => {
                let message = match other {
                    Type::Function => {
                        "arrays of functions are not supported as a typed array: use the 'Any[]' type"
                            .to_string()
                    }
                    other => format!(
                        "'{other}[]' is not supported: arrays are typed only for Int, Float, String, Bool, LongInt, LongFloat, Decimal and LongDecimal; use 'Any[]' for elements of any other type"
                    ),
                };
                return Err(ArgonError::new(ErrorKind::UnexpectedSyntax, message).at(self.peek().pos));
            }
        };
        let next = self.peek();
        if matches!(next.kind, TokenKind::LBracket | TokenKind::Question) {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "nested or nullable array types are not supported yet",
            )
            .at(next.pos));
        }
        Ok(array)
    }

    pub(super) fn parse_assignment(&mut self) -> Result<Stmt> {
        let target = self.peek().pos;
        let name = self.expect_identifier("a variable name")?;
        self.expect(TokenKind::Assign, "'='")?;
        let value = self.parse_expression()?;
        Ok(Stmt::Assign {
            name,
            value,
            pos: target,
        })
    }

    pub(super) fn parse_prefix_step(&mut self) -> Result<Stmt> {
        let operator = self.advance();
        let op = if operator.kind == TokenKind::PlusPlus {
            BinaryOp::Add
        } else {
            BinaryOp::Sub
        };
        if !matches!(self.peek_kind(), TokenKind::Ident(_)) {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!(
                    "expected a variable after {}; '++' and '--' are statements, not expressions (write 'i++' on a line of its own)",
                    operator.kind
                ),
            )
            .at(operator.pos));
        }
        let target = self.parse_postfix()?;
        let one = Expr::Literal {
            value: Literal::Int(1),
            pos: operator.pos,
        };
        self.build_update(target, op, one, operator.pos)
    }

    pub(super) fn build_update(
        &self,
        target: Expr,
        op: BinaryOp,
        amount: Expr,
        op_pos: Position,
    ) -> Result<Stmt> {
        match target {
            Expr::Variable { name, pos } => {
                let current = Expr::Variable {
                    name: name.clone(),
                    pos,
                };
                Ok(Stmt::Assign {
                    name,
                    value: Expr::Binary {
                        op,
                        left: Box::new(current),
                        right: Box::new(amount),
                        pos: op_pos,
                    },
                    pos,
                })
            }
            Expr::Index { target, index, pos } => {
                if !is_repeatable(&target) || !is_repeatable(&index) {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "the array and index of a compound assignment or '++'/'--' are evaluated twice, so they may only use variables, literals, '.length' and arithmetic; store the result of calls in a variable first",
                    )
                    .at(pos));
                }
                let current = Expr::Index {
                    target: target.clone(),
                    index: index.clone(),
                    pos,
                };
                Ok(Stmt::IndexAssign {
                    target: *target,
                    index: *index,
                    value: Expr::Binary {
                        op,
                        left: Box::new(current),
                        right: Box::new(amount),
                        pos: op_pos,
                    },
                    pos,
                })
            }
            Expr::Property { target, name, pos } if name != "length" => {
                if !is_repeatable(&target) {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "the target of a compound assignment or '++'/'--' is evaluated twice, so it may only use variables, literals, field reads, '.length' and arithmetic",
                    )
                    .at(pos));
                }
                let current = Expr::Property {
                    target: target.clone(),
                    name: name.clone(),
                    pos,
                };
                Ok(Stmt::FieldAssign {
                    target: *target,
                    name,
                    value: Expr::Binary {
                        op,
                        left: Box::new(current),
                        right: Box::new(amount),
                        pos: op_pos,
                    },
                    pos,
                })
            }
            _ => Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "invalid assignment target: only variables, array elements and struct fields can be updated",
            )
            .at(op_pos)),
        }
    }

    pub(super) fn expect_identifier(&mut self, what: &str) -> Result<String> {
        let token = self.advance();
        match token.kind {
            TokenKind::Ident(name) => Ok(name),
            other => Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!("expected {what}, found {other}"),
            )
            .at(token.pos)),
        }
    }
}
