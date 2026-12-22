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

use super::{collect_assigned, collect_assigned_expr, merge_return_types, Compiler};
use crate::ast::generic_types;
use crate::ast::{CasePattern, Expr, Literal, Pattern, Stmt, SwitchBody, SwitchNode, Type, UnaryOp};
use crate::compiler::instructions::Instruction;
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
enum Lit {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
}

impl Lit {
    fn show(&self) -> String {
        match self {
            Lit::Int(n) => n.to_string(),
            Lit::Float(f) => format!("{f:?}"),
            Lit::Str(s) => format!("\"{s}\""),
            Lit::Bool(b) => b.to_string(),
            Lit::Null => "null".to_string(),
        }
    }

    fn runtime_type(&self) -> Option<Type> {
        match self {
            Lit::Int(_) => Some(Type::Int),
            Lit::Float(_) => Some(Type::Float),
            Lit::Str(_) => Some(Type::String),
            Lit::Bool(_) => Some(Type::Bool),
            Lit::Null => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Num {
    I(i64),
    F(f64),
}

impl Num {
    fn show(self) -> String {
        match self {
            Num::I(n) => n.to_string(),
            Num::F(f) => format!("{f:?}"),
        }
    }

    fn exact_f64(self) -> Option<f64> {
        match self {
            Num::F(f) => Some(f),
            Num::I(n) => (n.unsigned_abs() <= (1u64 << 53)).then_some(n as f64),
        }
    }
}

fn compare(a: Num, b: Num) -> Option<Ordering> {
    match (a, b) {
        (Num::I(x), Num::I(y)) => Some(x.cmp(&y)),
        _ => a.exact_f64()?.partial_cmp(&b.exact_f64()?),
    }
}

fn number_of(lit: &Lit) -> Option<Num> {
    match lit {
        Lit::Int(n) => Some(Num::I(*n)),
        Lit::Float(f) => Some(Num::F(*f)),
        _ => None,
    }
}

fn literal_value(expr: &Expr) -> Option<Lit> {
    match expr {
        Expr::Literal { value, .. } => Some(match value {
            Literal::Int(n) => Lit::Int(*n),
            Literal::Float(f) => Lit::Float(*f),
            Literal::Num(..) => return None,
            Literal::Str(s) => Lit::Str(s.to_string()),
            Literal::Bool(b) => Lit::Bool(*b),
            Literal::Null => Lit::Null,
        }),
        Expr::Unary {
            op: UnaryOp::Negate,
            operand,
            ..
        } => match &**operand {
            Expr::Literal {
                value: Literal::Int(n),
                ..
            } => n.checked_neg().map(Lit::Int),
            Expr::Literal {
                value: Literal::Float(f),
                ..
            } => Some(Lit::Float(-f)),
            _ => None,
        },
        _ => None,
    }
}

fn lit_equal(a: &Lit, b: &Lit) -> bool {
    match (a, b) {
        (Lit::Int(x), Lit::Int(y)) => x == y,
        (Lit::Float(x), Lit::Float(y)) => x == y,
        (Lit::Int(i), Lit::Float(f)) | (Lit::Float(f), Lit::Int(i)) => {
            f.fract() == 0.0
                && *f >= -9_223_372_036_854_775_808.0
                && *f < 9_223_372_036_854_775_808.0
                && *f as i64 == *i
        }
        (Lit::Str(x), Lit::Str(y)) => x == y,
        (Lit::Bool(x), Lit::Bool(y)) => x == y,
        (Lit::Null, Lit::Null) => true,
        _ => false,
    }
}

#[derive(Debug, Clone)]
enum Seen {
    Value(Lit),
    Range(Num, Num),
    Type(Type),
    Variant(usize, usize),
}

enum Shadow {
    Duplicate,
    Covered,
}

fn value_shadow(lit: &Lit, known: &[Seen]) -> Option<Shadow> {
    for seen in known {
        match seen {
            Seen::Value(other) if lit_equal(lit, other) => return Some(Shadow::Duplicate),
            Seen::Range(low, high) => {
                if let Some(n) = number_of(lit) {
                    let above = matches!(compare(*low, n), Some(Ordering::Less | Ordering::Equal));
                    let below = matches!(compare(n, *high), Some(Ordering::Less | Ordering::Equal));
                    if above && below {
                        return Some(Shadow::Covered);
                    }
                }
            }
            Seen::Type(ty) if lit.runtime_type() == Some(*ty) => return Some(Shadow::Covered),
            _ => {}
        }
    }
    None
}

fn range_shadow(low: Num, high: Num, known: &[Seen]) -> Option<Shadow> {
    for seen in known {
        if let Seen::Range(other_low, other_high) = seen {
            let above = matches!(compare(*other_low, low), Some(Ordering::Less | Ordering::Equal));
            let below = matches!(compare(high, *other_high), Some(Ordering::Less | Ordering::Equal));
            if above && below {
                return Some(Shadow::Covered);
            }
        }
    }
    None
}

fn type_shadow(ty: Type, known: &[Seen]) -> Option<Shadow> {
    for seen in known {
        if let Seen::Type(other) = seen {
            if *other == ty {
                return Some(Shadow::Duplicate);
            }
            if *other == Type::Array && matches!(ty, Type::ArrayOf(_)) {
                return Some(Shadow::Covered);
            }
        }
    }
    None
}

fn type_can_match(subject: Type, pattern: Type) -> bool {
    match subject {
        Type::Any => true,
        Type::Nullable(base) => base.to_type() == pattern,
        Type::Null => false,
        Type::Array => matches!(pattern, Type::Array | Type::ArrayOf(_)),
        Type::ArrayOf(_) => pattern == Type::Array || pattern == subject,
        other => other == pattern,
    }
}

fn invalid(message: impl Into<String>, pos: Position) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidSwitch, message).at(pos)
}

fn shadow_error(shadow: Shadow, what: &str, pos: Position) -> ArgonError {
    match shadow {
        Shadow::Duplicate => invalid(
            format!("duplicate case: {what} is already handled by an earlier case"),
            pos,
        ),
        Shadow::Covered => invalid(
            format!("unreachable case: {what} is already covered by an earlier case"),
            pos,
        ),
    }
}

impl Compiler {
    pub(super) fn compile_switch(&mut self, node: &SwitchNode) -> Result<Type> {
        for arm in &node.arms {
            if let CasePattern::Components(components) = &arm.pattern {
                let pos = components.first().map_or(arm.pos, |c| c.pos);
                return Err(invalid(
                    "'case has ...' needs AUPM (entities and components), which this Argon build does not contain: there is no entity, component or AUPM API to check against. Use value, range, '|' and type patterns instead",
                    pos,
                ));
            }
        }

        let mut assigned = HashSet::new();
        collect_assigned_switch(node, &mut assigned);
        self.forget(&assigned);

        let subject_type = self.compile_expr(&node.subject)?;
        let subject_pos = node.subject.position();
        let slot = self.declare_hidden(None, Type::Any, node.pos)?;
        self.chunk.emit(Instruction::StoreLocal(slot), subject_pos);

        let enum_subject: Option<(usize, Vec<Type>)> = match subject_type {
            Type::Named(index) => generic_types::lookup(index).and_then(|entry| {
                self.is_enum_name(&entry.name).map(|def| (def, entry.args.clone()))
            }),
            _ => None,
        };
        let mut covered_variants: Vec<(usize, usize)> = Vec::new();
        let mut known: Vec<Seen> = Vec::new();
        let mut covers_true = false;
        let mut covers_false = false;
        let mut end_jumps: Vec<usize> = Vec::new();
        let mut result_type: Option<Type> = None;

        for arm in &node.arms {
            let CasePattern::Alternatives(original) = &arm.pattern else {
                continue;
            };
            let alternatives: Vec<Pattern> = original
                .iter()
                .map(|alternative| self.normalize_pattern(alternative))
                .collect();
            let alternatives = &alternatives;
            let mark = known.len();
            let (mut arm_true, mut arm_false) = (false, false);
            for alternative in alternatives {
                self.check_alternative(alternative, subject_type, &mut known)?;
                if let Pattern::Value(expr) = alternative {
                    match literal_value(expr) {
                        Some(Lit::Bool(true)) => arm_true = true,
                        Some(Lit::Bool(false)) => arm_false = true,
                        _ => {}
                    }
                }
            }
            if arm.guard.is_none() {
                for alternative in alternatives {
                    if let Pattern::Variant { enum_name, variant, pos, .. } = alternative {
                        let (def, index, _) = self.variant_info(enum_name, variant, *pos)?;
                        covered_variants.push((def, index));
                    }
                }
            }
            if arm.guard.is_some() {
                known.truncate(mark);
            } else {
                covers_true |= arm_true;
                covers_false |= arm_false;
            }

            self.forget(&assigned);
            let mut next_arm: Vec<usize> = Vec::new();
            let mut matched: Vec<usize> = Vec::new();
            for (index, alternative) in alternatives.iter().enumerate() {
                self.emit_alternative_test(alternative, slot, subject_type)?;
                let at = pattern_position(alternative);
                let miss = self.chunk.emit(Instruction::JumpIfFalse(0), at);
                if index + 1 < alternatives.len() {
                    matched.push(self.chunk.emit(Instruction::Jump(0), at));
                    self.patch_jump(miss)?;
                } else {
                    next_arm.push(miss);
                }
            }
            for jump in matched {
                self.patch_jump(jump)?;
            }

            self.scopes.push(HashMap::new());
            self.bind_variant_payload(alternatives, slot, subject_type, &enum_subject)?;
            if let Some((name, name_pos)) = &arm.binding {
                let ty = binding_type(&alternatives[0], subject_type);
                let declared = if ty == Type::Any { None } else { Some(ty) };
                let variable = self.declare_loop_variable(name, declared, ty, *name_pos)?;
                self.chunk.emit(Instruction::LoadLocal(slot), *name_pos);
                self.store_var(variable, true, *name_pos);
            }
            if let Some(guard) = &arm.guard {
                let guard_type = self.compile_expr(guard)?;
                if !matches!(guard_type, Type::Bool | Type::Any | Type::Nullable(_)) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("the guard of a case must be a Bool, found {guard_type}"),
                    )
                    .at(guard.position()));
                }
                next_arm.push(self.chunk.emit(Instruction::JumpIfFalse(0), guard.position()));
            }
            let body_type = self.compile_switch_body(&arm.body)?;
            self.scopes.pop();
            if let Some(ty) = body_type {
                result_type = Some(merge_arm(result_type, ty, arm.pos)?);
            }
            end_jumps.push(self.chunk.emit(Instruction::Jump(0), arm.pos));
            for jump in next_arm {
                self.patch_jump(jump)?;
            }
        }

        let mut exhaustive = subject_type == Type::Bool && covers_true && covers_false;
        if let Some((def, _)) = &enum_subject {
            let missing: Vec<String> = (0..self.enum_variant_count(*def))
                .filter(|variant| !covered_variants.contains(&(*def, *variant)))
                .map(|variant| format!("{}.{}", self.enum_name_of(*def), self.enum_variant_name(*def, variant)))
                .collect();
            if missing.is_empty() {
                exhaustive = true;
            } else if node.default.is_none() {
                return Err(invalid(
                    format!("non-exhaustive switch: missing {} (handle every variant or add a 'default' case)", missing.join(", ")),
                    node.pos,
                ));
            }
        }
        match &node.default {
            Some(default) => {
                self.forget(&assigned);
                let body_type = self.compile_switch_body(&default.body)?;
                if let Some(ty) = body_type {
                    result_type = Some(merge_arm(result_type, ty, default.pos)?);
                }
            }
            None if node.is_expression => {
                if !exhaustive {
                    return Err(invalid(
                        "a switch expression needs a 'default' case so that it has a value on every path (only a Bool switch covering both true and false is complete without one)",
                        node.pos,
                    ));
                }
                self.chunk.emit(Instruction::Null, node.pos);
            }
            None => {}
        }
        for jump in end_jumps {
            self.patch_jump(jump)?;
        }
        self.forget(&assigned);
        if node.is_expression {
            Ok(result_type.unwrap_or(Type::Null))
        } else {
            Ok(Type::Null)
        }
    }

    fn compile_switch_body(&mut self, body: &SwitchBody) -> Result<Option<Type>> {
        match body {
            SwitchBody::Expr(expr) => Ok(Some(self.compile_expr(expr)?)),
            SwitchBody::Block(statements) => {
                self.compile_block(statements)?;
                Ok(None)
            }
            SwitchBody::Stmt(statement) => {
                if let Stmt::Defer { pos, .. } = &**statement {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidErrorHandling,
                        "'defer' cannot be the single statement of a case: use a block",
                    )
                    .at(*pos));
                }
                self.compile_block(std::slice::from_ref(&**statement))?;
                Ok(None)
            }
        }
    }

    fn check_alternative(
        &mut self,
        alternative: &Pattern,
        subject_type: Type,
        known: &mut Vec<Seen>,
    ) -> Result<()> {
        match alternative {
            Pattern::Value(expr) => {
                if let Some(lit) = literal_value(expr) {
                    if let Some(shadow) = value_shadow(&lit, known) {
                        return Err(shadow_error(shadow, &format!("the value {}", lit.show()), expr.position()));
                    }
                    known.push(Seen::Value(lit));
                }
            }
            Pattern::Range {
                start,
                end,
                inclusive,
            } => {
                let low = literal_value(start).as_ref().and_then(number_of);
                let high = literal_value(end).as_ref().and_then(number_of);
                if let (Some(low), Some(high)) = (low, high) {
                    if !*inclusive {
                        if matches!(compare(low, high), Some(Ordering::Greater | Ordering::Equal)) {
                            return Err(invalid(
                                format!(
                                    "empty range {}..<{}: the start must be less than the end (the end is excluded)",
                                    low.show(),
                                    high.show()
                                ),
                                start.position(),
                            ));
                        }
                        return Ok(());
                    }
                    if compare(low, high) == Some(Ordering::Greater) {
                        return Err(invalid(
                            format!(
                                "invalid range {}..{}: the start must not be greater than the end (both ends are included)",
                                low.show(),
                                high.show()
                            ),
                            start.position(),
                        ));
                    }
                    let what = format!("the range {}..{}", low.show(), high.show());
                    if let Some(shadow) = range_shadow(low, high, known) {
                        return Err(shadow_error(shadow, &what, start.position()));
                    }
                    known.push(Seen::Range(low, high));
                }
            }
            Pattern::Variant {
                enum_name,
                variant,
                bindings,
                pos,
            } => {
                let (def, index, payload) = self.variant_info(enum_name, variant, *pos)?;
                if bindings.len() != payload.len() {
                    return Err(invalid(
                        format!(
                            "{enum_name}.{variant} carries {} value{} but the pattern names {}",
                            payload.len(),
                            if payload.len() == 1 { "" } else { "s" },
                            bindings.len()
                        ),
                        *pos,
                    ));
                }
                let compatible = match subject_type {
                    Type::Any => true,
                    Type::Named(subject) => generic_types::lookup(subject)
                        .map_or(false, |entry| entry.name == *enum_name),
                    _ => false,
                };
                if !compatible {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("this case can never match: a value of type {subject_type} is never a {enum_name}"),
                    )
                    .at(*pos));
                }
                if known.iter().any(|seen| matches!(seen, Seen::Variant(d, v) if *d == def && *v == index)) {
                    return Err(shadow_error(Shadow::Duplicate, &format!("the variant {enum_name}.{variant}"), *pos));
                }
                known.push(Seen::Variant(def, index));
            }
            Pattern::Type { ty, pos } => {
                if !type_can_match(subject_type, *ty) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("this case can never match: a value of type {subject_type} is never a {ty}"),
                    )
                    .at(*pos));
                }
                if let Some(shadow) = type_shadow(*ty, known) {
                    return Err(shadow_error(shadow, &format!("the type {ty}"), *pos));
                }
                known.push(Seen::Type(*ty));
            }
        }
        Ok(())
    }

    fn normalize_pattern(&self, pattern: &Pattern) -> Pattern {
        if let Pattern::Value(Expr::Property { target, name, pos }) = pattern {
            if let Expr::Variable { name: enum_name, .. } = &**target {
                if self.enum_target(target).is_some() {
                    return Pattern::Variant {
                        enum_name: enum_name.clone(),
                        variant: name.clone(),
                        bindings: Vec::new(),
                        pos: *pos,
                    };
                }
            }
        }
        pattern.clone()
    }

    fn bind_variant_payload(
        &mut self,
        alternatives: &[Pattern],
        slot: u32,
        subject_type: Type,
        enum_subject: &Option<(usize, Vec<Type>)>,
    ) -> Result<()> {
        let _ = subject_type;
        let with_names = alternatives.iter().any(|alternative| {
            matches!(alternative, Pattern::Variant { bindings, .. } if !bindings.is_empty())
        });
        if !with_names {
            return Ok(());
        }
        if alternatives.len() > 1 {
            return Err(invalid(
                "a variant pattern that names its payload cannot be combined with '|' alternatives: it would be ambiguous which alternative the names refer to",
                pattern_position(&alternatives[0]),
            ));
        }
        let Pattern::Variant {
            enum_name,
            variant,
            bindings,
            pos,
        } = &alternatives[0]
        else {
            return Ok(());
        };
        let (def, _, payload) = self.variant_info(enum_name, variant, *pos)?;
        let args: Vec<Type> = match enum_subject {
            Some((subject_def, args)) if *subject_def == def => args.clone(),
            _ => Vec::new(),
        };
        for (position, ((name, name_pos), declared)) in bindings.iter().zip(&payload).enumerate() {
            let ty = super::generics::subst(*declared, &args);
            let declared_type = if ty == Type::Any { None } else { Some(ty) };
            let variable = self.declare_loop_variable(name, declared_type, ty, *name_pos)?;
            self.chunk.emit(Instruction::LoadLocal(slot), *name_pos);
            self.chunk.emit(Instruction::GetPayload(position as u32), *name_pos);
            self.store_var(variable, true, *name_pos);
        }
        Ok(())
    }

    fn emit_alternative_test(
        &mut self,
        alternative: &Pattern,
        slot: u32,
        subject_type: Type,
    ) -> Result<()> {
        match alternative {
            Pattern::Value(expr) => {
                let at = expr.position();
                self.chunk.emit(Instruction::LoadLocal(slot), at);
                let value_type = self.compile_expr(expr)?;
                check_value_pattern(subject_type, value_type, at)?;
                self.chunk.emit(Instruction::Equal, at);
            }
            Pattern::Range {
                start,
                end,
                inclusive,
            } => {
                let at = start.position();
                if !(subject_type.strip_nullable().is_numeric() || subject_type == Type::Any) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("a range pattern needs a number to test, found {subject_type}"),
                    )
                    .at(at));
                }
                self.chunk.emit(Instruction::LoadLocal(slot), at);
                for bound in [start, end] {
                    let bound_type = self.compile_expr(bound)?;
                    if !(bound_type.is_numeric() || bound_type == Type::Any) {
                        return Err(ArgonError::new(
                            ErrorKind::TypeMismatch,
                            format!("the bounds of a range must be numbers, found {bound_type}"),
                        )
                        .at(bound.position()));
                    }
                }
                self.chunk.emit(
                    if *inclusive {
                        Instruction::MatchRange
                    } else {
                        Instruction::MatchRangeExcl
                    },
                    at,
                );
            }
            Pattern::Type { ty, pos } => {
                self.chunk.emit(Instruction::LoadLocal(slot), *pos);
                self.chunk.emit(Instruction::MatchType(ty.tag()), *pos);
            }
            Pattern::Variant {
                enum_name,
                variant,
                pos,
                ..
            } => {
                let (def, index, _) = self.variant_info(enum_name, variant, *pos)?;
                self.chunk.emit(Instruction::LoadLocal(slot), *pos);
                self.chunk
                    .emit(Instruction::MatchVariant(((def as u32) << 16) | index as u32), *pos);
            }
        }
        Ok(())
    }
}

