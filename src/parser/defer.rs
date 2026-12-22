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
use crate::ast::Stmt;
use crate::errors::Result;
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_defer(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let body = if self.check(&TokenKind::LBrace) {
            self.parse_block()?
        } else {
            vec![self.parse_statement()?]
        };
        Ok(Stmt::Defer {
            body,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_bare_block(&mut self) -> Result<Stmt> {
        let pos = self.peek().pos;
        let body = self.parse_block()?;
        Ok(Stmt::Block { body, pos })
    }
}
