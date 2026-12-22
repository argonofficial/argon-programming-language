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
use crate::ast::RecoverClause;
use crate::errors::{ArgonError, ErrorKind, Result, ERROR_TYPES};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_recover(&mut self) -> Result<RecoverClause> {
        let keyword = self.advance();
        let mut error_type = None;
        let mut binding = None;
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                let first = self.advance();
                if ERROR_TYPES.contains(&name.as_str()) {
                    error_type = Some(name);
                    if self.is_word("as") {
                        self.advance();
                        let pos = self.peek().pos;
                        let bound = self.expect_identifier("a variable name after 'as'")?;
                        binding = Some((bound, pos));
                    }
                } else if self.is_word("as") {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        format!(
                            "'{name}' is not an error type; recover handles: {}",
                            ERROR_TYPES.join(", ")
                        ),
                    )
                    .at(first.pos));
                } else {
                    binding = Some((name, first.pos));
                }
            }
            TokenKind::LBrace => {}
            other => {
                let pos = self.peek().pos;
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("expected an error type or a variable name after 'recover', found {other}"),
                )
                .at(pos));
            }
        }
        let body = self.parse_block()?;
        Ok(RecoverClause {
            error_type,
            binding,
            body,
            pos: keyword.pos,
        })
    }
}
