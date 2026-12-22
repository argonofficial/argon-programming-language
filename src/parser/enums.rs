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
use crate::ast::{EnumDecl, Stmt, VariantDecl};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_enum(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let name = self.expect_identifier("an enum name")?;
        let generics = if self.is_word("of") {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };
        self.push_generic_scope(&generics);
        let variants = self.parse_enum_variants(&name);
        self.pop_generic_scope();
        Ok(Stmt::Enum(Box::new(EnumDecl {
            name,
            generics,
            variants: variants?,
            pos: keyword.pos,
        })))
    }

    fn parse_enum_variants(&mut self, enum_name: &str) -> Result<Vec<VariantDecl>> {
        self.expect(TokenKind::LBrace, &format!("'{{' after 'enum {enum_name}'"))?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            if self.is_at_end() {
                let pos = self.peek().pos;
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("missing closing '}}' of 'enum {enum_name}'"),
                )
                .at(pos));
            }
            let pos = self.peek().pos;
            let name = self.expect_identifier("a variant name")?;
            let mut payload = Vec::new();
            if self.match_kind(&TokenKind::LParen) {
                if !self.check(&TokenKind::RParen) {
                    loop {
                        payload.push(self.parse_type()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(TokenKind::RParen, "')' after the payload types")?;
            }
            self.match_kind(&TokenKind::Comma);
            variants.push(VariantDecl { name, payload, pos });
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        Ok(variants)
    }
}
