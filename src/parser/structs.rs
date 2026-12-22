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
use crate::ast::{FieldDecl, Stmt, StructDecl};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_struct(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let name = self.expect_identifier("a struct name")?;
        let generics = if self.is_word("of") {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };
        self.push_generic_scope(&generics);
        let fields = self.parse_struct_fields(&name);
        self.pop_generic_scope();
        Ok(Stmt::Struct(Box::new(StructDecl {
            name,
            generics,
            fields: fields?,
            pos: keyword.pos,
        })))
    }

    fn parse_struct_fields(&mut self, struct_name: &str) -> Result<Vec<FieldDecl>> {
        self.expect(TokenKind::LBrace, &format!("'{{' after 'struct {struct_name}'"))?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            if self.is_at_end() {
                let pos = self.peek().pos;
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("missing closing '}}' of 'struct {struct_name}'"),
                )
                .at(pos));
            }
            let pos = self.peek().pos;
            let name = self.expect_identifier("a field name")?;
            self.expect(TokenKind::Colon, &format!("':' and a type after the field '{name}'"))?;
            let ty = self.parse_type()?;
            self.reject_extra_map_args(ty, false)?;
            self.match_kind(&TokenKind::Comma);
            fields.push(FieldDecl { name, ty, pos });
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        Ok(fields)
    }
}
