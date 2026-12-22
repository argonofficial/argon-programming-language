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
use crate::ast::{CasePattern, DefaultArm, Stmt, SwitchArm, SwitchNode};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

impl Parser {
    pub(super) fn parse_switch_statement(&mut self) -> Result<Stmt> {
        let node = self.parse_switch(false)?;
        Ok(Stmt::Switch {
            node: Box::new(node),
        })
    }

    pub(super) fn parse_switch(&mut self, is_expression: bool) -> Result<SwitchNode> {
        let keyword = self.advance();
        let subject = self.parse_expression()?;
        self.expect(TokenKind::LBrace, "'{' after the value of 'switch'")?;
        self.enter(super::NESTING_COST)?;
        let mut arms: Vec<SwitchArm> = Vec::new();
        let mut default: Option<DefaultArm> = None;
        while !self.check(&TokenKind::RBrace) {
            if self.is_at_end() {
                let pos = self.peek().pos;
                return Err(
                    ArgonError::new(ErrorKind::UnexpectedSyntax, "missing closing '}' of 'switch'")
                        .at(pos),
                );
            }
            if self.is_word("case") {
                let case = self.advance();
                if default.is_some() {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "'default' must be the last case of a switch",
                    )
                    .at(case.pos));
                }
                arms.push(self.parse_case(case.pos, is_expression)?);
            } else if self.is_word("default") {
                let word = self.advance();
                if default.is_some() {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "a switch can have only one 'default'",
                    )
                    .at(word.pos));
                }
                self.expect(TokenKind::FatArrow, "'=>' after 'default'")?;
                let body = self.parse_switch_body(is_expression)?;
                default = Some(DefaultArm {
                    body,
                    pos: word.pos,
                });
            } else {
                let found = self.peek();
                return Err(ArgonError::new(
                    ErrorKind::UnexpectedSyntax,
                    format!("expected 'case' or 'default' in a switch, found {}", found.kind),
                )
                .at(found.pos));
            }
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        self.depth -= super::NESTING_COST;
        Ok(SwitchNode {
            subject,
            arms,
            default,
            is_expression,
            pos: keyword.pos,
        })
    }

    fn parse_case(&mut self, pos: crate::errors::Position, is_expression: bool) -> Result<SwitchArm> {
        let pattern = self.parse_case_pattern()?;
        let mut binding = None;
        if self.is_word("as") {
            let as_word = self.advance();
            match &pattern {
                CasePattern::Alternatives(alternatives) if alternatives.len() > 1 => {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "'as' cannot be combined with '|' alternatives: it would be ambiguous which alternative the name refers to",
                    )
                    .at(as_word.pos));
                }
                CasePattern::Components(_) => {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "name a component with 'has Component as name'",
                    )
                    .at(as_word.pos));
                }
                CasePattern::Alternatives(_) => {}
            }
            let name_pos = self.peek().pos;
            let name = self.expect_identifier("a variable name after 'as'")?;
            binding = Some((name, name_pos));
        }
        let guard = if self.is_word("when") {
            self.advance();
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.expect(TokenKind::FatArrow, "'=>' after the case pattern")?;
        let body = self.parse_switch_body(is_expression)?;
        Ok(SwitchArm {
            pattern,
            binding,
            guard,
            body,
            pos,
        })
    }
}
