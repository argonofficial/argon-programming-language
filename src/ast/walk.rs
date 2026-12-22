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

use super::nodes::{CasePattern, Expr, ForKind, Pattern, Stmt, SwitchBody, SwitchNode};
use crate::errors::Position;

pub fn input_targets(stmt: &Stmt) -> Vec<(String, Position)> {
    let mut targets = Vec::new();
    match stmt {
        Stmt::Let { init, .. } => {
            if let Some(init) = init {
                in_expr(init, &mut targets);
            }
        }
        Stmt::Assign { value, .. } => in_expr(value, &mut targets),
        Stmt::Out { args, .. } | Stmt::Outln { args, .. } => {
            for arg in args {
                in_expr(arg, &mut targets);
            }
        }
        Stmt::Input { target, pos } => {
            targets.extend(target.iter().map(|name| (name.clone(), *pos)));
        }
        Stmt::IndexAssign {
            target,
            index,
            value,
            ..
        } => {
            in_expr(target, &mut targets);
            in_expr(index, &mut targets);
            in_expr(value, &mut targets);
        }
        Stmt::Expr { expr, .. } => in_expr(expr, &mut targets),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                in_expr(value, &mut targets);
            }
        }
        Stmt::If { condition, .. } | Stmt::While { condition, .. } => {
            in_expr(condition, &mut targets);
        }
        Stmt::For { kind, .. } => match kind {
            ForKind::Range {
                start, end, step, ..
            } => {
                in_expr(start, &mut targets);
                in_expr(end, &mut targets);
                if let Some(step) = step {
                    in_expr(step, &mut targets);
                }
            }
            ForKind::Each { iterable } => in_expr(iterable, &mut targets),
        },
        Stmt::Switch { node } => in_switch(node, &mut targets),
        Stmt::Raise { message, code, .. } => {
            in_expr(message, &mut targets);
            if let Some(code) = code {
                in_expr(code, &mut targets);
            }
        }
        Stmt::Contain { .. } => {}
        Stmt::FieldAssign { target, value, .. } => {
            in_expr(target, &mut targets);
            in_expr(value, &mut targets);
        }
        Stmt::Defer { .. } | Stmt::Block { .. } | Stmt::Struct(_) | Stmt::Enum(_) => {}
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Function(_) => {}
        Stmt::Import(_) | Stmt::Export(_) => {}
    }
    targets
}

fn in_expr(expr: &Expr, out: &mut Vec<(String, Position)>) {
    match expr {
        Expr::Input {
            target: Some(name),
            pos,
        } => out.push((name.clone(), *pos)),
        Expr::Unary { operand, .. } | Expr::Await { operand, .. } => in_expr(operand, out),
        Expr::Binary { left, right, .. } => {
            in_expr(left, out);
            in_expr(right, out);
        }
        Expr::Array { elements, .. } => {
            for element in elements {
                in_expr(element, out);
            }
        }
        Expr::Map { entries, .. } => {
            for entry in entries {
                in_expr(&entry.key, out);
                in_expr(&entry.value, out);
            }
        }
        Expr::Index { target, index, .. } => {
            in_expr(target, out);
            in_expr(index, out);
        }
        Expr::Method { target, args, .. } => {
            in_expr(target, out);
            for arg in args {
                in_expr(arg, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            in_expr(callee, out);
            for arg in args {
                in_expr(arg, out);
            }
        }
        Expr::Property { target, .. } => in_expr(target, out),
        Expr::If {
            condition,
            then_value,
            else_value,
            ..
        } => {
            in_expr(condition, out);
            in_expr(then_value, out);
            in_expr(else_value, out);
        }
        Expr::SafeAccess { target, args, .. } => {
            in_expr(target, out);
            for arg in args.iter().flatten() {
                in_expr(arg, out);
            }
        }
        Expr::Switch { node } => in_switch(node, out),
        Expr::GenericCall { args, .. } => {
            for arg in args {
                in_expr(arg, out);
            }
        }
        Expr::GenericVariant { args, .. } => {
            for arg in args.iter().flatten() {
                in_expr(arg, out);
            }
        }
        Expr::Function { .. }
        | Expr::Literal { .. }
        | Expr::Variable { .. }
        | Expr::Input { target: None, .. } => {}
    }
}

fn in_switch(node: &SwitchNode, out: &mut Vec<(String, Position)>) {
    in_expr(&node.subject, out);
    for arm in &node.arms {
        if let CasePattern::Alternatives(alternatives) = &arm.pattern {
            for alternative in alternatives {
                match alternative {
                    Pattern::Value(value) => in_expr(value, out),
                    Pattern::Range { start, end, .. } => {
                        in_expr(start, out);
                        in_expr(end, out);
                    }
                    Pattern::Type { .. } | Pattern::Variant { .. } => {}
                }
            }
        }
        if let Some(guard) = &arm.guard {
            in_expr(guard, out);
        }
        if let SwitchBody::Expr(value) = &arm.body {
            in_expr(value, out);
        }
    }
    if let Some(default) = &node.default {
        if let SwitchBody::Expr(value) = &default.body {
            in_expr(value, out);
        }
    }
}
