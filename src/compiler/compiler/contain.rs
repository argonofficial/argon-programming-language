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

use super::{block_returns, collect_assigned, Compiler};
use crate::ast::{BaseType, ContainNode, Expr, Stmt, SwitchBody, SwitchNode, Type};
use crate::compiler::instructions::Instruction;
use crate::errors::{ArgonError, ErrorKind, Position, Result, ERROR_TYPES};
use std::collections::{HashMap, HashSet};

fn invalid(message: impl Into<String>, pos: Position) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidErrorHandling, message).at(pos)
}

pub(super) fn leaves(statements: &[Stmt], in_loop: bool) -> Option<(Position, &'static str)> {
    for statement in statements {
        let found = match statement {
            Stmt::Return { pos, .. } => Some((*pos, "return")),
            Stmt::Break { pos } if !in_loop => Some((*pos, "break")),
            Stmt::Continue { pos } if !in_loop => Some((*pos, "continue")),
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => leaves(then_branch, in_loop)
                .or_else(|| else_branch.as_deref().and_then(|b| leaves(b, in_loop))),
            Stmt::While { body, .. } | Stmt::For { body, .. } => leaves(body, true),
            Stmt::Switch { node } => switch_leaves(node, in_loop),
            Stmt::Contain { node } => leaves(&node.body, in_loop)
                .or_else(|| node.handlers.iter().find_map(|h| leaves(&h.body, in_loop)))
                .or_else(|| node.ensure.as_deref().and_then(|b| leaves(b, in_loop))),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn body_leaves(body: &SwitchBody, in_loop: bool) -> Option<(Position, &'static str)> {
    match body {
        SwitchBody::Block(statements) => leaves(statements, in_loop),
        SwitchBody::Stmt(statement) => leaves(std::slice::from_ref(&**statement), in_loop),
        SwitchBody::Expr(_) => None,
    }
}

fn switch_leaves(node: &SwitchNode, in_loop: bool) -> Option<(Position, &'static str)> {
    node.arms
        .iter()
        .find_map(|arm| body_leaves(&arm.body, in_loop))
        .or_else(|| {
            node.default
                .as_ref()
                .and_then(|default| body_leaves(&default.body, in_loop))
        })
}

fn check_contain(node: &ContainNode) -> Result<()> {
    if node.propagate {
        if let Some((name, pos)) = &node.binding {
            return Err(invalid(
                format!("contain(true) does not capture errors, so it cannot bind '{name}'; use contain or contain(false)"),
                *pos,
            ));
        }
        if let Some(handler) = node.handlers.first() {
            return Err(invalid(
                "'recover' cannot follow contain(true): that boundary propagates errors instead of containing them",
                handler.pos,
            ));
        }
    }
    let mut general_seen = false;
    let mut typed_seen: Vec<&str> = Vec::new();
    for handler in &node.handlers {
        if general_seen {
            let message = if handler.error_type.is_none() {
                "duplicate general 'recover' handler: a contain can have only one fallback"
            } else {
                "unreachable 'recover' handler: the general handler before it already catches every error"
            };
            return Err(invalid(message, handler.pos));
        }
        match &handler.error_type {
            None => general_seen = true,
            Some(name) => {
                if typed_seen.contains(&name.as_str()) {
                    return Err(invalid(
                        format!("duplicate 'recover' handler for {name}: only the first could ever run"),
                        handler.pos,
                    ));
                }
                typed_seen.push(name);
            }
        }
    }
    if let Some(ensure) = &node.ensure {
        if let Some((pos, what)) = leaves(ensure, false) {
            return Err(invalid(
                format!("'{what}' cannot leave an 'ensure' block: it would silently discard a pending error"),
                pos,
            ));
        }
    }
    Ok(())
}

pub(super) fn contain_returns(node: &ContainNode) -> bool {
    if node.propagate {
        return block_returns(&node.body);
    }
    block_returns(&node.body)
        && node.handlers.iter().any(|h| h.error_type.is_none())
        && node.handlers.iter().all(|h| block_returns(&h.body))
}

pub(super) fn collect_assigned_contain(node: &ContainNode, out: &mut HashSet<String>) {
    collect_assigned(&node.body, out);
    for handler in &node.handlers {
        collect_assigned(&handler.body, out);
    }
    if let Some(ensure) = &node.ensure {
        collect_assigned(ensure, out);
    }
}

impl Compiler {
    pub(super) fn leave_boundaries_for_loop(&mut self, pos: Position, word: &str) -> Result<()> {
        let Some((open, ensures)) = self
            .loops
            .last()
            .map(|context| (context.handlers_open, context.ensure_open))
        else {
            return Ok(());
        };
        if self.ensure_open > ensures {
            return Err(invalid(
                format!("'{word}' cannot leave a 'contain' that has an 'ensure' clause: the cleanup could not run on every path"),
                pos,
            ));
        }
        self.unwind_handlers_to(open, pos)
    }

    pub(super) fn compile_contain(&mut self, node: &ContainNode) -> Result<()> {
        check_contain(node)?;
        let pos = node.pos;
        let mut assigned = HashSet::new();
        collect_assigned_contain(node, &mut assigned);
        self.forget(&assigned);

        let err_slot = match &node.binding {
            Some((name, name_pos)) => {
                let slot = self.declare(name, None, Type::Any, *name_pos)?;
                self.chunk.emit(Instruction::Null, *name_pos);
                self.store_var(slot, true, *name_pos);
                Some(slot)
            }
            None => None,
        };

        let Some(ensure_body) = node.ensure.as_deref() else {
            self.compile_contain_region(node, err_slot, &assigned)?;
            self.forget(&assigned);
            return Ok(());
        };

        let ensure_enter = self.chunk.emit(Instruction::TryEnter(0), pos);
        self.handlers_open += 1;
        self.ensure_open += 1;
        self.compile_contain_region(node, err_slot, &assigned)?;
        self.chunk.emit(Instruction::TryLeave, pos);
        self.handlers_open -= 1;
        self.ensure_open -= 1;

        self.forget(&assigned);
        self.compile_block(ensure_body)?;
        let to_end = self.chunk.emit(Instruction::Jump(0), pos);

        self.patch_jump(ensure_enter)?;
        let pending = self.declare_hidden(None, Type::Any, pos)?;
        let cleanup = self.declare_hidden(None, Type::Any, pos)?;
        self.chunk.emit(Instruction::StoreLocal(pending), pos);
        let cleanup_failed = self.chunk.emit(Instruction::TryEnter(0), pos);
        self.handlers_open += 1;
        self.forget(&assigned);
        self.compile_block(ensure_body)?;
        self.chunk.emit(Instruction::TryLeave, pos);
        self.handlers_open -= 1;
        self.chunk.emit(Instruction::LoadLocal(pending), pos);
        self.chunk.emit(Instruction::Raise, pos);

        self.patch_jump(cleanup_failed)?;
        self.chunk.emit(Instruction::StoreLocal(cleanup), pos);
        self.chunk.emit(Instruction::LoadLocal(pending), pos);
        self.chunk.emit(Instruction::LoadLocal(cleanup), pos);
        self.chunk.emit(Instruction::AttachCleanup, pos);
        self.chunk.emit(Instruction::Raise, pos);

        self.patch_jump(to_end)?;
        self.forget(&assigned);
        Ok(())
    }

    fn compile_contain_region(
        &mut self,
        node: &ContainNode,
        err_slot: Option<u32>,
        assigned: &HashSet<String>,
    ) -> Result<()> {
        let pos = node.pos;
        if node.propagate {
            return self.compile_block(&node.body);
        }
        let enter = self.chunk.emit(Instruction::TryEnter(0), pos);
        self.handlers_open += 1;
        self.compile_block(&node.body)?;
        self.chunk.emit(Instruction::TryLeave, pos);
        self.handlers_open -= 1;
        let mut end_jumps = vec![self.chunk.emit(Instruction::Jump(0), pos)];

        self.patch_jump(enter)?;
        self.forget(assigned);
        let caught = self.declare_hidden(None, Type::Any, pos)?;
        self.chunk.emit(Instruction::StoreLocal(caught), pos);
        if let Some(slot) = err_slot {
            self.chunk.emit(Instruction::LoadLocal(caught), pos);
            self.store_var(slot, false, pos);
        }

        let mut has_general = false;
        for clause in &node.handlers {
            let mut skip = None;
            match &clause.error_type {
                Some(name) => {
                    let index = ERROR_TYPES
                        .iter()
                        .position(|candidate| *candidate == name.as_str())
                        .ok_or_else(|| {
                            invalid(format!("'{name}' is not an error type"), clause.pos)
                        })?;
                    self.chunk.emit(Instruction::LoadLocal(caught), clause.pos);
                    self.chunk
                        .emit(Instruction::MatchError(index as u32), clause.pos);
                    skip = Some(self.chunk.emit(Instruction::JumpIfFalse(0), clause.pos));
                }
                None => has_general = true,
            }
            self.scopes.push(HashMap::new());
            if let Some((name, name_pos)) = &clause.binding {
                let variable =
                    self.declare_loop_variable(name, Some(Type::Error), Type::Error, *name_pos)?;
                self.chunk.emit(Instruction::LoadLocal(caught), *name_pos);
                self.store_var(variable, true, *name_pos);
            }
            self.compile_block(&clause.body)?;
            self.scopes.pop();
            end_jumps.push(self.chunk.emit(Instruction::Jump(0), clause.pos));
            if let Some(skip) = skip {
                self.patch_jump(skip)?;
            }
            self.forget(assigned);
        }
        if !node.handlers.is_empty() && !has_general {
            self.chunk.emit(Instruction::LoadLocal(caught), pos);
            self.chunk.emit(Instruction::Raise, pos);
        }
        for jump in end_jumps {
            self.patch_jump(jump)?;
        }
        Ok(())
    }

    pub(super) fn compile_raise(
        &mut self,
        error_type: Option<&(String, Position)>,
        message: &Expr,
        code: Option<&Expr>,
        pos: Position,
    ) -> Result<()> {
        let message_type = self.compile_expr(message)?;
        let at = message.position();
        match error_type {
            None => {
                if !matches!(message_type, Type::String | Type::Error | Type::Any) {
                    return Err(invalid(
                        format!("invalid 'raise': expected a String message, an Error value or a typed error like NetworkError(\"...\"), found {message_type}"),
                        at,
                    ));
                }
                self.chunk.emit(Instruction::Raise, pos);
            }
            Some((name, name_pos)) => {
                if !matches!(message_type, Type::String | Type::Any) {
                    return Err(invalid(
                        format!("the message of {name} must be a String, found {message_type}"),
                        at,
                    ));
                }
                match code {
                    Some(expr) => {
                        let code_type = self.compile_expr(expr)?;
                        if !matches!(
                            code_type,
                            Type::String | Type::Any | Type::Null | Type::Nullable(BaseType::String)
                        ) {
                            return Err(invalid(
                                format!("the code of {name} must be a String, found {code_type}"),
                                expr.position(),
                            ));
                        }
                    }
                    None => {
                        self.chunk.emit(Instruction::Null, pos);
                    }
                }
                let index = ERROR_TYPES
                    .iter()
                    .position(|candidate| *candidate == name.as_str())
                    .ok_or_else(|| invalid(format!("'{name}' is not an error type"), *name_pos))?;
                self.chunk.emit(Instruction::RaiseAs(index as u32), pos);
            }
        }
        Ok(())
    }
}