fn pattern_position(pattern: &Pattern) -> Position {
    match pattern {
        Pattern::Value(expr) => expr.position(),
        Pattern::Range { start, .. } => start.position(),
        Pattern::Type { pos, .. } | Pattern::Variant { pos, .. } => *pos,
    }
}

fn check_value_pattern(subject: Type, value: Type, pos: Position) -> Result<()> {
    let mismatch = |message: String| Err(ArgonError::new(ErrorKind::TypeMismatch, message).at(pos));
    if value.is_array() || value == Type::Function {
        return mismatch(format!(
            "a case value must be a number, String, Bool or null, found {value}"
        ));
    }
    if subject == Type::Any || value == Type::Any {
        return Ok(());
    }
    if value == Type::Null {
        return if matches!(subject, Type::Nullable(_) | Type::Null) {
            Ok(())
        } else {
            mismatch(format!(
                "this case can never match: a value of type {subject} is never null"
            ))
        };
    }
    let base = subject.strip_nullable();
    if (base.is_numeric() && value.is_numeric()) || base == value {
        return Ok(());
    }
    mismatch(format!(
        "this case can never match: a value of type {value} is never equal to a {subject}"
    ))
}

fn binding_type(alternative: &Pattern, subject: Type) -> Type {
    match alternative {
        Pattern::Type { ty, .. } => *ty,
        Pattern::Variant { .. } => Type::Any,
        Pattern::Range { .. } => {
            let base = subject.strip_nullable();
            if base.is_numeric() {
                base
            } else {
                Type::Any
            }
        }
        Pattern::Value(expr) => match literal_value(expr) {
            Some(Lit::Str(_)) => Type::String,
            Some(Lit::Bool(_)) => Type::Bool,
            Some(Lit::Null) => Type::Null,
            Some(_) => subject.strip_nullable(),
            None => subject,
        },
    }
}

