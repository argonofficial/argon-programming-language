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

use super::contain::leaves;
use super::Compiler;
use crate::ast::Stmt;
use crate::compiler::constants::Constant;
use crate::compiler::instructions::Instruction;
use crate::errors::{ArgonError, ErrorKind, Position, Result};

pub(super) struct DeferScope {
    pub handler_index: usize,
    pub pending: u32,
    pub tmp: u32,
    pub flags: Vec<u32>,
    pub bodies: Vec<Vec<Stmt>>,
}

#[derive(Clone)]
pub(super) struct DeferSnapshot {
    pending: u32,
    tmp: u32,
    flags: Vec<u32>,
    bodies: Vec<Vec<Stmt>>,
}

fn invalid(message: impl Into<String>, pos: Position) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidErrorHandling, message).at(pos)
}

impl Compiler {
    fn bool_constant(&mut self, value: bool, pos: Position) -> Result<()> {
        let index = self.constants.add(Constant::Bool(value)).map_err(|e| e.at(pos))?;
        self.chunk.emit(Instruction::Constant(index), pos);
        Ok(())
    }

    pub(super) fn compile_deferring_stmts(&mut self, statements: &[Stmt]) -> Result<()> {
        let first = statements
            .iter()
            .find_map(|statement| match statement {
                Stmt::Defer { pos, .. } => Some(*pos),
                _ => None,
            })
            .unwrap_or(Position::UNKNOWN);
        let count = statements
            .iter()
            .filter(|statement| matches!(statement, Stmt::Defer { .. }))
            .count();

        let pending = self.declare_hidden(None, crate::ast::Type::Any, first)?;
        let tmp = self.declare_hidden(None, crate::ast::Type::Any, first)?;
        let mut flags = Vec::with_capacity(count);
        for _ in 0..count {
            flags.push(self.declare_hidden(None, crate::ast::Type::Any, first)?);
        }
        self.chunk.emit(Instruction::Null, first);
        self.chunk.emit(Instruction::StoreLocal(pending), first);
        for flag in &flags {
            self.bool_constant(false, first)?;
            self.chunk.emit(Instruction::StoreLocal(*flag), first);
        }

        let enter = self.chunk.emit(Instruction::TryEnter(0), first);
        let handler_index = self.handlers_open;
        self.handlers_open += 1;
        self.defer_scopes.push(DeferScope {
            handler_index,
            pending,
            tmp,
            flags,
            bodies: Vec::new(),
        });

        let body = (|| -> Result<()> {
            self.hoist_functions(statements)?;
            for statement in statements {
                self.compile_stmt(statement)?;
            }
            Ok(())
        })();
        let scope = self.defer_scopes.pop();
        body?;
        self.chunk.emit(Instruction::TryLeave, first);
        self.handlers_open -= 1;
        let Some(scope) = scope else {
            return Err(ArgonError::new(
                ErrorKind::InvalidBytecode,
                "internal compiler error: defer scope lost",
            )
            .at(first));
        };
        let snapshot = DeferSnapshot {
            pending: scope.pending,
            tmp: scope.tmp,
            flags: scope.flags,
            bodies: scope.bodies,
        };

        self.emit_cleanups(&snapshot, first)?;
        let to_end = self.chunk.emit(Instruction::Jump(0), first);

        self.patch_jump(enter)?;
        self.chunk.emit(Instruction::StoreLocal(snapshot.pending), first);
        self.emit_cleanups(&snapshot, first)?;
        self.patch_jump(to_end)?;
        Ok(())
    }

    pub(super) fn compile_defer(&mut self, body: &[Stmt], pos: Position) -> Result<()> {
        if let Some((at, what)) = leaves(body, false) {
            return Err(invalid(
                format!("'{what}' cannot leave a deferred block: it would silently discard a pending error and skip the other deferred blocks"),
                at,
            ));
        }
        let Some(scope) = self.defer_scopes.last_mut() else {
            return Err(invalid(
                "'defer' must be a statement of a block (it cannot be the single body of an arm or branch)",
                pos,
            ));
        };
        let slot = scope.bodies.len();
        let Some(flag) = scope.flags.get(slot).copied() else {
            return Err(invalid("'defer' must be a statement of a block", pos));
        };
        scope.bodies.push(body.to_vec());
        self.bool_constant(true, pos)?;
        self.chunk.emit(Instruction::StoreLocal(flag), pos);
        Ok(())
    }

    fn emit_cleanups(&mut self, snapshot: &DeferSnapshot, pos: Position) -> Result<()> {
        for (index, body) in snapshot.bodies.iter().enumerate().rev() {
            let flag = snapshot.flags[index];
            self.chunk.emit(Instruction::LoadLocal(flag), pos);
            let skip = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
            self.bool_constant(false, pos)?;
            self.chunk.emit(Instruction::StoreLocal(flag), pos);

            let enter = self.chunk.emit(Instruction::TryEnter(0), pos);
            self.handlers_open += 1;
            self.compile_block(body)?;
            self.chunk.emit(Instruction::TryLeave, pos);
            self.handlers_open -= 1;
            let done = self.chunk.emit(Instruction::Jump(0), pos);

            self.patch_jump(enter)?;
            self.chunk.emit(Instruction::StoreLocal(snapshot.tmp), pos);
            self.chunk.emit(Instruction::LoadLocal(snapshot.pending), pos);
            self.chunk.emit(Instruction::Null, pos);
            self.chunk.emit(Instruction::Equal, pos);
            let has_pending = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
            self.chunk.emit(Instruction::LoadLocal(snapshot.tmp), pos);
            self.chunk.emit(Instruction::StoreLocal(snapshot.pending), pos);
            let recorded = self.chunk.emit(Instruction::Jump(0), pos);
            self.patch_jump(has_pending)?;
            self.chunk.emit(Instruction::LoadLocal(snapshot.pending), pos);
            self.chunk.emit(Instruction::LoadLocal(snapshot.tmp), pos);
            self.chunk.emit(Instruction::AttachCleanup, pos);
            self.chunk.emit(Instruction::StoreLocal(snapshot.pending), pos);
            self.patch_jump(recorded)?;
            self.patch_jump(done)?;
            self.patch_jump(skip)?;
        }
        self.chunk.emit(Instruction::LoadLocal(snapshot.pending), pos);
        self.chunk.emit(Instruction::Null, pos);
        self.chunk.emit(Instruction::Equal, pos);
        let to_raise = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
        let end = self.chunk.emit(Instruction::Jump(0), pos);
        self.patch_jump(to_raise)?;
        self.chunk.emit(Instruction::LoadLocal(snapshot.pending), pos);
        self.chunk.emit(Instruction::Raise, pos);
        self.patch_jump(end)?;
        Ok(())
    }

    pub(super) fn unwind_handlers_to(&mut self, target: usize, pos: Position) -> Result<()> {
        let saved = self.handlers_open;
        let mut level = saved;
        while level > target {
            level -= 1;
            self.chunk.emit(Instruction::TryLeave, pos);
            let owner = self
                .defer_scopes
                .iter()
                .rposition(|scope| scope.handler_index == level);
            if let Some(owner) = owner {
                let scope = &self.defer_scopes[owner];
                let snapshot = DeferSnapshot {
                    pending: scope.pending,
                    tmp: scope.tmp,
                    flags: scope.flags.clone(),
                    bodies: scope.bodies.clone(),
                };
                self.handlers_open = level;
                self.emit_cleanups(&snapshot, pos)?;
            }
        }
        self.handlers_open = saved;
        Ok(())
    }
}
