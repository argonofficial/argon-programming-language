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
use crate::ast::{
    ExportDecl, ExportKind, ImportDecl, ImportItem, ImportKind, ModulePath, Stmt,
};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::lexer::TokenKind;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModuleStatement {
    ExportDeclaration,
    ExportNames,
    ExportMisplaced,
    Import,
    From,
    Lazy,
}

impl Parser {
    #[inline(never)]
    fn module_statement(&self) -> Option<ModuleStatement> {
        let TokenKind::Ident(word) = self.peek_kind() else {
            return None;
        };
        let next = self.peek_next_kind();
        let same_line = self.tokens_pos(1).line == self.peek().pos.line;
        match word.as_str() {
            "export" => match next {
                TokenKind::Fn | TokenKind::Struct | TokenKind::Enum | TokenKind::Let => {
                    Some(ModuleStatement::ExportDeclaration)
                }
                TokenKind::Ident(word)
                    if same_line
                        && word == "async"
                        && matches!(self.peek_nth_kind(2), TokenKind::Fn) =>
                {
                    Some(ModuleStatement::ExportDeclaration)
                }
                TokenKind::Ident(name) if same_line && name != "of" => {
                    Some(ModuleStatement::ExportNames)
                }
                TokenKind::Assign
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::Dot
                | TokenKind::PlusEq
                | TokenKind::MinusEq
                | TokenKind::StarEq
                | TokenKind::SlashEq
                | TokenKind::PercentEq
                | TokenKind::PlusPlus
                | TokenKind::MinusMinus
                | TokenKind::Ident(_)
                | TokenKind::Eof => None,
                _ if same_line => Some(ModuleStatement::ExportMisplaced),
                _ => None,
            },
            "lazy"
                if same_line
                    && matches!(next, TokenKind::Ident(word) if word == "import" || word == "from")
                    && matches!(self.peek_nth_kind(2), TokenKind::Ident(_)) =>
            {
                Some(ModuleStatement::Lazy)
            }
            "import" if same_line && matches!(next, TokenKind::Ident(_)) => {
                Some(ModuleStatement::Import)
            }
            "from" if same_line && matches!(next, TokenKind::Ident(_)) => {
                Some(ModuleStatement::From)
            }
            _ => None,
        }
    }

    #[inline(never)]
    pub(super) fn parse_module_statement(&mut self, top_level: bool) -> Result<Option<Stmt>> {
        let Some(kind) = self.module_statement() else {
            return Ok(None);
        };
        let keyword = self.peek().clone();
        let word = match &keyword.kind {
            TokenKind::Ident(word) => word.clone(),
            _ => String::new(),
        };
        if !top_level {
            let what = if kind == ModuleStatement::Import
                || kind == ModuleStatement::From
                || kind == ModuleStatement::Lazy
            {
                ErrorKind::InvalidImport
            } else {
                ErrorKind::InvalidExport
            };
            return Err(ArgonError::new(
                what,
                format!(
                    "'{word}' can only appear at the top level of a module, not inside a function, block, loop, condition or other nested scope"
                ),
            )
            .with_help(format!(
                "move the '{word}' statement out of the nested scope, to the top of the file"
            ))
            .at(keyword.pos));
        }
        let statement = match kind {
            ModuleStatement::ExportDeclaration => self.parse_export_declaration()?,
            ModuleStatement::ExportNames => self.parse_export_names()?,
            ModuleStatement::ExportMisplaced => {
                self.advance();
                let found = self.peek();
                return Err(ArgonError::new(
                    ErrorKind::InvalidExport,
                    format!(
                        "expected a declaration ('fn', 'struct', 'enum' or 'let') or a name after 'export', found {}",
                        found.kind
                    ),
                )
                .with_help("write 'export fn name(...)' or list declared names: 'export name1, name2'")
                .at(found.pos));
            }
            ModuleStatement::Import => self.parse_import()?,
            ModuleStatement::From => self.parse_from_import()?,
            ModuleStatement::Lazy => {
                self.advance();
                let statement = match self.module_statement() {
                    Some(ModuleStatement::From) => self.parse_from_import()?,
                    _ => self.parse_import()?,
                };
                match statement {
                    Stmt::Import(mut decl) => {
                        decl.lazy = true;
                        Stmt::Import(decl)
                    }
                    other => other,
                }
            }
        };
        Ok(Some(statement))
    }

    fn parse_export_declaration(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let declaration = self.parse_statement_nested()?;
        Ok(Stmt::Export(Box::new(ExportDecl {
            kind: ExportKind::Declaration(Box::new(declaration)),
            pos: keyword.pos,
        })))
    }

