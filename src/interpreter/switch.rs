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
use crate::ast::{CasePattern, DefaultArm, Pattern, SwitchArm, SwitchBody, SwitchNode};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::builtins;
use crate::vm::operations as ops;
use crate::vm::Value;
use std::io::{BufRead, Write};
use std::rc::Rc;

enum Chosen<'p> {
    Arm(&'p SwitchArm, Rc<Scope>),
    Default(&'p DefaultArm),
    Nothing,
}

impl<'p, 'io, W: Write, R: BufRead> Interpreter<'p, 'io, W, R> {
    fn choose_arm(&mut self, node: &'p SwitchNode, scope: &Rc<Scope>) -> Result<Chosen<'p>> {
        let subject = self.eval(&node.subject, scope)?;
        for arm in &node.arms {
            let CasePattern::Alternatives(alternatives) = &arm.pattern else {
                return Err(ArgonError::new(
                    ErrorKind::InvalidSwitch,
                    "'case has ...' needs AUPM, which this Argon build does not contain",
                )
                .at(arm.pos));
            };
            let mut matched = false;
            for alternative in alternatives {
                if self.pattern_matches(alternative, &subject, scope)? {
                    matched = true;
                    break;
                }
            }
            if !matched {
                continue;
            }
            let frame = Scope::child(scope);
            if alternatives.len() == 1 {
                if let (Pattern::Variant { bindings, .. }, Value::Enum(data)) =
                    (&alternatives[0], &subject)
                {
                    for ((name, _), value) in bindings.iter().zip(&data.payload) {
                        frame.define_variable(name, None, value.clone());
                    }
                }
            }
            if let Some((name, _)) = &arm.binding {
                frame.define_variable(name, None, subject.clone());
            }
            if let Some(guard) = &arm.guard {
                let value = self.eval(guard, &frame)?;
                if !ops::expect_bool(&value, "condition").map_err(|e| e.at(guard.position()))? {
                    continue;
                }
            }
            return Ok(Chosen::Arm(arm, frame));
        }
        Ok(match &node.default {
            Some(default) => Chosen::Default(default),
            None => Chosen::Nothing,
        })
    }

    fn pattern_matches(
        &mut self,
        pattern: &'p Pattern,
        subject: &Value,
        scope: &Rc<Scope>,
    ) -> Result<bool> {
        match pattern {
            Pattern::Value(expr) => {
                let value = self.eval(expr, scope)?;
                Ok(ops::values_equal(subject, &value))
            }
            Pattern::Range {
                start,
                end,
                inclusive,
            } => {
                let low = self.eval(start, scope)?;
                let high = self.eval(end, scope)?;
                ops::in_range(subject, &low, &high, *inclusive).map_err(|e| e.at(start.position()))
            }
            Pattern::Type { ty, .. } => Ok(ops::conforms(subject, *ty)),
            Pattern::Variant {
                enum_name, variant, ..
            } => Ok(match self.enums.get(enum_name.as_str()) {
                Some(def) => def
                    .variants
                    .iter()
                    .position(|(name, _)| &**name == variant.as_str())
                    .map_or(false, |index| {
                        builtins::is_variant(subject, def.def, index as u32)
                    }),
                None => false,
            }),
        }
    }

    pub(super) fn exec_switch(&mut self, node: &'p SwitchNode, scope: &Rc<Scope>) -> Result<Control> {
        match self.choose_arm(node, scope)? {
            Chosen::Arm(arm, frame) => self.exec_switch_body(&arm.body, &frame),
            Chosen::Default(default) => self.exec_switch_body(&default.body, scope),
            Chosen::Nothing => Ok(Control::Next),
        }
    }

    fn exec_switch_body(&mut self, body: &'p SwitchBody, scope: &Rc<Scope>) -> Result<Control> {
        match body {
            SwitchBody::Block(statements) => self.exec_block(statements, scope),
            SwitchBody::Stmt(statement) => {
                self.exec_block(std::slice::from_ref(&**statement), scope)
            }
            SwitchBody::Expr(expr) => {
                self.eval(expr, scope)?;
                Ok(Control::Next)
            }
        }
    }

    pub(super) fn eval_switch(&mut self, node: &'p SwitchNode, scope: &Rc<Scope>) -> Result<Value> {
        let (body, frame) = match self.choose_arm(node, scope)? {
            Chosen::Arm(arm, frame) => (&arm.body, frame),
            Chosen::Default(default) => (&default.body, Rc::clone(scope)),
            Chosen::Nothing => return Ok(Value::Null),
        };
        match body {
            SwitchBody::Expr(expr) => self.eval(expr, &frame),
            _ => Ok(Value::Null),
        }
    }
}
