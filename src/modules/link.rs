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

use super::loader::ModuleId;
use super::namespace::{exported_member, Binding, Scope};
use super::dependency::DependencyGraph;
use super::visibility::{DeclKind, ModuleInfo};
use crate::ast::generic_types;
use crate::ast::{
    CasePattern, ComponentPattern, ContainNode, DefaultArm, EnumDecl, ExportKind, Expr, FieldDecl,
    ForKind, FunctionDecl, Literal, Param, Pattern, RecoverClause, Stmt, StructDecl, SwitchArm, SwitchBody,
    SwitchNode, Type, VariantDecl, MapEntry, MAP_TYPE_NAME,
};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default)]
pub struct Hints {
    map: HashMap<(u32, usize, usize), String>,
}

impl Hints {
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn annotate(&self, mut error: ArgonError) -> ArgonError {
        let unresolved = matches!(
            error.kind,
            ErrorKind::UndefinedVariable | ErrorKind::UndefinedFunction
        );
        if unresolved && error.help.is_none() {
            if let (Some(line), Some(column)) = (error.line, error.column) {
                let key = (error.file.unwrap_or(0), line, column);
                if let Some(help) = self.map.get(&key) {
                    error.help = Some(help.clone());
                }
            }
        }
        error
    }
}

enum Meaning {
    Local,
    Declared {
        mangled: String,
        from: Option<ModuleId>,
    },
    Namespace(ModuleId),
    Unbound,
}

pub struct Rewriter<'a> {
    infos: &'a [ModuleInfo],
    scopes: &'a [Scope],
    graph: &'a DependencyGraph,
    module: ModuleId,
    locals: Vec<HashSet<String>>,
    implicit: HashSet<String>,
    hints: &'a mut Hints,
    stmt_pos: Position,
}

fn stmt_position(stmt: &Stmt) -> Position {
    match stmt {
        Stmt::Let { pos, .. }
        | Stmt::Assign { pos, .. }
        | Stmt::Out { pos, .. }
        | Stmt::Outln { pos, .. }
        | Stmt::Input { pos, .. }
        | Stmt::IndexAssign { pos, .. }
        | Stmt::Return { pos, .. }
        | Stmt::Expr { pos, .. }
        | Stmt::If { pos, .. }
        | Stmt::While { pos, .. }
        | Stmt::Raise { pos, .. }
        | Stmt::Defer { pos, .. }
        | Stmt::Block { pos, .. }
        | Stmt::FieldAssign { pos, .. }
        | Stmt::For { pos, .. }
        | Stmt::Break { pos }
        | Stmt::Continue { pos } => *pos,
        Stmt::Function(decl) => decl.pos,
        Stmt::Struct(decl) => decl.pos,
        Stmt::Enum(decl) => decl.pos,
        Stmt::Contain { node } => node.pos,
        Stmt::Switch { node } => node.pos,
        Stmt::Import(decl) => decl.pos,
        Stmt::Export(decl) => decl.pos,
    }
}

impl<'a> Rewriter<'a> {
    pub fn new(
        module: ModuleId,
        infos: &'a [ModuleInfo],
        scopes: &'a [Scope],
        graph: &'a DependencyGraph,
        hints: &'a mut Hints,
    ) -> Self {
        Rewriter {
            infos,
            scopes,
            graph,
            module,
            locals: Vec::new(),
            implicit: HashSet::new(),
            hints,
            stmt_pos: Position::UNKNOWN,
        }
    }

    pub fn module(&mut self, statements: &[Stmt]) -> Result<Vec<Stmt>> {
        let mut out = Vec::with_capacity(statements.len());
        for statement in statements {
            match statement {
                Stmt::Import(_) => {}
                Stmt::Export(decl) => {
                    if let ExportKind::Declaration(inner) = &decl.kind {
                        out.push(self.stmt(inner)?);
                    }
                }
                other => out.push(self.stmt(other)?),
            }
        }
        Ok(out)
    }

    fn here(&self) -> &ModuleInfo {
        &self.infos[self.module]
    }

    fn is_local(&self, name: &str) -> bool {
        self.locals.iter().any(|scope| scope.contains(name))
    }