fn merge_arm(current: Option<Type>, ty: Type, pos: Position) -> Result<Type> {
    match current {
        None => Ok(ty),
        Some(previous) => merge_return_types(previous, ty).ok_or_else(|| {
            ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("the arms of a switch expression produce incompatible types: {previous} and {ty}"),
            )
            .at(pos)
        }),
    }
}

pub(super) fn collect_assigned_switch(node: &SwitchNode, out: &mut HashSet<String>) {
    collect_assigned_expr(&node.subject, out);
    let body = |body: &SwitchBody, out: &mut HashSet<String>| match body {
        SwitchBody::Expr(expr) => collect_assigned_expr(expr, out),
        SwitchBody::Block(statements) => collect_assigned(statements, out),
        SwitchBody::Stmt(statement) => collect_assigned(std::slice::from_ref(&**statement), out),
    };
    for arm in &node.arms {
        if let CasePattern::Alternatives(alternatives) = &arm.pattern {
            for alternative in alternatives {
                match alternative {
                    Pattern::Value(expr) => collect_assigned_expr(expr, out),
                    Pattern::Range { start, end, .. } => {
                        collect_assigned_expr(start, out);
                        collect_assigned_expr(end, out);
                    }
                    Pattern::Type { .. } | Pattern::Variant { .. } => {}
                }
            }
        }
        if let Some(guard) = &arm.guard {
            collect_assigned_expr(guard, out);
        }
        body(&arm.body, out);
    }
    if let Some(default) = &node.default {
        body(&default.body, out);
    }
}
