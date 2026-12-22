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

use super::loader::{LoadedModule, ModuleId};
use crate::ast::{ExportKind, Program, Stmt};
use crate::errors::{ArgonError, ErrorKind, Position, Result, MODULE_SEPARATOR};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclKind {
    Function,
    Struct,
    Enum,
    Variable,
    NativeFunction,
    Constant,
}

impl DeclKind {
    pub fn describe(self) -> &'static str {
        match self {
            DeclKind::Function => "function",
            DeclKind::Struct => "struct",
            DeclKind::Enum => "enum",
            DeclKind::Variable => "variable",
            DeclKind::NativeFunction => "function",
            DeclKind::Constant => "constant",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub name: String,
    pub kind: DeclKind,
    pub pos: Position,
    pub exported: bool,
    pub export_pos: Option<Position>,
}

#[derive(Debug, Clone)]
pub struct ModuleInfo {
    pub id: ModuleId,
    pub name: String,
    pub prefix: String,
    pub file_id: u32,
    pub decls: Vec<Decl>,
    index: HashMap<String, usize>,
    pub exports: Vec<usize>,
    pub stateful: bool,
    pub native: bool,
}

impl ModuleInfo {
    pub fn declared(&self, name: &str) -> Option<&Decl> {
        self.index.get(name).map(|&i| &self.decls[i])
    }

    pub fn exported(&self, name: &str) -> Option<&Decl> {
        self.declared(name).filter(|decl| decl.exported)
    }

    pub fn exported_decls(&self) -> impl Iterator<Item = &Decl> {
        self.exports.iter().map(|&i| &self.decls[i])
    }

    pub fn mangle(&self, name: &str) -> String {
        if self.prefix.is_empty() {
            name.to_string()
        } else {
            format!("{}{MODULE_SEPARATOR}{name}", self.prefix)
        }
    }

    pub fn export_list(&self) -> String {
        let names: Vec<String> = self
            .exported_decls()
            .take(8)
            .map(|d| format!("'{}'", d.name))
            .collect();
        let more = self.exports.len().saturating_sub(8);
        if names.is_empty() {
            "it exports nothing".to_string()
        } else if more > 0 {
            format!("it exports {} and {more} more", names.join(", "))
        } else {
            format!("it exports {}", names.join(", "))
        }
    }
}

fn declaration(statement: &Stmt) -> Option<(String, DeclKind, Position)> {
    match statement {
        Stmt::Function(decl) => decl
            .name
            .clone()
            .map(|name| (name, DeclKind::Function, decl.pos)),
        Stmt::Struct(decl) => Some((decl.name.clone(), DeclKind::Struct, decl.pos)),
        Stmt::Enum(decl) => Some((decl.name.clone(), DeclKind::Enum, decl.pos)),
        Stmt::Let { name, pos, .. } => Some((name.clone(), DeclKind::Variable, *pos)),
        _ => None,
    }
}

fn runs_code(statement: &Stmt) -> bool {
    match statement {
        Stmt::Function(_) | Stmt::Struct(_) | Stmt::Enum(_) | Stmt::Import(_) => false,
        Stmt::Export(decl) => match &decl.kind {
            ExportKind::Declaration(inner) => runs_code(inner),
            ExportKind::Names(_) => false,
        },
        _ => true,
    }
}

fn native_info(module: &LoadedModule, prefix: String) -> ModuleInfo {
    let mut info = ModuleInfo {
        id: module.id,
        name: module.name.clone(),
        prefix,
        file_id: 0,
        decls: Vec::new(),
        index: HashMap::new(),
        exports: Vec::new(),
        stateful: false,
        native: true,
    };
    if let Some(builtin) = crate::builtin_modules::registry().module(&module.name) {
        let members = builtin
            .constants
            .iter()
            .map(|constant| (constant.name, DeclKind::Constant))
            .chain(
                builtin
                    .functions
                    .iter()
                    .map(|function| (function.name, DeclKind::NativeFunction)),
            );
        for (name, kind) in members {
            info.index.insert(name.to_string(), info.decls.len());
            info.exports.push(info.decls.len());
            info.decls.push(Decl {
                name: name.to_string(),
                kind,
                pos: Position::UNKNOWN,
                exported: true,
                export_pos: None,
            });
        }
    }
    info
}

pub fn analyze(module: &LoadedModule, prefix: String) -> Result<ModuleInfo> {
    if module.native {
        return Ok(native_info(module, prefix));
    }
    let program: &Program = &module.program;
    let mut info = ModuleInfo {
        id: module.id,
        name: module.name.clone(),
        prefix,
        file_id: module.file_id,
        decls: Vec::new(),
        index: HashMap::new(),
        exports: Vec::new(),
        stateful: program.statements.iter().any(runs_code),
        native: false,
    };
    for statement in &program.statements {
        let declared = match statement {
            Stmt::Export(decl) => match &decl.kind {
                ExportKind::Declaration(inner) => declaration(inner),
                ExportKind::Names(_) => None,
            },
            other => declaration(other),
        };
        if let Some((name, kind, pos)) = declared {
            if !info.index.contains_key(&name) {
                info.index.insert(name.clone(), info.decls.len());
                info.decls.push(Decl {
                    name,
                    kind,
                    pos,
                    exported: false,
                    export_pos: None,
                });
            }
        }
    }
    for statement in &program.statements {
        let Stmt::Export(decl) = statement else {
            continue;
        };
        match &decl.kind {
            ExportKind::Declaration(inner) => {
                let Some((name, _, _)) = declaration(inner) else {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidExport,
                        "only a function, struct, enum or variable declaration can be exported",
                    )
                    .at(decl.pos));
                };
                export_name(&mut info, &name, decl.pos)?;
            }
            ExportKind::Names(names) => {
                for (name, pos) in names {
                    export_name(&mut info, name, *pos)?;
                }
            }
        }
    }
    Ok(info)
}

fn export_name(info: &mut ModuleInfo, name: &str, pos: Position) -> Result<()> {
    let Some(&index) = info.index.get(name) else {
        return Err(ArgonError::new(
            ErrorKind::UndefinedExport,
            format!("cannot export '{name}': this module declares nothing with that name"),
        )
        .with_help(format!(
            "declare '{name}' with 'fn', 'struct', 'enum' or 'let' in this module (imported names cannot be re-exported)"
        ))
        .at(pos));
    };
    let decl = &mut info.decls[index];
    if decl.exported {
        let first = decl.export_pos.map(|p| p.line).unwrap_or(0);
        let mut error = ArgonError::new(
            ErrorKind::DuplicateExport,
            format!("'{name}' is exported more than once"),
        )
        .at(pos);
        if first > 0 {
            error = error.with_help(format!("it was already exported on line {first}; remove one of the exports"));
        }
        return Err(error);
    }
    decl.exported = true;
    decl.export_pos = Some(pos);
    info.exports.push(index);
    Ok(())
}
