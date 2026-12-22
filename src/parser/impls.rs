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
use crate::ast::{generic_types, FunctionDecl, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn impl_ahead(&self) -> bool {
        let at = |offset: usize| self.tokens.get(self.current + offset).map(|t| &t.kind);
        matches!(at(0), Some(TokenKind::Ident(word)) if word == "impl")
            && matches!(at(1), Some(TokenKind::Ident(_)))
            && match at(2) {
                Some(TokenKind::LBrace) => true,
                Some(TokenKind::Ident(word)) => word == "of",
                _ => false,
            }
    }

    pub(super) fn parse_impl(&mut self, top_level: bool) -> Result<Stmt> {
        let keyword = self.advance();
        if !top_level {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "an 'impl' block must be at the top level of a file",
            )
            .at(keyword.pos));
        }
        let owner = match self.advance().kind {
            TokenKind::Ident(name) => name,
            _ => unreachable!("impl_ahead checked for a name"),
        };
        let generics = if self.is_word("of") {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };
        self.expect(TokenKind::LBrace, "'{' to start the impl block")?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let pos = self.peek().pos;
            if self.is_at_end() {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("missing '}}' to close 'impl {owner}'"),
                )
                .at(pos));
            }
            if self.async_fn_ahead() {
                self.skip_async();
            }
            if !self.check(&TokenKind::Fn) {
                let found = self.peek().kind.clone();
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("an impl block holds only methods ('fn'), found {found}"),
                )
                .at(pos));
            }
            self.method_generics = if generics.is_empty() {
                None
            } else {
                Some(generics.clone())
            };
            let parsed = self.parse_function_statement();
            self.method_generics = None;
            let Stmt::Function(decl) = parsed? else {
                unreachable!("parse_function_statement returns a function")
            };
            methods.push(self.finish_method(&owner, *decl)?);
        }
        self.expect(TokenKind::RBrace, "'}' to close the impl block")?;
        let mut methods = methods.into_iter();
        let Some(first) = methods.next() else {
            return Ok(Stmt::Block {
                body: Vec::new(),
                pos: keyword.pos,
            });
        };
        self.queued
            .extend(methods.map(|decl| Stmt::Function(Box::new(decl))));
        Ok(Stmt::Function(Box::new(first)))
    }

    fn finish_method(&self, owner: &str, mut decl: FunctionDecl) -> Result<FunctionDecl> {
        let method = decl.name.clone().unwrap_or_default();
        match decl.params.first() {
            Some(param) if param.name == "self" && param.default.is_none() => {
                if param.ty.is_some() {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "'self' takes no type annotation: its type is the one of the impl block",
                    )
                    .at(param.pos));
                }
            }
            _ => {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("the first parameter of the method '{method}' must be 'self'"),
                )
                .with_help("a function without 'self' belongs outside the impl block")
                .at(decl.pos))
            }
        }
        let arguments: Vec<crate::ast::Type> = (0..decl.generics.len())
            .map(|index| crate::ast::Type::Param(index as _))
            .collect();
        decl.params[0].ty = Some(generic_types::intern(owner, &arguments));
        decl.name = Some(format!("{owner}.{method}"));
        Ok(decl)
    }
}