    fn meaning(&self, name: &str, pos: Position) -> Result<Meaning> {
        if self.is_local(name) {
            return Ok(Meaning::Local);
        }
        if self.implicit.contains(name) {
            return Ok(Meaning::Declared {
                mangled: self.here().mangle(name),
                from: None,
            });
        }
        match self.scopes[self.module].get(name) {
            None => Ok(Meaning::Unbound),
            Some(Binding::Own(_)) => Ok(Meaning::Declared {
                mangled: self.here().mangle(name),
                from: None,
            }),
            Some(Binding::Imported {
                module,
                name: original,
                ..
            }) => Ok(Meaning::Declared {
                mangled: self.infos[*module].mangle(original),
                from: Some(*module),
            }),
            Some(Binding::Module(id)) => Ok(Meaning::Namespace(*id)),
            Some(Binding::Ambiguous(sources)) => {
                let modules: Vec<String> = sources
                    .iter()
                    .map(|(m, _)| format!("'{}'", self.infos[*m].name))
                    .collect();
                Err(ArgonError::new(
                    ErrorKind::AmbiguousImport,
                    format!(
                        "the name '{name}' is ambiguous: wildcard imports of {} each provide a different '{name}'",
                        modules.join(" and ")
                    ),
                )
                .with_help(format!(
                    "import the one you mean explicitly, e.g. 'from {} import {name}', or use an alias",
                    self.infos[sources[0].0].name
                ))
                .at(pos))
            }
        }
    }

    fn namespace_of(&self, expr: &Expr) -> Option<ModuleId> {
        let Expr::Variable { name, .. } = expr else {
            return None;
        };
        if self.is_local(name) || self.implicit.contains(name) {
            return None;
        }
        match self.scopes[self.module].get(name) {
            Some(Binding::Module(id)) => Some(*id),
            _ => None,
        }
    }

    fn member(&self, module: ModuleId, name: &str, pos: Position) -> Result<(String, DeclKind)> {
        let target = &self.infos[module];
        let decl = exported_member(target, name, pos)?;
        Ok((target.mangle(&decl.name), decl.kind))
    }

    fn check_unimported_module(&self, target: &Expr) -> Result<()> {
        let Expr::Variable { name, pos } = target else {
            return Ok(());
        };
        if !matches!(self.meaning(name, *pos)?, Meaning::Unbound) {
            return Ok(());
        }
        let modules: Vec<ModuleId> = self
            .graph
            .reachable(self.module)
            .into_iter()
            .filter(|&m| m != self.module && self.infos[m].name.rsplit('.').next() == Some(name.as_str()))
            .collect();
        match modules.as_slice() {
            [only] => Err(ArgonError::new(
                ErrorKind::UndefinedVariable,
                format!("cannot find '{name}' in this scope"),
            )
            .with_help(format!("import module '{0}' with 'import {0}'", self.infos[*only].name))
            .at(*pos)),
            _ => Ok(()),
        }
    }

    fn suggest(&mut self, name: &str, pos: Position) {
        let direct = &self.scopes[self.module].imports;
        let mut providers: Vec<ModuleId> = direct
            .iter()
            .copied()
            .filter(|&m| self.infos[m].exported(name).is_some())
            .collect();
        if providers.is_empty() {
            providers = self
                .graph
                .reachable(self.module)
                .into_iter()
                .filter(|&m| m != self.module && self.infos[m].exported(name).is_some())
                .collect();
        }
        let help = match providers.as_slice() {
            [] => {
                let modules: Vec<ModuleId> = self
                    .graph
                    .reachable(self.module)
                    .into_iter()
                    .filter(|&m| {
                        m != self.module && self.infos[m].name.rsplit('.').next() == Some(name)
                    })
                    .collect();
                match modules.as_slice() {
                    [only] => format!("import module '{0}' with 'import {0}'", self.infos[*only].name),
                    _ => return,
                }
            }
            [only] => format!("import '{name}' from module '{}'", self.infos[*only].name),
            many => {
                let list: Vec<String> = many
                    .iter()
                    .map(|&m| format!("'{}'", self.infos[m].name))
                    .collect();
                format!("import '{name}' from one of the modules {}", list.join(", "))
            }
        };
        self.hints.map.insert(pos.key(), help);
    }

