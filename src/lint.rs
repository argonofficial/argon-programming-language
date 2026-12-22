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

//! Warnings for code that runs but is probably a mistake. They never stop a program.

use crate::ast::{CasePattern, ContainNode, ExportKind, Expr, ForKind, Pattern, Stmt, SwitchBody, SwitchNode};
use crate::errors::Position;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub category: &'static str,
    pub message: String,
    pub line: usize,
    pub column: usize,
}

/// Checks one source file. A file that does not parse has no warnings; the compiler reports it.
pub fn check_source(source: &str) -> Vec<Warning> {
    crate::stack::on_large_stack("argon-lint", || {
        let Ok(program) = crate::parse_source(source) else {
            return Vec::new();
        };
        let mut lint = Lint::default();
        lint.run(&program.statements);
        lint.warnings.sort_by_key(|w| (w.line, w.column));
        lint.warnings
    })
}

/// Uses explicit work lists, so that a long `else if` chain cannot exhaust the stack.
#[derive(Default)]
struct Lint<'a> {
    blocks: Vec<&'a [Stmt]>,
    exprs: Vec<&'a Expr>,
    warnings: Vec<Warning>,
}

impl<'a> Lint<'a> {
    fn run(&mut self, statements: &'a [Stmt]) {
        self.blocks.push(statements);
        loop {
            if let Some(block) = self.blocks.pop() {
                self.block(block);
            } else if let Some(expr) = self.exprs.pop() {
                self.expr(expr);
            } else {
                break;
            }
        }
    }

    fn warn(&mut self, category: &'static str, pos: Position, message: impl Into<String>) {
        self.warnings.push(Warning {
            category,
            message: message.into(),
            line: pos.line,
            column: pos.column,
        });
    }

