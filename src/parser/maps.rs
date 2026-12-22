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
use crate::ast::{Expr, Literal, MapEntry, Type, MAP_TYPE_NAME};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn map_literal_ahead(&self) -> bool {
        self.check(&TokenKind::LBrace)
            && matches!(
                self.peek_next_kind(),
                TokenKind::RBrace
                    | TokenKind::Ident(_)
                    | TokenKind::Str(_)
                    | TokenKind::Int(_)
                    | TokenKind::Float(_)
                    | TokenKind::Num(..)
                    | TokenKind::True
                    | TokenKind::False
                    | TokenKind::Null
                    | TokenKind::LParen
                    | TokenKind::LBracket
                    | TokenKind::LBrace
                    | TokenKind::Minus
                    | TokenKind::Bang
                    | TokenKind::In
                    | TokenKind::Switch
                    | TokenKind::Fn
            )
    }

    pub(super) fn keyed_brace_ahead(&self) -> bool {
        self.check(&TokenKind::LBrace) && matches!(self.token_kind_at(2), Some(TokenKind::Colon))
    }

    pub(super) fn untyped_map_ahead(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(name) if name == MAP_TYPE_NAME)
            && matches!(self.token_kind_at(1), Some(TokenKind::LBrace))
            && matches!(
                self.token_kind_at(2),
                Some(TokenKind::Ident(_) | TokenKind::Str(_) | TokenKind::Int(_))
            )
            && matches!(self.token_kind_at(3), Some(TokenKind::Colon))
    }

    pub(super) fn parse_map_literal(&mut self, explicit: Option<Type>) -> Result<Expr> {
        let open = self.advance();
        let mut entries = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let pos = self.peek().pos;
            let word = match (self.peek_kind(), self.peek_next_kind()) {
                (TokenKind::Ident(name), TokenKind::Colon) => Some(name.clone()),
                _ => None,
            };
            let key = match word {
                Some(name) => {
                    self.advance();
                    Expr::Literal {
                        value: Literal::Str(name),
                        pos,
                    }
                }
                None => self.parse_expression()?,
            };
            self.expect(TokenKind::Colon, "':' after the key of a mapping entry")?;
            let value = self.parse_expression()?;
            entries.push(MapEntry { key, value, pos });
            if !self.check(&TokenKind::Comma) {
                break;
            }
            let comma = self.advance();
            if self.check(&TokenKind::RBrace) {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    "trailing commas are not allowed in a mapping literal (as in array literals)",
                )
                .at(comma.pos));
            }
        }
        self.expect(TokenKind::RBrace, "',' or '}' in a mapping literal")?;
        Ok(Expr::Map {
            entries,
            explicit,
            pos: open.pos,
        })
    }

    pub(super) fn parse_map_type(&mut self, pos: crate::errors::Position) -> Result<Type> {
        if !self.is_word("of") {
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                "'Map' is missing its type arguments: write 'Map of K, V'",
            )
            .at(pos));
        }
        self.advance();
        self.enter(super::NESTING_COST)?;
        let key = self.parse_type()?;
        if !self.check(&TokenKind::Comma) || self.comma_starts_parameter() {
            let found = self.peek().pos;
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                "'Map' takes two type arguments, a key type and a value type: the value type is missing",
            )
            .at(found));
        }
        self.advance();
        let value = self.parse_type()?;
        self.depth -= super::NESTING_COST;
        Ok(Type::map_of(key, value))
    }

    pub(super) fn reject_extra_map_args(&self, ty: Type, in_parameters: bool) -> Result<()> {
        if !ty.is_map() || !self.check(&TokenKind::Comma) || self.comma_starts_parameter() {
            return Ok(());
        }
        let TokenKind::Ident(next) = self.peek_next_kind() else {
            return Ok(());
        };
        if in_parameters && Type::from_name(next).is_none() && next != MAP_TYPE_NAME {
            return Ok(());
        }
        Err(ArgonError::new(
            ErrorKind::InvalidGeneric,
            "'Map' takes exactly two type arguments: there is an extra one",
        )
        .at(self.peek().pos))
    }
}