    fn type_name(&mut self, name: &str) -> Result<String> {
        let pos = self.stmt_pos;
        if let Some((first, rest)) = name.split_once('.') {
            return self.qualified(first, rest, pos);
        }
        match self.meaning(name, pos)? {
            Meaning::Local => Ok(name.to_string()),
            Meaning::Declared { mangled, .. } => Ok(mangled),
            Meaning::Namespace(id) => Err(ArgonError::new(
                ErrorKind::InvalidImport,
                format!("module '{}' cannot be used as a type", self.infos[id].name),
            )
            .with_help(format!("name a type of the module: '{name}.TypeName'"))
            .at(pos)),
            Meaning::Unbound => {
                let found = self.exporters_of(name);
                if found.is_empty() {
                    Ok(name.to_string())
                } else {
                    Err(ArgonError::new(
                        ErrorKind::UndefinedVariable,
                        format!("cannot find type '{name}' in this scope"),
                    )
                    .with_help(self.import_help(name, &found))
                    .at(pos))
                }
            }
        }
    }

    fn exporters_of(&self, name: &str) -> Vec<ModuleId> {
        let direct = &self.scopes[self.module].imports;
        let mut providers: Vec<ModuleId> = direct
            .iter()
            .copied()
            .filter(|&m| self.infos[m].exported(name).is_some())
            .collect();
        if providers.is_empty() {
            providers = self
                .graph
                .reachable(self.module)
                .into_iter()
                .filter(|&m| m != self.module && self.infos[m].exported(name).is_some())
                .collect();
        }
        providers
    }

    fn import_help(&self, name: &str, providers: &[ModuleId]) -> String {
        match providers {
            [only] => format!("import '{name}' from module '{}'", self.infos[*only].name),
            many => {
                let list: Vec<String> = many
                    .iter()
                    .map(|&m| format!("'{}'", self.infos[m].name))
                    .collect();
                format!("import '{name}' from one of the modules {}", list.join(", "))
            }
        }
    }