    fn block(&mut self, block: &'a [Stmt]) {
        let mut left_by = None;
        for stmt in block {
            if let Some(keyword) = left_by {
                if let Some(pos) = runnable_position(stmt) {
                    self.warn(
                        "UnreachableCode",
                        pos,
                        format!("this statement can never run, because '{keyword}' comes before it"),
                    );
                    left_by = None;
                }
            }
            match stmt {
                Stmt::Return { .. } => left_by = Some("return"),
                Stmt::Raise { .. } => left_by = Some("raise"),
                Stmt::Break { .. } => left_by = Some("break"),
                Stmt::Continue { .. } => left_by = Some("continue"),
                _ => {}
            }
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Let { init, .. } => self.exprs.extend(init),
            Stmt::Assign { name, value, pos } => {
                if matches!(value, Expr::Variable { name: other, .. } if other == name) {
                    self.warn("SelfAssignment", *pos, format!("'{name}' is assigned to itself"));
                }
                self.exprs.push(value);
            }
            Stmt::Out { args, .. } | Stmt::Outln { args, .. } => self.exprs.extend(args),
            Stmt::IndexAssign { target, index, value, .. } => self.exprs.extend([target, index, value]),
            Stmt::FieldAssign { target, value, .. } => self.exprs.extend([target, value]),
            Stmt::Function(decl) => self.blocks.push(&decl.body),
            Stmt::Return { value, .. } => self.exprs.extend(value),
            Stmt::Expr { expr, .. } => self.exprs.push(expr),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.exprs.push(condition);
                self.blocks.push(then_branch);
                self.blocks.extend(else_branch.as_deref());
            }
            Stmt::While { condition, body, .. } => {
                self.exprs.push(condition);
                self.blocks.push(body);
            }
            Stmt::For { kind, body, .. } => {
                match kind {
                    ForKind::Range { start, end, step, .. } => {
                        self.exprs.extend([start, end]);
                        self.exprs.extend(step);
                    }
                    ForKind::Each { iterable } => self.exprs.push(iterable),
                }
                self.blocks.push(body);
            }
            Stmt::Contain { node } => self.contain(node),
            Stmt::Raise { message, code, .. } => {
                self.exprs.push(message);
                self.exprs.extend(code);
            }
            Stmt::Defer { body, .. } | Stmt::Block { body, .. } => self.blocks.push(body),
            Stmt::Switch { node } => self.switch(node),
            Stmt::Export(decl) => {
                if let ExportKind::Declaration(inner) = &decl.kind {
                    self.stmt(inner);
                }
            }
            Stmt::Input { .. }
            | Stmt::Struct(_)
            | Stmt::Enum(_)
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Import(_) => {}
        }
    }

    fn contain(&mut self, node: &'a ContainNode) {
        self.blocks.push(&node.body);
        for handler in &node.handlers {
            if handler.body.is_empty() {
                self.warn(
                    "SilentError",
                    handler.pos,
                    "this 'recover' block is empty, so the error is silently ignored",
                );
            }
            self.blocks.push(&handler.body);
        }
        self.blocks.extend(node.ensure.as_deref());
    }

    fn switch(&mut self, node: &'a SwitchNode) {
        self.exprs.push(&node.subject);
        for arm in &node.arms {
            if let CasePattern::Alternatives(alternatives) = &arm.pattern {
                for alternative in alternatives {
                    match alternative {
                        Pattern::Value(value) => self.exprs.push(value),
                        Pattern::Range { start, end, .. } => self.exprs.extend([start, end]),
                        Pattern::Type { .. } | Pattern::Variant { .. } => {}
                    }
                }
            }
            self.exprs.extend(&arm.guard);
            self.body(&arm.body);
        }
        if let Some(default) = &node.default {
            self.body(&default.body);
        }
    }

    fn body(&mut self, body: &'a SwitchBody) {
        match body {
            SwitchBody::Stmt(stmt) => self.stmt(stmt),
            SwitchBody::Block(block) => self.blocks.push(block),
            SwitchBody::Expr(expr) => self.exprs.push(expr),
        }
    }

    fn expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::If { condition, then_value, else_value, .. } => {
                self.exprs.extend([condition.as_ref(), then_value.as_ref(), else_value.as_ref()]);
            }
            Expr::SafeAccess { target, args, .. } => {
                self.exprs.push(target);
                self.exprs.extend(args.iter().flatten());
            }
            Expr::Call { callee, args, .. } => {
                self.exprs.push(callee);
                self.exprs.extend(args);
            }
            Expr::Function { decl } => self.blocks.push(&decl.body),
            Expr::Array { elements, .. } => self.exprs.extend(elements),
            Expr::Map { entries, .. } => {
                for entry in entries {
                    self.exprs.extend([&entry.key, &entry.value]);
                }
            }
            Expr::Index { target, index, .. } => self.exprs.extend([target.as_ref(), index.as_ref()]),
            Expr::Method { target, args, .. } => {
                self.exprs.push(target);
                self.exprs.extend(args);
            }
            Expr::Property { target, .. } => self.exprs.push(target),
            Expr::Unary { operand, .. } | Expr::Await { operand, .. } => self.exprs.push(operand),
            Expr::Binary { left, right, .. } => self.exprs.extend([left.as_ref(), right.as_ref()]),
            Expr::Switch { node } => self.switch(node),
            Expr::GenericCall { args, .. } => self.exprs.extend(args),
            Expr::GenericVariant { args, .. } => self.exprs.extend(args.iter().flatten()),
            Expr::Literal { .. } | Expr::Variable { .. } | Expr::Input { .. } => {}
        }
    }
}

/// The position of a statement that does something when reached. Declarations are left out,
/// because they are valid anywhere in a block.
fn runnable_position(stmt: &Stmt) -> Option<Position> {
    match stmt {
        Stmt::Let { pos, .. }
        | Stmt::Assign { pos, .. }
        | Stmt::Out { pos, .. }
        | Stmt::Outln { pos, .. }
        | Stmt::Input { pos, .. }
        | Stmt::IndexAssign { pos, .. }
        | Stmt::FieldAssign { pos, .. }
        | Stmt::Return { pos, .. }
        | Stmt::Expr { pos, .. }
        | Stmt::If { pos, .. }
        | Stmt::While { pos, .. }
        | Stmt::For { pos, .. }
        | Stmt::Raise { pos, .. }
        | Stmt::Defer { pos, .. }
        | Stmt::Block { pos, .. }
        | Stmt::Break { pos }
        | Stmt::Continue { pos } => Some(*pos),
        Stmt::Contain { node } => Some(node.pos),
        Stmt::Switch { node } => Some(node.pos),
        Stmt::Function(_) | Stmt::Struct(_) | Stmt::Enum(_) | Stmt::Import(_) | Stmt::Export(_) => None,
    }
}
