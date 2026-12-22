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
use crate::ast::{ContainNode, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_contain(&mut self) -> Result<Stmt> {
        let keyword = self.advance();

        let mut propagate = false;
        if self.check(&TokenKind::LParen) {
            self.advance();
            propagate = match self.peek_kind() {
                TokenKind::True => true,
                TokenKind::False => false,
                _ => {
                    let found = self.peek();
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        format!(
                            "invalid trait for 'contain': expected true or false, found {}",
                            found.kind
                        ),
                    )
                    .at(found.pos));
                }
            };
            self.advance();
            self.expect(TokenKind::RParen, "')' after the trait of 'contain'")?;
        }

        let mut binding = None;
        if self.is_word("as") {
            self.advance();
            let pos = self.peek().pos;
            let name = self.expect_identifier("an error variable name after 'as'")?;
            binding = Some((name, pos));
        }

        if !self.check(&TokenKind::LBrace) {
            let found = self.peek();
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!("expected '{{' to start the 'contain' block, found {}", found.kind),
            )
            .at(found.pos));
        }
        let body = self.parse_block()?;

        let mut handlers = Vec::new();
        while self.is_word("recover") {
            handlers.push(self.parse_recover()?);
        }

        let mut ensure = None;
        if self.is_word("ensure") {
            self.advance();
            ensure = Some(self.parse_block()?);
            if self.is_word("recover") || self.is_word("ensure") {
                let word = self.peek();
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    "'ensure' must be the last clause of a 'contain' and can appear only once",
                )
                .at(word.pos));
            }
        }

        Ok(Stmt::Contain {
            node: Box::new(ContainNode {
                propagate,
                binding,
                body,
                handlers,
                ensure,
                pos: keyword.pos,
            }),
        })
    }

    pub(super) fn stray_clause_error(&self) -> Option<ArgonError> {
        let TokenKind::Ident(word) = self.peek_kind() else {
            return None;
        };
        if (word == "recover" || word == "ensure")
            && matches!(self.peek_next_kind(), TokenKind::LBrace | TokenKind::Ident(_))
        {
            return Some(
                ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("'{word}' must directly follow the block of a 'contain'"),
                )
                .at(self.peek().pos),
            );
        }
        None
    }
}
