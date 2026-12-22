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
use crate::ast::{BinaryOp, Expr, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::{Token, TokenKind};

pub(super) fn binary_op_info(kind: &TokenKind) -> Option<(u8, BinaryOp)> {
    let info = match kind {
        TokenKind::OrOr => (1, BinaryOp::Or),
        TokenKind::QuestionQuestion => (1, BinaryOp::Coalesce),
        TokenKind::AndAnd => (2, BinaryOp::And),
        TokenKind::EqEq => (3, BinaryOp::Equal),
        TokenKind::BangEq => (3, BinaryOp::NotEqual),
        TokenKind::Less => (4, BinaryOp::Less),
        TokenKind::Greater => (4, BinaryOp::Greater),
        TokenKind::LessEq => (4, BinaryOp::LessEqual),
        TokenKind::GreaterEq => (4, BinaryOp::GreaterEqual),
        TokenKind::Plus => (5, BinaryOp::Add),
        TokenKind::Minus => (5, BinaryOp::Sub),
        TokenKind::Star => (6, BinaryOp::Mul),
        TokenKind::Slash => (6, BinaryOp::Div),
        TokenKind::Percent => (6, BinaryOp::Mod),
        _ => return None,
    };
    Some(info)
}

impl Parser {
    pub(super) fn peek(&self) -> &Token {
        &self.tokens[self.current.min(self.tokens.len() - 1)]
    }

    pub(super) fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    pub(super) fn tokens_pos(&self, offset: usize) -> crate::errors::Position {
        let index = (self.current + offset).min(self.tokens.len() - 1);
        self.tokens[index].pos
    }

    pub(super) fn prev_line(&self) -> usize {
        let index = self.current.saturating_sub(1).min(self.tokens.len() - 1);
        self.tokens[index].pos.line
    }

    pub(super) fn peek_next_kind(&self) -> &TokenKind {
        let index = (self.current + 1).min(self.tokens.len() - 1);
        &self.tokens[index].kind
    }

    pub(super) fn peek_nth_kind(&self, offset: usize) -> &TokenKind {
        let index = (self.current + offset).min(self.tokens.len() - 1);
        &self.tokens[index].kind
    }

    pub(super) fn enter(&mut self, cost: usize) -> Result<()> {
        self.depth += cost;
        if self.depth > super::MAX_DEPTH {
            let pos = self.peek().pos;
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!(
                    "program is nested too deeply (limit is {} levels)",
                    super::MAX_DEPTH
                ),
            )
            .at(pos));
        }
        Ok(())
    }

    pub(super) fn is_at_end(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    pub(super) fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        if !self.is_at_end() {
            self.current += 1;
        }
        token
    }

    pub(super) fn check(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    pub(super) fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    pub(super) fn expect(&mut self, kind: TokenKind, what: &str) -> Result<Token> {
        if self.check(&kind) {
            Ok(self.advance())
        } else {
            let found = self.peek();
            Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!("expected {what}, found {}", found.kind),
            )
            .at(found.pos))
        }
    }

    pub(super) fn parse_block(&mut self) -> Result<Vec<Stmt>> {
        self.expect(TokenKind::LBrace, "'{' to start a block")?;
        self.enter(super::NESTING_COST)?;
        let mut statements = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            if self.is_at_end() {
                let pos = self.peek().pos;
                return Err(
                    ArgonError::new(ErrorKind::UnexpectedSyntax, "missing closing '}'").at(pos),
                );
            }
            statements.push(self.parse_statement()?);
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        self.depth -= super::NESTING_COST;
        Ok(statements)
    }

    pub(super) fn parse_out(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let args = self.parse_call_arguments("out")?;
        Ok(Stmt::Out {
            args,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_outln(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let args = self.parse_call_arguments("outln")?;
        Ok(Stmt::Outln {
            args,
            pos: keyword.pos,
        })
    }

    pub(super) fn parse_call_arguments(&mut self, name: &str) -> Result<Vec<Expr>> {
        self.expect(TokenKind::LParen, &format!("'(' after '{name}'"))?;
        let mut args = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                args.push(self.parse_expression()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, &format!("')' to close '{name}'"))?;
        Ok(args)
    }
}
