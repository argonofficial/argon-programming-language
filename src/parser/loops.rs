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
use crate::ast::{ForKind, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_while(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let condition = self.parse_expression()?;
        let body = self.parse_block()?;
        Ok(Stmt::While {
            condition,
            body,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_for(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let parenthesized = self.match_kind(&TokenKind::LParen);
        let first = self.expect_identifier("a loop variable name after 'for'")?;
        let (var, index_var) = if self.match_kind(&TokenKind::Comma) {
            let element = self.expect_identifier("the element variable name after ','")?;
            (element, Some(first))
        } else {
            (first, None)
        };
        self.expect(TokenKind::In, "'in' after the loop variable")?;
        let source = self.parse_expression()?;

        let kind = match self.peek_kind() {
            TokenKind::DotDot | TokenKind::DotDotLess => {
                let range = self.peek().clone();
                if index_var.is_some() {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "a range loop has a single variable: write 'for (i in 1..5)'",
                    )
                    .at(range.pos));
                }
                let inclusive = range.kind == TokenKind::DotDot;
                self.advance();
                let end = self.parse_expression()?;
                let step = if matches!(self.peek_kind(), TokenKind::Ident(word) if word == "step") {
                    self.advance();
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                ForKind::Range {
                    start: source,
                    end,
                    inclusive,
                    step,
                }
            }
            _ => ForKind::Each { iterable: source },
        };
        if parenthesized {
            self.expect(TokenKind::RParen, "')' to close the 'for' header")?;
        }
        let body = self.parse_block()?;
        Ok(Stmt::For {
            var,
            index_var,
            kind,
            body,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_break(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        Ok(Stmt::Break { pos: keyword.pos })
    }

    pub(super) fn parse_continue(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        Ok(Stmt::Continue { pos: keyword.pos })
    }
}
