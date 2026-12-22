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
use crate::ast::{Expr, FunctionDecl, Literal, Param, Stmt, UnaryOp};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn async_fn_ahead(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(word) if word == "async")
            && matches!(self.peek_next_kind(), TokenKind::Fn)
            && self.tokens_pos(1).line == self.peek().pos.line
    }

    pub(super) fn skip_async(&mut self) {
        self.advance();
        self.async_pending = true;
    }

    pub(super) fn await_ahead(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(word) if word == "await")
            && self.tokens_pos(1).line == self.peek().pos.line
            && matches!(
                self.peek_next_kind(),
                TokenKind::Ident(_)
                    | TokenKind::Int(_)
                    | TokenKind::Float(_)
                    | TokenKind::Num(..)
                    | TokenKind::Str(_)
                    | TokenKind::InterpBegin
                    | TokenKind::True
                    | TokenKind::False
                    | TokenKind::Null
                    | TokenKind::LParen
                    | TokenKind::LBracket
                    | TokenKind::Fn
                    | TokenKind::If
                    | TokenKind::Switch
                    | TokenKind::In
                    | TokenKind::Bang
                    | TokenKind::Minus
            )
    }

    pub(super) fn parse_function_statement(&mut self) -> Result<Stmt> {
        if !matches!(self.peek_next_kind(), TokenKind::Ident(_)) {
            let keyword = self.peek().clone();
            let found = self.peek_next_kind().clone();
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!(
                    "a function declaration needs a name, found {found} (anonymous functions are expressions, e.g. 'let f = fn(x) {{ ... }}')"
                ),
            )
            .at(keyword.pos));
        }
        Ok(Stmt::Function(Box::new(self.parse_function(true)?)))
    }

    pub(super) fn parse_function_expression(&mut self) -> Result<Expr> {
        if let TokenKind::Ident(name) = self.peek_next_kind().clone() {
            let pos = self.tokens_pos(1);
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!(
                    "an anonymous function cannot have a name ('{name}'); declare it with 'fn {name}(...)' as a statement or remove the name"
                ),
            )
            .at(pos));
        }
        self.enter(super::FUNCTION_LITERAL_COST)?;
        let decl = self.parse_function(false)?;
        self.depth -= super::FUNCTION_LITERAL_COST;
        Ok(Expr::Function {
            decl: Box::new(decl),
        })
    }

    fn parse_function(&mut self, named: bool) -> Result<FunctionDecl> {
        let is_async = std::mem::take(&mut self.async_pending);
        let keyword = self.advance();
        let name = if named {
            match self.advance().kind {
                TokenKind::Ident(name) => Some(name),
                _ => None,
            }
        } else {
            None
        };
        let inherited = self.method_generics.take();
        let generics = if named && self.is_word("of") {
            if inherited.is_some() {
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    "a method of a generic 'impl' cannot declare type parameters of its own",
                )
                .at(self.peek().pos));
            }
            self.parse_generic_params()?
        } else if let Some(inherited) = inherited {
            inherited
        } else {
            Vec::new()
        };
        self.push_generic_scope(&generics);
        let result = self.parse_function_rest(name, generics, keyword.pos, is_async);
        self.pop_generic_scope();
        result
    }

    fn parse_function_rest(
        &mut self,
        name: Option<String>,
        generics: Vec<crate::ast::GenericParam>,
        pos: crate::errors::Position,
        is_async: bool,
    ) -> Result<FunctionDecl> {
        self.expect(TokenKind::LParen, "'(' to start the parameter list")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                params.push(self.parse_param()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "')' to close the parameter list")?;
        let return_type = if self.match_kind(&TokenKind::Arrow) {
            let ty = self.parse_type()?;
            self.reject_extra_map_args(ty, false)?;
            Some(ty)
        } else {
            None
        };
        let body = self.parse_block()?;
        Ok(FunctionDecl {
            name,
            generics,
            params,
            return_type,
            body,
            pos,
            is_async,
        })
    }

    fn parse_param(&mut self) -> Result<Param> {
        let pos = self.peek().pos;
        let name = self.expect_identifier("a parameter name")?;
        let ty = if self.match_kind(&TokenKind::Colon) {
            let ty = self.parse_type()?;
            self.reject_extra_map_args(ty, true)?;
            Some(ty)
        } else {
            None
        };
        let default = if self.match_kind(&TokenKind::Assign) {
            let expr = self.parse_expression()?;
            Some(literal_default(&expr)?)
        } else {
            None
        };
        Ok(Param {
            name,
            ty,
            default,
            pos,
        })
    }

    pub(super) fn parse_return(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let next = self.peek();
        let has_value = !matches!(next.kind, TokenKind::RBrace | TokenKind::Eof)
            && next.pos.line == keyword.pos.line;
        let value = if has_value {
            Some(self.parse_expression()?)
        } else {
            None
        };
        Ok(Stmt::Return {
            value,
            pos: keyword.pos,
        })
    }
}

fn literal_default(expr: &Expr) -> Result<Literal> {
    match expr {
        Expr::Literal { value, .. } => Ok(value.clone()),
        Expr::Unary {
            op: UnaryOp::Negate,
            operand,
            ..
        } => match operand.as_ref() {
            Expr::Literal {
                value: Literal::Int(n),
                ..
            } => Ok(Literal::Int(-n)),
            Expr::Literal {
                value: Literal::Float(n),
                ..
            } => Ok(Literal::Float(-n)),
            Expr::Literal {
                value: Literal::Num(kind, text),
                ..
            } => Ok(Literal::Num(*kind, format!("-{text}"))),
            _ => Err(not_a_literal(expr)),
        },
        _ => Err(not_a_literal(expr)),
    }
}

fn not_a_literal(expr: &Expr) -> ArgonError {
    ArgonError::new(
        ErrorKind::UnexpectedSyntax,
        "a default parameter value must be a literal (a number, string, true, false or null)",
    )
    .at(expr.position())
}
