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
use crate::ast::{BaseType, CasePattern, ComponentPattern, Pattern, Type};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

fn pattern_type(name: &str) -> Option<Type> {
    match name {
        "Int" => Some(Type::Int),
        "Float" | "Double" | "DOUBLE" => Some(Type::Float),
        "LongInt" | "LONGINT" => Some(Type::LongInt),
        "LongFloat" | "LONGFLOAT" | "LongDouble" | "LONGDOUBLE" => Some(Type::LongFloat),
        "Decimal" | "DECIMAL" => Some(Type::Decimal),
        "LongDecimal" | "LONGDECIMAL" => Some(Type::LongDecimal),
        "String" => Some(Type::String),
        "Bool" => Some(Type::Bool),
        "Array" => Some(Type::Array),
        "Fn" => Some(Type::Function),
        "Task" => Some(Type::Task),
        "Error" => Some(Type::Error),
        _ => None,
    }
}

fn element_type(ty: Type) -> Option<BaseType> {
    BaseType::from_type(ty)
}

impl Parser {
    pub(super) fn is_word(&self, word: &str) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(found) if found == word)
    }

    fn is_variant_pattern(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(_))
            && matches!(self.tokens.get(self.current + 1).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(self.tokens.get(self.current + 2).map(|t| &t.kind), Some(TokenKind::Ident(_)))
            && matches!(self.tokens.get(self.current + 3).map(|t| &t.kind), Some(TokenKind::LParen))
    }

    pub(super) fn parse_case_pattern(&mut self) -> Result<CasePattern> {
        if self.is_word("has") && matches!(self.peek_next_kind(), TokenKind::Ident(_)) {
            return self.parse_components();
        }
        let mut alternatives = vec![self.parse_pattern()?];
        while self.match_kind(&TokenKind::Pipe) {
            alternatives.push(self.parse_pattern()?);
        }
        Ok(CasePattern::Alternatives(alternatives))
    }

    fn parse_pattern(&mut self) -> Result<Pattern> {
        let type_name = match self.peek_kind() {
            TokenKind::Ident(name) => pattern_type(name),
            _ => None,
        };
        if let Some(mut ty) = type_name {
            let token = self.advance();
            if self.check(&TokenKind::LBracket) && matches!(self.peek_next_kind(), TokenKind::RBracket) {
                let base = element_type(ty).ok_or_else(|| {
                    ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        format!("'{ty}[]' is not a valid type pattern"),
                    )
                    .at(token.pos)
                })?;
                self.advance();
                self.advance();
                ty = Type::ArrayOf(base);
            }
            return Ok(Pattern::Type { ty, pos: token.pos });
        }
        if self.is_variant_pattern() {
            let enum_token = self.advance();
            self.advance();
            let variant = self.expect_identifier("a variant name")?;
            self.advance();
            let mut bindings = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    let pos = self.peek().pos;
                    let name = self.expect_identifier("a variable name for the payload")?;
                    bindings.push((name, pos));
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen, "')' after the payload names")?;
            let TokenKind::Ident(enum_name) = enum_token.kind else {
                return Err(ArgonError::new(ErrorKind::UnexpectedSyntax, "expected an enum name")
                    .at(enum_token.pos));
            };
            return Ok(Pattern::Variant {
                enum_name,
                variant,
                bindings,
                pos: enum_token.pos,
            });
        }
        let start = self.parse_expression()?;
        match self.peek_kind() {
            TokenKind::DotDot | TokenKind::DotDotLess => {
                let inclusive = self.advance().kind == TokenKind::DotDot;
                let end = self.parse_expression()?;
                Ok(Pattern::Range {
                    start,
                    end,
                    inclusive,
                })
            }
            _ => Ok(Pattern::Value(start)),
        }
    }

    fn parse_components(&mut self) -> Result<CasePattern> {
        self.advance();
        let mut components = Vec::new();
        loop {
            let pos = self.peek().pos;
            let name = self.expect_identifier("a component name after 'has'")?;
            let binding = if self.is_word("as") {
                self.advance();
                Some(self.expect_identifier("a variable name after 'as'")?)
            } else {
                None
            };
            components.push(ComponentPattern { name, binding, pos });
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        Ok(CasePattern::Components(components))
    }
}
