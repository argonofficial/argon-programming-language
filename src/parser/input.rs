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
use crate::ast::{Expr, Stmt};
use crate::errors::{Position, Result};
use crate::lexer::TokenKind;

impl Parser {
    fn parse_input_call(&mut self) -> Result<(Option<String>, Position)> {
        let keyword = self.advance();
        self.expect(TokenKind::LParen, "'(' after 'in'")?;
        let target = if self.check(&TokenKind::RParen) {
            None
        } else {
            Some(self.expect_identifier("a variable name inside in(...)")?)
        };
        self.expect(TokenKind::RParen, "')' to close 'in'")?;
        Ok((target, keyword.pos))
    }

    pub(super) fn parse_input_statement(&mut self) -> Result<Stmt> {
        let (target, pos) = self.parse_input_call()?;
        Ok(Stmt::Input { target, pos })
    }

    pub(super) fn parse_input_expr(&mut self) -> Result<Expr> {
        let (target, pos) = self.parse_input_call()?;
        Ok(Expr::Input { target, pos })
    }
}
