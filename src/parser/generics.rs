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
use crate::ast::generic_types;
use crate::ast::{Expr, GenericParam, Type, MAP_TYPE_NAME};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_generic_params(&mut self) -> Result<Vec<GenericParam>> {
        self.advance();
        let mut params: Vec<GenericParam> = Vec::new();
        loop {
            let pos = self.peek().pos;
            let name = self.expect_identifier("a generic parameter name after 'of'")?;
            if params.iter().any(|param| param.name == name) {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("the generic parameter '{name}' is declared twice"),
                )
                .at(pos));
            }
            let constraint = if self.match_kind(&TokenKind::Colon) {
                Some(self.expect_identifier("a constraint name after ':'")?)
            } else {
                None
            };
            params.push(GenericParam {
                name,
                constraint,
                pos,
            });
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        if params.len() > 255 {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "too many generic parameters",
            )
            .at(params[255].pos));
        }
        Ok(params)
    }

    pub(super) fn push_generic_scope(&mut self, params: &[GenericParam]) {
        self.generic_scopes
            .push(params.iter().map(|param| param.name.clone()).collect());
    }

    pub(super) fn pop_generic_scope(&mut self) {
        self.generic_scopes.pop();
    }

    pub(super) fn lookup_generic(&self, name: &str, pos: Position) -> Result<Option<Type>> {
        for (depth, scope) in self.generic_scopes.iter().enumerate().rev() {
            if let Some(index) = scope.iter().position(|candidate| candidate == name) {
                if depth + 1 != self.generic_scopes.len() {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidGeneric,
                        format!("the generic parameter '{name}' of an enclosing declaration cannot be used here; declare it again with 'of {name}'"),
                    )
                    .at(pos));
                }
                return Ok(Some(Type::Param(index as u8)));
            }
        }
        Ok(None)
    }

    pub(super) fn resolve_type_name(&mut self, name: &str, pos: Position) -> Result<Type> {
        if let Some(param) = self.lookup_generic(name, pos)? {
            return Ok(param);
        }
        if let Some(ty) = Type::from_name(name) {
            return Ok(ty);
        }
        if name == MAP_TYPE_NAME {
            return self.parse_map_type(pos);
        }
        let args = if self.is_word("of") {
            self.advance();
            self.parse_type_args()?
        } else {
            Vec::new()
        };
        Ok(generic_types::intern(name, &args))
    }

    pub(super) fn parse_type_args(&mut self) -> Result<Vec<Type>> {
        let mut args = vec![self.parse_type()?];
        while self.check(&TokenKind::Comma) && !self.comma_starts_parameter() {
            self.advance();
            args.push(self.parse_type()?);
        }
        Ok(args)
    }

    pub(super) fn comma_starts_parameter(&self) -> bool {
        matches!(
            (
                self.tokens.get(self.current + 1).map(|t| &t.kind),
                self.tokens.get(self.current + 2).map(|t| &t.kind)
            ),
            (Some(TokenKind::Ident(_)), Some(TokenKind::Colon))
        )
    }

    pub(super) fn parse_generic_instantiation(&mut self) -> Result<Expr> {
        let name_token = self.advance();
        let TokenKind::Ident(mut name) = name_token.kind.clone() else {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "expected a name before 'of'",
            )
            .at(name_token.pos));
        };
        while self.check(&TokenKind::Dot) && matches!(self.peek_next_kind(), TokenKind::Ident(_)) {
            self.advance();
            name.push('.');
            name.push_str(&self.expect_identifier("a name after '.'")?);
        }
        self.advance();
        let is_map = name == MAP_TYPE_NAME;
        let saved = std::mem::replace(&mut self.plain_type_names, !is_map);
        let type_args = self.parse_type_args();
        self.plain_type_names = saved;
        let type_args = type_args?;
        if is_map && self.check(&TokenKind::LBrace) {
            let &[key, value] = type_args.as_slice() else {
                return Err(ArgonError::new(
                    ErrorKind::InvalidGeneric,
                    format!(
                        "'Map' takes exactly two type arguments, a key type and a value type, found {}",
                        type_args.len()
                    ),
                )
                .at(name_token.pos));
            };
            return self.parse_map_literal(Some(Type::map_of(key, value)));
        }
        if self.check(&TokenKind::Dot) {
            self.advance();
            let variant = self.expect_identifier("a variant name after '.'")?;
            let pos = self.peek().pos;
            let args = if self.check(&TokenKind::LParen) {
                Some(self.parse_call_arguments(&variant)?)
            } else {
                None
            };
            return Ok(Expr::GenericVariant {
                name,
                type_args,
                variant,
                args,
                name_pos: name_token.pos,
                pos,
            });
        }
        if !self.check(&TokenKind::LParen) {
            let found = self.peek();
            if is_map {
                return Err(ArgonError::new(
                    ErrorKind::InvalidGeneric,
                    format!("expected '{{' to start the entries of the mapping, found {}", found.kind),
                )
                .at(found.pos));
            }
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!("expected '(' or '.Variant' after the type arguments of '{name}', found {}", found.kind),
            )
            .at(found.pos));
        }
        let pos = self.peek().pos;
        let args = self.parse_call_arguments(&name)?;
        Ok(Expr::GenericCall {
            name,
            type_args,
            args,
            name_pos: name_token.pos,
            pos,
        })
    }
}
