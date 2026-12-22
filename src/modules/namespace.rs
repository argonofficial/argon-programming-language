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
use super::visibility::{Decl, DeclKind, ModuleInfo};
use crate::ast::{ImportDecl, ImportKind, Stmt};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    Own(DeclKind),
    Imported {
        module: ModuleId,
        name: String,
        kind: DeclKind,
        wildcard: bool,
    },
    Module(ModuleId),
    Ambiguous(Vec<(ModuleId, String)>),
}

#[derive(Debug, Clone)]
pub struct Bound {
    pub binding: Binding,
    pub pos: Position,
}

#[derive(Debug, Clone, Default)]
pub struct Scope {
    pub names: HashMap<String, Bound>,
    pub imports: Vec<ModuleId>,
}

impl Scope {
    pub fn get(&self, name: &str) -> Option<&Binding> {
        self.names.get(name).map(|bound| &bound.binding)
    }
}

fn describe_existing(existing: &Bound, name: &str) -> String {
    let line = if existing.pos.line > 0 {
        format!(" on line {}", existing.pos.line)
    } else {
        String::new()
    };
    match &existing.binding {
        Binding::Own(kind) => format!("'{name}' is already declared in this module as a {}{line}", kind.describe()),
        Binding::Module(_) => format!("'{name}' is already used as a module name{line}"),
        Binding::Imported { .. } | Binding::Ambiguous(_) => {
            format!("'{name}' is already imported{line}")
        }
    }
}

pub fn exported_member<'a>(
    target: &'a ModuleInfo,
    name: &str,
    pos: Position,
) -> Result<&'a Decl> {
    if let Some(decl) = target.exported(name) {
        return Ok(decl);
    }
    if let Some(decl) = target.declared(name) {
        return Err(ArgonError::new(
            ErrorKind::PrivateImport,
            format!(
                "'{name}' is private to module '{}': the {} is not exported",
                target.name,
                decl.kind.describe()
            ),
        )
        .with_help(format!(
            "add 'export' to the declaration of '{name}' in module '{}'",
            target.name
        ))
        .at(pos));
    }
    Err(ArgonError::new(
        ErrorKind::MissingExport,
        format!("module '{}' has no declaration named '{name}'", target.name),
    )
    .with_help(format!("module '{}': {}", target.name, target.export_list()))
    .at(pos))
}

pub fn build_scope(module: &LoadedModule, infos: &[ModuleInfo]) -> Result<Scope> {
    let me = &infos[module.id];
    let mut scope = Scope::default();
    for decl in &me.decls {
        scope.names.insert(
            decl.name.clone(),
            Bound {
                binding: Binding::Own(decl.kind),
                pos: decl.pos,
            },
        );
    }
    let mut wildcards: Vec<(&ImportDecl, ModuleId, Position)> = Vec::new();
    for edge in &module.imports {
        let Stmt::Import(decl) = &module.program.statements[edge.statement] else {
            continue;
        };
        let target = edge.target;
        if !scope.imports.contains(&target) {
            scope.imports.push(target);
        }
        match &decl.kind {
            ImportKind::Module { alias } => {
                let (name, pos) = match alias {
                    Some((alias, pos)) => (alias.clone(), *pos),
                    None => (
                        decl.path.segments.last().cloned().unwrap_or_default(),
                        decl.path.pos,
                    ),
                };
                bind(&mut scope, &name, Binding::Module(target), pos)?;
            }
            ImportKind::Names(items) => {
                let source = &infos[target];
                for item in items {
                    let found = exported_member(source, &item.name, item.pos)?;
                    bind(
                        &mut scope,
                        item.bound_name(),
                        Binding::Imported {
                            module: target,
                            name: item.name.clone(),
                            kind: found.kind,
                            wildcard: false,
                        },
                        item.pos,
                    )?;
                }
            }
            ImportKind::Wildcard { pos } => wildcards.push((decl, target, *pos)),
        }
    }
    for (_, target, pos) in wildcards {
        let source = &infos[target];
        for decl in source.exported_decls() {
            let incoming = Binding::Imported {
                module: target,
                name: decl.name.clone(),
                kind: decl.kind,
                wildcard: true,
            };
            match scope.names.get_mut(&decl.name) {
                None => {
                    scope.names.insert(decl.name.clone(), Bound { binding: incoming, pos });
                }
                Some(existing) => match &existing.binding {
                    Binding::Imported { module, name, .. }
                        if *module == target && *name == decl.name => {}
                    Binding::Imported {
                        module,
                        name,
                        wildcard: true,
                        ..
                    } => {
                        let first = (*module, name.clone());
                        existing.binding =
                            Binding::Ambiguous(vec![first, (target, decl.name.clone())]);
                    }
                    Binding::Ambiguous(sources) => {
                        if !sources.iter().any(|(m, n)| *m == target && *n == decl.name) {
                            let mut sources = sources.clone();
                            sources.push((target, decl.name.clone()));
                            existing.binding = Binding::Ambiguous(sources);
                        }
                    }
                    _ => {
                        return Err(ArgonError::new(
                            ErrorKind::AmbiguousImport,
                            format!(
                                "'{}' from the wildcard import of module '{}' conflicts with another meaning of '{}' in this module: {}",
                                decl.name,
                                source.name,
                                decl.name,
                                describe_existing(existing, &decl.name)
                            ),
                        )
                        .with_help(format!(
                            "import only the names you need ('from {} import ...'), or give one of them an alias with 'as'",
                            source.name
                        ))
                        .at(pos));
                    }
                },
            }
        }
    }
    Ok(scope)
}

fn bind(
    scope: &mut Scope,
    name: &str,
    binding: Binding,
    pos: Position,
) -> Result<()> {
    match scope.names.get(name) {
        None => {
            scope.names.insert(name.to_string(), Bound { binding, pos });
            Ok(())
        }
        Some(existing) if existing.binding == binding => Ok(()),
        Some(existing) => Err(ArgonError::new(
            ErrorKind::DuplicateImport,
            format!("duplicate import name: {}", describe_existing(existing, name)),
        )
        .with_help("give one of them a different name with 'as'")
        .at(pos)),
    }
}
