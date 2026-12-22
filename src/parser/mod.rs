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

mod arrays;
mod common;
mod expressions;
mod functions;
mod impls;
mod if_else;
mod input;
mod contain;
mod defer;
mod enums;
mod generics;
mod loops;
mod maps;
mod modules;
mod raise;
mod recover;
mod structs;
mod switch;
mod switch_expressions;
mod switch_patterns;
mod variables;

use crate::ast::{Program, Stmt};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::lexer::{Token, TokenKind};

const MAX_DEPTH: usize = 400;
const NESTING_COST: usize = 3;
const FUNCTION_LITERAL_COST: usize = 6;

pub struct Parser {
    tokens: Vec<Token>,
    current: usize,
    depth: usize,
    generic_scopes: Vec<Vec<String>>,
    at_top_level: bool,
    plain_type_names: bool,
    queued: Vec<Stmt>,
    method_generics: Option<Vec<crate::ast::GenericParam>>,
    async_pending: bool,
}

pub fn parse(tokens: Vec<Token>) -> Result<Program> {
    crate::stack::on_large_stack("argon-parser", move || Parser::new(tokens).parse_program())
}

impl Parser {
    pub fn new(mut tokens: Vec<Token>) -> Self {
        if !matches!(tokens.last().map(|t| &t.kind), Some(TokenKind::Eof)) {
            let pos = tokens.last().map_or(Position::new(1, 1), |t| t.pos);
            tokens.push(Token::new(TokenKind::Eof, pos));
        }
        Parser {
            tokens,
            current: 0,
            depth: 0,
            generic_scopes: Vec::new(),
            at_top_level: false,
            plain_type_names: false,
            queued: Vec::new(),
            method_generics: None,
            async_pending: false,
        }
    }

    pub fn parse_program(&mut self) -> Result<Program> {
        let mut statements = Vec::new();
        while !self.is_at_end() {
            self.at_top_level = true;
            statements.push(self.parse_statement()?);
            statements.append(&mut self.queued);
        }
        Ok(Program { statements })
    }

    pub(super) fn parse_statement_nested(&mut self) -> Result<Stmt> {
        self.at_top_level = false;
        self.parse_statement()
    }

    pub(crate) fn parse_statement(&mut self) -> Result<Stmt> {
        let top_level = std::mem::take(&mut self.at_top_level);
        if self.async_fn_ahead() {
            self.skip_async();
            return self.parse_function_statement();
        }
        if self.impl_ahead() {
            return self.parse_impl(top_level);
        }
        if matches!(self.peek_kind(), TokenKind::BuiltinDirective) {
            return self.parse_builtin_directive(top_level);
        }
        if matches!(self.peek_kind(), TokenKind::Ident(_)) {
            if let Some(statement) = self.parse_module_statement(top_level)? {
                return Ok(statement);
            }
        }
        match self.peek_kind() {
            TokenKind::Let => self.parse_let(),
            TokenKind::Ident(_) => {
                if let Some(error) = self.stray_clause_error() {
                    return Err(error);
                }
                if matches!(self.peek_next_kind(), TokenKind::Assign) {
                    self.parse_assignment()
                } else {
                    self.parse_postfix_statement()
                }
            }
            TokenKind::Fn => self.parse_function_statement(),
            TokenKind::Return => self.parse_return(),
            TokenKind::Out => self.parse_out(),
            TokenKind::Outln => self.parse_outln(),
            TokenKind::In => self.parse_input_statement(),
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for(),
            TokenKind::Switch => self.parse_switch_statement(),
            TokenKind::Contain => self.parse_contain(),
            TokenKind::Defer => self.parse_defer(),
            TokenKind::Struct => self.parse_struct(),
            TokenKind::Enum => self.parse_enum(),
            TokenKind::LBrace => self.parse_bare_block(),
            TokenKind::Raise => self.parse_raise(),
            TokenKind::PlusPlus | TokenKind::MinusMinus => self.parse_prefix_step(),
            TokenKind::Break => self.parse_break(),
            TokenKind::Continue => self.parse_continue(),
            TokenKind::RBrace => {
                let pos = self.peek().pos;
                Err(ArgonError::new(ErrorKind::UnexpectedSyntax, "unmatched '}'").at(pos))
            }
            other => {
                let message = format!("unexpected {other}: expected a statement");
                let pos = self.peek().pos;
                Err(ArgonError::new(ErrorKind::UnexpectedSyntax, message).at(pos))
            }
        }
    }
}