    fn qualified(&mut self, first: &str, rest: &str, pos: Position) -> Result<String> {
        let module = match self.meaning(first, pos)? {
            Meaning::Namespace(id) => id,
            _ => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidImport,
                    format!("'{first}' is not an imported module, so '{first}.{rest}' cannot be resolved"),
                )
                .with_help(format!("import it first: 'import {first}'"))
                .at(pos))
            }
        };
        if rest.contains('.') {
            return Err(ArgonError::new(
                ErrorKind::InvalidImport,
                format!("'{first}.{rest}' is not a valid name: a module exposes its declarations directly"),
            )
            .at(pos));
        }
        Ok(self.member(module, rest, pos)?.0)
    }

    fn callee_name(&mut self, name: &str, pos: Position) -> Result<String> {
        if let Some((first, rest)) = name.split_once('.') {
            return self.qualified(first, rest, pos);
        }
        match self.meaning(name, pos)? {
            Meaning::Local => Ok(name.to_string()),
            Meaning::Declared { mangled, .. } => Ok(mangled),
            Meaning::Namespace(id) => Err(module_as_value(&self.infos[id].name, pos)),
            Meaning::Unbound => {
                self.suggest(name, pos);
                Ok(name.to_string())
            }
        }
    }

    fn declare_variable(&mut self, name: &str) -> String {
        match self.locals.last_mut() {
            Some(scope) => {
                scope.insert(name.to_string());
                name.to_string()
            }
            None => {
                if self.here().declared(name).is_none() {
                    self.implicit.insert(name.to_string());
                }
                self.here().mangle(name)
            }
        }
    }

    fn assign_target(&mut self, name: &str, pos: Position) -> Result<String> {
        match self.meaning(name, pos)? {
            Meaning::Local | Meaning::Unbound => Ok(name.to_string()),
            Meaning::Declared { mangled, from: None, .. } => Ok(mangled),
            Meaning::Declared { from: Some(module), .. } => Err(ArgonError::new(
                ErrorKind::InvalidImport,
                format!(
                    "cannot assign to '{name}': it is imported from module '{}' and imported declarations are read-only",
                    self.infos[module].name
                ),
            )
            .at(pos)),
            Meaning::Namespace(id) => Err(ArgonError::new(
                ErrorKind::InvalidImport,
                format!("cannot assign to '{name}': it is the module '{}'", self.infos[id].name),
            )
            .at(pos)),
        }
    }

    fn declaring_target(&mut self, name: &str, pos: Position) -> Result<String> {
        match self.meaning(name, pos)? {
            Meaning::Unbound => Ok(self.declare_variable(name)),
            _ => self.assign_target(name, pos),
        }
    }

    fn push(&mut self, names: &[String], body: &[Stmt]) {
        let mut scope: HashSet<String> = names.iter().cloned().collect();
        for statement in body {
            if let Stmt::Function(decl) = statement {
                if let Some(name) = &decl.name {
                    scope.insert(name.clone());
                }
            }
        }
        self.locals.push(scope);
    }

    fn block(&mut self, statements: &[Stmt], names: &[String]) -> Result<Vec<Stmt>> {
        self.push(names, statements);
        let saved = self.stmt_pos;
        let mut out = Vec::with_capacity(statements.len());
        for statement in statements {
            out.push(self.stmt(statement)?);
        }
        self.stmt_pos = saved;
        self.locals.pop();
        Ok(out)
    }

    fn types(&mut self, list: &[Type]) -> Result<Vec<Type>> {
        list.iter().map(|ty| self.map_type(*ty)).collect()
    }

    fn map_type(&mut self, ty: Type) -> Result<Type> {
        let Type::Named(index) = ty else {
            return Ok(ty);
        };
        let Some(entry) = generic_types::lookup(index) else {
            return Ok(ty);
        };
        let name = if entry.name == MAP_TYPE_NAME {
            entry.name.clone()
        } else {
            self.type_name(&entry.name)?
        };
        let args = self.types(&entry.args)?;
        Ok(generic_types::intern(&name, &args))
    }

    fn stmt(&mut self, statement: &Stmt) -> Result<Stmt> {
        self.stmt_pos = stmt_position(statement);
        Ok(match statement {
            Stmt::Let { name, ty, init, pos } => {
                let ty = match ty {
                    Some(ty) => Some(self.map_type(*ty)?),
                    None => None,
                };
                let init = match init {
                    Some(init) => Some(self.expr(init)?),
                    None => None,
                };
                Stmt::Let {
                    name: self.declare_variable(name),
                    ty,
                    init,
                    pos: *pos,
                }
            }
            Stmt::Assign { name, value, pos } => {
                let value = self.expr(value)?;
                Stmt::Assign {
                    name: self.assign_target(name, *pos)?,
                    value,
                    pos: *pos,
                }
            }
            Stmt::Out { args, pos } => Stmt::Out {
                args: self.exprs(args)?,
                pos: *pos,
            },
            Stmt::Outln { args, pos } => Stmt::Outln {
                args: self.exprs(args)?,
                pos: *pos,
            },
            Stmt::Input { target, pos } => Stmt::Input {
                target: match target {
                    Some(name) => Some(self.declaring_target(name, *pos)?),
                    None => None,
                },
                pos: *pos,
            },
            Stmt::IndexAssign {
                target,
                index,
                value,
                pos,
            } => Stmt::IndexAssign {
                target: self.expr(target)?,
                index: self.expr(index)?,
                value: self.expr(value)?,
                pos: *pos,
            },
            Stmt::Function(decl) => {
                let name = match &decl.name {
                    Some(name) => Some(match self.meaning(name, decl.pos)? {
                        Meaning::Declared { mangled, from: None, .. } => mangled,
                        _ => name.clone(),
                    }),
                    None => None,
                };
                Stmt::Function(Box::new(self.function(decl, name)?))
            }
            Stmt::Return { value, pos } => Stmt::Return {
                value: match value {
                    Some(value) => Some(self.expr(value)?),
                    None => None,
                },
                pos: *pos,
            },
            Stmt::Expr { expr, pos } => Stmt::Expr {
                expr: self.expr(expr)?,
                pos: *pos,
            },
            Stmt::If {
                condition,
                then_branch,
                else_branch,
                pos,
            } => Stmt::If {
                condition: self.expr(condition)?,
                then_branch: self.block(then_branch, &[])?,
                else_branch: match else_branch {
                    Some(branch) => Some(self.block(branch, &[])?),
                    None => None,
                },
                pos: *pos,
            },
            Stmt::While {
                condition,
                body,
                pos,
            } => Stmt::While {
                condition: self.expr(condition)?,
                body: self.block(body, &[])?,
                pos: *pos,
            },
            Stmt::Contain { node } => Stmt::Contain {
                node: Box::new(self.contain(node)?),
            },
            Stmt::Raise {
                error_type,
                message,
                code,
                pos,
            } => Stmt::Raise {
                error_type: error_type.clone(),
                message: self.expr(message)?,
                code: match code {
                    Some(code) => Some(self.expr(code)?),
                    None => None,
                },
                pos: *pos,
            },
            Stmt::Struct(decl) => Stmt::Struct(Box::new(self.struct_decl(decl)?)),
            Stmt::Enum(decl) => Stmt::Enum(Box::new(self.enum_decl(decl)?)),
            Stmt::Defer { body, pos } => Stmt::Defer {
                body: self.block(body, &[])?,
                pos: *pos,
            },
            Stmt::Block { body, pos } => Stmt::Block {
                body: self.block(body, &[])?,
                pos: *pos,
            },
            Stmt::FieldAssign {
                target,
                name,
                value,
                pos,
            } => {
                if let Some(module) = self.namespace_of(target) {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidImport,
                        format!(
                            "cannot assign to '{name}' of module '{}': imported declarations are read-only",
                            self.infos[module].name
                        ),
                    )
                    .at(*pos));
                }
                Stmt::FieldAssign {
                    target: self.expr(target)?,
                    name: name.clone(),
                    value: self.expr(value)?,
                    pos: *pos,
                }
            }
            Stmt::Switch { node } => Stmt::Switch {
                node: Box::new(self.switch(node)?),
            },
            Stmt::For {
                var,
                index_var,
                kind,
                body,
                pos,
            } => {
                let kind = match kind {
                    ForKind::Range {
                        start,
                        end,
                        inclusive,
                        step,
                    } => ForKind::Range {
                        start: self.expr(start)?,
                        end: self.expr(end)?,
                        inclusive: *inclusive,
                        step: match step {
                            Some(step) => Some(self.expr(step)?),
                            None => None,
                        },
                    },
                    ForKind::Each { iterable } => ForKind::Each {
                        iterable: self.expr(iterable)?,
                    },
                };
                let mut names = vec![var.clone()];
                names.extend(index_var.iter().cloned());
                Stmt::For {
                    var: var.clone(),
                    index_var: index_var.clone(),
                    kind,
                    body: self.block(body, &names)?,
                    pos: *pos,
                }
            }
            Stmt::Break { pos } => Stmt::Break { pos: *pos },
            Stmt::Continue { pos } => Stmt::Continue { pos: *pos },
            Stmt::Import(decl) => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidImport,
                    "'import' can only appear at the top level of a module",
                )
                .at(decl.pos))
            }
            Stmt::Export(decl) => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidExport,
                    "'export' can only appear at the top level of a module",
                )
                .at(decl.pos))
            }
        })
    }

    fn exprs(&mut self, list: &[Expr]) -> Result<Vec<Expr>> {
        list.iter().map(|e| self.expr(e)).collect()
    }

    fn function(&mut self, decl: &FunctionDecl, name: Option<String>) -> Result<FunctionDecl> {
        let params = decl
            .params
            .iter()
            .map(|param| {
                Ok(Param {
                    name: param.name.clone(),
                    ty: match param.ty {
                        Some(ty) => Some(self.map_type(ty)?),
                        None => None,
                    },
                    default: param.default.clone(),
                    pos: param.pos,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let return_type = match decl.return_type {
            Some(ty) => Some(self.map_type(ty)?),
            None => None,
        };
        let names: Vec<String> = decl.params.iter().map(|p| p.name.clone()).collect();
        let body = self.block(&decl.body, &names)?;
        Ok(FunctionDecl {
            name,
            generics: decl.generics.clone(),
            params,
            return_type,
            body,
            pos: decl.pos,
            is_async: decl.is_async,
        })
    }

    fn struct_decl(&mut self, decl: &StructDecl) -> Result<StructDecl> {
        let name = match self.meaning(&decl.name, decl.pos)? {
            Meaning::Declared { mangled, from: None, .. } => mangled,
            _ => decl.name.clone(),
        };
        if let Some(scope) = self.locals.last_mut() {
            scope.insert(decl.name.clone());
        }
        let fields = decl
            .fields
            .iter()
            .map(|field| {
                Ok(FieldDecl {
                    name: field.name.clone(),
                    ty: self.map_type(field.ty)?,
                    pos: field.pos,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(StructDecl {
            name,
            generics: decl.generics.clone(),
            fields,
            pos: decl.pos,
        })
    }

    fn enum_decl(&mut self, decl: &EnumDecl) -> Result<EnumDecl> {
        let name = match self.meaning(&decl.name, decl.pos)? {
            Meaning::Declared { mangled, from: None, .. } => mangled,
            _ => decl.name.clone(),
        };
        if let Some(scope) = self.locals.last_mut() {
            scope.insert(decl.name.clone());
        }
        let variants = decl
            .variants
            .iter()
            .map(|variant| {
                Ok(VariantDecl {
                    name: variant.name.clone(),
                    payload: self.types(&variant.payload)?,
                    pos: variant.pos,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(EnumDecl {
            name,
            generics: decl.generics.clone(),
            variants,
            pos: decl.pos,
        })
    }

    fn contain(&mut self, node: &ContainNode) -> Result<ContainNode> {
        let binding = match &node.binding {
            Some((name, pos)) => Some((self.declaring_target(name, *pos)?, *pos)),
            None => None,
        };
        let body = self.block(&node.body, &[])?;
        let mut handlers = Vec::with_capacity(node.handlers.len());
        for handler in &node.handlers {
            let names: Vec<String> = handler.binding.iter().map(|(n, _)| n.clone()).collect();
            handlers.push(RecoverClause {
                error_type: handler.error_type.clone(),
                binding: handler.binding.clone(),
                body: self.block(&handler.body, &names)?,
                pos: handler.pos,
            });
        }
        let ensure = match &node.ensure {
            Some(ensure) => Some(self.block(ensure, &[])?),
            None => None,
        };
        Ok(ContainNode {
            propagate: node.propagate,
            binding,
            body,
            handlers,
            ensure,
            pos: node.pos,
        })
    }

    fn switch(&mut self, node: &SwitchNode) -> Result<SwitchNode> {
        let subject = self.expr(&node.subject)?;
        let mut arms = Vec::with_capacity(node.arms.len());
        for arm in &node.arms {
            let (pattern, mut names) = self.case_pattern(&arm.pattern)?;
            if let Some((name, _)) = &arm.binding {
                names.push(name.clone());
            }
            self.locals.push(names.into_iter().collect());
            let guard = match &arm.guard {
                Some(guard) => Some(self.expr(guard)?),
                None => None,
            };
            let body = self.switch_body(&arm.body)?;
            self.locals.pop();
            arms.push(SwitchArm {
                pattern,
                binding: arm.binding.clone(),
                guard,
                body,
                pos: arm.pos,
            });
        }
        let default = match &node.default {
            Some(default) => Some(DefaultArm {
                body: self.switch_body(&default.body)?,
                pos: default.pos,
            }),
            None => None,
        };
        Ok(SwitchNode {
            subject,
            arms,
            default,
            is_expression: node.is_expression,
            pos: node.pos,
        })
    }

    fn switch_body(&mut self, body: &SwitchBody) -> Result<SwitchBody> {
        Ok(match body {
            SwitchBody::Stmt(statement) => SwitchBody::Stmt(Box::new(self.stmt(statement)?)),
            SwitchBody::Block(statements) => SwitchBody::Block(self.block(statements, &[])?),
            SwitchBody::Expr(expr) => SwitchBody::Expr(self.expr(expr)?),
        })
    }

    fn case_pattern(&mut self, pattern: &CasePattern) -> Result<(CasePattern, Vec<String>)> {
        let mut bound = Vec::new();
        let rewritten = match pattern {
            CasePattern::Alternatives(alternatives) => {
                let mut out = Vec::with_capacity(alternatives.len());
                for alternative in alternatives {
                    out.push(match alternative {
                        Pattern::Value(expr) => match self.module_variant(expr)? {
                            Some(pattern) => pattern,
                            None => Pattern::Value(self.expr(expr)?),
                        },
                        Pattern::Range {
                            start,
                            end,
                            inclusive,
                        } => Pattern::Range {
                            start: self.expr(start)?,
                            end: self.expr(end)?,
                            inclusive: *inclusive,
                        },
                        Pattern::Variant {
                            enum_name,
                            variant,
                            bindings,
                            pos,
                        } => {
                            self.stmt_pos = *pos;
                            Pattern::Variant {
                                enum_name: self.type_name(enum_name)?,
                                variant: variant.clone(),
                                bindings: bindings.clone(),
                                pos: *pos,
                            }
                        }
                        Pattern::Type { ty, pos } => Pattern::Type {
                            ty: self.map_type(*ty)?,
                            pos: *pos,
                        },
                    });
                }
                for alternative in &out {
                    if let Pattern::Variant { bindings, .. } = alternative {
                        bound.extend(bindings.iter().map(|(n, _)| n.clone()));
                    }
                }
                CasePattern::Alternatives(out)
            }
            CasePattern::Components(components) => {
                for component in components {
                    bound.extend(component.binding.iter().cloned());
                }
                CasePattern::Components(
                    components
                        .iter()
                        .map(|c| ComponentPattern {
                            name: c.name.clone(),
                            binding: c.binding.clone(),
                            pos: c.pos,
                        })
                        .collect(),
                )
            }
        };
        Ok((rewritten, bound))
    }

    fn module_variant(&mut self, expr: &Expr) -> Result<Option<Pattern>> {
        let Expr::Method {
            target,
            name,
            args,
            pos,
        } = expr
        else {
            return Ok(None);
        };
        let Expr::Property {
            target: namespace,
            name: enum_name,
            ..
        } = target.as_ref()
        else {
            return Ok(None);
        };
        let Some(module) = self.namespace_of(namespace) else {
            return Ok(None);
        };
        let mut bindings = Vec::with_capacity(args.len());
        for arg in args {
            match arg {
                Expr::Variable { name, pos } => bindings.push((name.clone(), *pos)),
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidSwitch,
                        "a variant pattern binds the payload to names: write 'case module.Enum.Variant(a, b)' with plain variable names",
                    )
                    .at(other.position()))
                }
            }
        }
        let (mangled, _) = self.member(module, enum_name, *pos)?;
        Ok(Some(Pattern::Variant {
            enum_name: mangled,
            variant: name.clone(),
            bindings,
            pos: *pos,
        }))
    }

    fn expr(&mut self, expr: &Expr) -> Result<Expr> {
        Ok(match expr {
            Expr::Literal { .. } => expr.clone(),
            Expr::Variable { name, pos } => match self.meaning(name, *pos)? {
                Meaning::Local => expr.clone(),
                Meaning::Declared { mangled, .. } => declared_value(mangled, *pos),
                Meaning::Namespace(id) => {
                    return Err(module_as_value(&self.infos[id].name, *pos))
                }
                Meaning::Unbound => {
                    self.suggest(name, *pos);
                    expr.clone()
                }
            },
            Expr::Call { callee, args, pos } => Expr::Call {
                callee: Box::new(self.expr(callee)?),
                args: self.exprs(args)?,
                pos: *pos,
            },
            Expr::Function { decl } => Expr::Function {
                decl: Box::new(self.function(decl, None)?),
            },
            Expr::Input { target, pos } => Expr::Input {
                target: match target {
                    Some(name) => Some(self.declaring_target(name, *pos)?),
                    None => None,
                },
                pos: *pos,
            },
            Expr::Array { elements, pos } => Expr::Array {
                elements: self.exprs(elements)?,
                pos: *pos,
            },
            Expr::Map {
                entries,
                explicit,
                pos,
            } => {
                let mut mapped = Vec::with_capacity(entries.len());
                for entry in entries {
                    mapped.push(MapEntry {
                        key: self.expr(&entry.key)?,
                        value: self.expr(&entry.value)?,
                        pos: entry.pos,
                    });
                }
                Expr::Map {
                    entries: mapped,
                    explicit: match explicit {
                        Some(ty) => Some(self.map_type(*ty)?),
                        None => None,
                    },
                    pos: *pos,
                }
            }
            Expr::Index { target, index, pos } => Expr::Index {
                target: Box::new(self.expr(target)?),
                index: Box::new(self.expr(index)?),
                pos: *pos,
            },
            Expr::Method {
                target,
                name,
                args,
                pos,
            } => match self.namespace_of(target) {
                Some(module) => {
                    let (mangled, kind) = self.member(module, name, *pos)?;
                    if kind == DeclKind::Constant {
                        return Err(ArgonError::new(
                            ErrorKind::InvalidCall,
                            format!(
                                "'{name}' is a constant of module '{}', not a function",
                                self.infos[module].name
                            ),
                        )
                        .at(*pos));
                    }
                    Expr::Call {
                        callee: Box::new(Expr::Variable {
                            name: mangled,
                            pos: *pos,
                        }),
                        args: self.exprs(args)?,
                        pos: *pos,
                    }
                }
                None => {
                    self.check_unimported_module(target)?;
                    Expr::Method {
                    target: Box::new(self.expr(target)?),
                    name: name.clone(),
                    args: self.exprs(args)?,
                    pos: *pos,
                }
                }
            },
            Expr::Property { target, name, pos } => match self.namespace_of(target) {
                Some(module) => {
                    let (mangled, _) = self.member(module, name, *pos)?;
                    declared_value(mangled, *pos)
                }
                None => {
                    self.check_unimported_module(target)?;
                    Expr::Property {
                        target: Box::new(self.expr(target)?),
                        name: name.clone(),
                        pos: *pos,
                    }
                }
            },
            Expr::Unary { op, operand, pos } => Expr::Unary {
                op: *op,
                operand: Box::new(self.expr(operand)?),
                pos: *pos,
            },
            Expr::Await { operand, pos } => Expr::Await {
                operand: Box::new(self.expr(operand)?),
                pos: *pos,
            },
            Expr::Binary {
                op,
                left,
                right,
                pos,
            } => Expr::Binary {
                op: *op,
                left: Box::new(self.expr(left)?),
                right: Box::new(self.expr(right)?),
                pos: *pos,
            },
            Expr::Switch { node } => Expr::Switch {
                node: Box::new(self.switch(node)?),
            },
            Expr::If {
                condition,
                then_value,
                else_value,
                pos,
            } => Expr::If {
                condition: Box::new(self.expr(condition)?),
                then_value: Box::new(self.expr(then_value)?),
                else_value: Box::new(self.expr(else_value)?),
                pos: *pos,
            },
            Expr::SafeAccess {
                target,
                name,
                args,
                pos,
            } => Expr::SafeAccess {
                target: Box::new(self.expr(target)?),
                name: name.clone(),
                args: match args {
                    Some(args) => Some(self.exprs(args)?),
                    None => None,
                },
                pos: *pos,
            },
            Expr::GenericCall {
                name,
                type_args,
                args,
                name_pos,
                pos,
            } => Expr::GenericCall {
                name: self.callee_name(name, *name_pos)?,
                type_args: self.mapped_args(type_args, *name_pos)?,
                args: self.exprs(args)?,
                name_pos: *name_pos,
                pos: *pos,
            },
            Expr::GenericVariant {
                name,
                type_args,
                variant,
                args,
                name_pos,
                pos,
            } => Expr::GenericVariant {
                name: self.callee_name(name, *name_pos)?,
                type_args: self.mapped_args(type_args, *name_pos)?,
                variant: variant.clone(),
                args: match args {
                    Some(args) => Some(self.exprs(args)?),
                    None => None,
                },
                name_pos: *name_pos,
                pos: *pos,
            },
        })
    }

    fn mapped_args(&mut self, args: &[Type], at: Position) -> Result<Vec<Type>> {
        let saved = self.stmt_pos;
        self.stmt_pos = at;
        let result = self.types(args);
        self.stmt_pos = saved;
        result
    }
}

fn declared_value(mangled: String, pos: Position) -> Expr {
    match crate::builtin_modules::registry().constant_named(&mangled) {
        Some(value) => Expr::Literal {
            value: Literal::Float(value),
            pos,
        },
        None => Expr::Variable { name: mangled, pos },
    }
}

fn module_as_value(module: &str, pos: Position) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidImport,
        format!("module '{module}' cannot be used as a value"),
    )
    .with_help(format!("use one of its declarations: '{module}.name'"))
    .at(pos)
}
