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

use super::scope::Scope;
use super::{Control, Interpreter};
use crate::ast::{ContainNode, Expr, Type};
use crate::errors::{trace_line, ArgonError, Position, Result, ERROR_TYPES};
use crate::vm::{builtins, Value};
use std::io::{BufRead, Write};
use std::rc::Rc;

impl<'p, 'io, W: Write, R: BufRead> Interpreter<'p, 'io, W, R> {
    fn stack_trace(&self, error: &ArgonError) -> Vec<String> {
        let name_of = |level: usize| -> String {
            if level == 0 {
                "<main>".to_string()
            } else {
                self.active
                    .get(level - 1)
                    .and_then(|decl| decl.name.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string())
            }
        };
        let depth = self.active.len();
        let mut lines = vec![trace_line(&name_of(depth), error.line, error.column)];
        for level in (1..=depth).rev() {
            let site = self.call_sites.get(level - 1).copied().unwrap_or(Position::UNKNOWN);
            let (line, column) = if site.is_known() {
                (Some(site.line), Some(site.column))
            } else {
                (None, None)
            };
            lines.push(trace_line(&name_of(level - 1), line, column));
        }
        lines
    }

    pub(super) fn capture(&mut self, error: &mut ArgonError, mark: usize) {
        if error.trace.is_empty() {
            error.trace = self.stack_trace(error);
        }
        self.active.truncate(mark);
        self.call_sites.truncate(mark);
    }

    pub(super) fn raise(
        &mut self,
        error_type: Option<&(String, Position)>,
        message: &'p Expr,
        code: Option<&'p Expr>,
        pos: Position,
        scope: &Rc<Scope>,
    ) -> ArgonError {
        let value = match self.eval(message, scope) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let error = match error_type {
            None => builtins::raise_value(&value),
            Some((name, _)) => {
                let code = match code {
                    Some(expr) => match self.eval(expr, scope) {
                        Ok(code) => code,
                        Err(error) => return error,
                    },
                    None => Value::Null,
                };
                let index = ERROR_TYPES
                    .iter()
                    .position(|candidate| *candidate == name.as_str())
                    .unwrap_or(usize::MAX);
                builtins::raise_typed(u32::try_from(index).unwrap_or(u32::MAX), &value, &code)
            }
        };
        error.at(pos)
    }

    pub(super) fn exec_contain(&mut self, node: &'p ContainNode, scope: &Rc<Scope>) -> Result<Control> {
        if let Some((name, _)) = &node.binding {
            scope.define_variable(name, None, Value::Null);
        }
        let mark = self.active.len();
        let inner = self.contain_region(node, scope, mark);
        let Some(ensure) = &node.ensure else {
            return inner;
        };
        match inner {
            Ok(control) => {
                self.exec_block(ensure, scope)?;
                Ok(control)
            }
            Err(mut pending) if pending.kind.is_catchable() => {
                self.capture(&mut pending, mark);
                match self.exec_block(ensure, scope) {
                    Ok(_) => Err(pending),
                    Err(cleanup) if cleanup.kind.is_catchable() => Err(pending.with_cleanup(cleanup)),
                    Err(cleanup) => Err(cleanup),
                }
            }
            Err(fatal) => Err(fatal),
        }
    }

    fn contain_region(&mut self, node: &'p ContainNode, scope: &Rc<Scope>, mark: usize) -> Result<Control> {
        let mut error = match self.exec_block(&node.body, scope) {
            Err(error) if !node.propagate && error.kind.is_catchable() => error,
            other => return other,
        };
        self.capture(&mut error, mark);
        let error = Rc::new(error);
        if let Some((name, _)) = &node.binding {
            scope.set(name, Value::Error(Rc::clone(&error)));
        }
        for clause in &node.handlers {
            let matches = match &clause.error_type {
                None => true,
                Some(name) => error.type_name() == *name,
            };
            if matches {
                let frame = Scope::child(scope);
                if let Some((name, _)) = &clause.binding {
                    frame.define_variable(name, Some(Type::Error), Value::Error(Rc::clone(&error)));
                }
                return self.exec_block(&clause.body, &frame);
            }
        }
        if node.handlers.is_empty() {
            Ok(Control::Next)
        } else {
            Err((*error).clone())
        }
    }
}
