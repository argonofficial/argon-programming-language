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
use crate::ast::{Expr, SwitchBody};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_switch_expression(&mut self) -> Result<Expr> {
        let node = self.parse_switch(true)?;
        Ok(Expr::Switch {
            node: Box::new(node),
        })
    }

    pub(super) fn parse_switch_body(&mut self, is_expression: bool) -> Result<SwitchBody> {
        if is_expression {
            if self.check(&TokenKind::LBrace) && !self.keyed_brace_ahead() {
                let pos = self.peek().pos;
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    "an arm of a switch expression must be a value, not a block",
                )
                .at(pos));
            }
            return Ok(SwitchBody::Expr(self.parse_expression()?));
        }
        if self.check(&TokenKind::LBrace) {
            Ok(SwitchBody::Block(self.parse_block()?))
        } else {
            Ok(SwitchBody::Stmt(Box::new(self.parse_statement()?)))
        }
    }
}