    fn parse_export_names(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let mut names = Vec::new();
        loop {
            let pos = self.peek().pos;
            let name = match self.peek_kind().clone() {
                TokenKind::Ident(name) => {
                    self.advance();
                    name
                }
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidExport,
                        format!("expected a declared name to export, found {other}"),
                    )
                    .with_help("separate the names with commas: 'export add, subtract'")
                    .at(pos))
                }
            };
            names.push((name, pos));
            if self.check(&TokenKind::Comma) {
                self.advance();
                continue;
            }
            break;
        }
        if let TokenKind::Ident(_) = self.peek_kind() {
            if self.peek().pos.line == self.prev_line() {
                let found = self.peek();
                return Err(ArgonError::new(
                    ErrorKind::InvalidExport,
                    format!("expected ',' or the end of the statement after the exported name, found {}", found.kind),
                )
                .with_help("separate the names with commas: 'export add, subtract'")
                .at(found.pos));
            }
        }
        Ok(Stmt::Export(Box::new(ExportDecl {
            kind: ExportKind::Names(names),
            pos: keyword.pos,
        })))
    }

    fn parse_module_path(&mut self) -> Result<ModulePath> {
        let pos = self.peek().pos;
        let mut segments = Vec::new();
        loop {
            let token = self.advance();
            match token.kind {
                TokenKind::Ident(segment) => segments.push(segment),
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidImport,
                        format!("expected a module name, found {other}"),
                    )
                    .with_help("module paths look like 'math' or 'collections.arrays'")
                    .at(token.pos))
                }
            }
            if self.check(&TokenKind::Dot) {
                self.advance();
                continue;
            }
            break;
        }
        Ok(ModulePath { segments, pos })
    }

    fn at_alias_word(&self) -> bool {
        self.is_word("as") && self.peek().pos.line == self.prev_line()
    }

    pub(super) fn parse_builtin_directive(&mut self, top_level: bool) -> Result<Stmt> {
        let directive = self.advance();
        if !top_level {
            return Err(ArgonError::new(
                ErrorKind::InvalidImport,
                "'#builtin' can only appear at the top level of a module, in front of an import",
            )
            .at(directive.pos));
        }
        let importing = match self.module_statement() {
            Some(ModuleStatement::Import) => true,
            Some(ModuleStatement::From) => false,
            _ => {
                let found = self.peek();
                return Err(ArgonError::new(
                    ErrorKind::InvalidImport,
                    format!("expected 'import' or 'from' after '#builtin', found {}", found.kind),
                )
                .with_help("write '#builtin import io' or '#builtin from io import read_lines'")
                .at(found.pos));
            }
        };
        let statement = if importing { self.parse_import()? } else { self.parse_from_import()? };
        match statement {
            Stmt::Import(mut decl) => {
                decl.builtin = Some(directive.pos);
                Ok(Stmt::Import(decl))
            }
            other => Ok(other),
        }
    }

    fn parse_import(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let path = self.parse_module_path()?;
        let alias = if self.at_alias_word() {
            self.advance();
            let pos = self.peek().pos;
            let name = self.expect_identifier("an alias name after 'as'")?;
            Some((name, pos))
        } else {
            None
        };
        if self.check(&TokenKind::Comma) {
            let comma = self.peek().pos;
            return Err(ArgonError::new(
                ErrorKind::InvalidImport,
                "an 'import' names one module; write one 'import' statement per module",
            )
            .with_help("or use 'from module import a, b' to import several names")
            .at(comma));
        }
        Ok(Stmt::Import(Box::new(ImportDecl {
            path,
            kind: ImportKind::Module { alias },
            pos: keyword.pos,
            builtin: None,
            lazy: false,
        })))
    }

    fn parse_from_import(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let path = self.parse_module_path()?;
        if !self.is_word("import") {
            let found = self.peek();
            return Err(ArgonError::new(
                ErrorKind::InvalidImport,
                format!("expected 'import' after 'from {}', found {}", path.dotted(), found.kind),
            )
            .with_help(format!("write 'from {} import name'", path.dotted()))
            .at(found.pos));
        }
        self.advance();
        if self.check(&TokenKind::Star) {
            let star = self.advance();
            return Ok(Stmt::Import(Box::new(ImportDecl {
                path,
                kind: ImportKind::Wildcard { pos: star.pos },
                pos: keyword.pos,
                builtin: None,
            lazy: false,
            })));
        }
        let mut items: Vec<ImportItem> = Vec::new();
        loop {
            let pos = self.peek().pos;
            let name = match self.peek_kind().clone() {
                TokenKind::Ident(name) => {
                    self.advance();
                    name
                }
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidImport,
                        format!("expected the name of a declaration to import, found {other}"),
                    )
                    .with_help("write 'from module import name', 'from module import a, b' or 'from module import *'")
                    .at(pos))
                }
            };
            let alias = if self.at_alias_word() {
                self.advance();
                Some(self.expect_identifier("an alias name after 'as'")?)
            } else {
                None
            };
            items.push(ImportItem { name, alias, pos });
            if self.check(&TokenKind::Comma) {
                self.advance();
                continue;
            }
            break;
        }
        Ok(Stmt::Import(Box::new(ImportDecl {
            path,
            kind: ImportKind::Names(items),
            pos: keyword.pos,
            builtin: None,
            lazy: false,
        })))
    }

    pub(super) fn qualified_generic_ahead(&self) -> bool {
        let mut offset = 0;
        let mut dots = 0;
        loop {
            if !matches!(self.token_kind_at(offset), Some(TokenKind::Ident(_))) {
                return false;
            }
            match self.token_kind_at(offset + 1) {
                Some(TokenKind::Dot) => {
                    dots += 1;
                    offset += 2;
                }
                Some(TokenKind::Ident(word)) => return dots > 0 && word == "of",
                _ => return false,
            }
        }
    }

    pub(super) fn token_kind_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.current + offset).map(|t| &t.kind)
    }
}
