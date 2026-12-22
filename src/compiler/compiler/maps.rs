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

use super::{generics, merge_return_types, assignability, Assign, Compiler};
use crate::ast::{BaseType, Expr, Literal, MapEntry, Stmt, Type, UnaryOp};
use crate::builtins::{MapKey, Method};
use crate::compiler::instructions::{pack_call, Instruction};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use std::collections::{HashMap, HashSet};

fn is_key_scalar(ty: Type) -> bool {
    matches!(ty, Type::Int | Type::Float | Type::String | Type::Bool)
}

pub(in crate::compiler) fn check_key_type(expected: Type, found: Type, pos: Position) -> Result<()> {
    let base = found.strip_nullable();
    if base == Type::Any {
        return Ok(());
    }
    if !is_key_scalar(base) {
        return Err(ArgonError::new(
            ErrorKind::InvalidMapping,
            format!("a value of type {found} cannot be used as a map key: keys are Int, Float, String or Bool"),
        )
        .at(pos));
    }
    if expected != Type::Any && expected != base {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("invalid map key: expected {expected}, found {found}"),
        )
        .at(pos));
    }
    Ok(())
}

pub(super) fn map_assignability(expected: (Type, Type), found: (Type, Type)) -> Assign {
    match (
        slot_assignability(expected.0, found.0),
        slot_assignability(expected.1, found.1),
    ) {
        (Assign::Invalid, _) | (_, Assign::Invalid) => Assign::Invalid,
        (Assign::Direct, Assign::Direct) => Assign::Direct,
        _ => Assign::Checked,
    }
}

fn slot_assignability(expected: Type, found: Type) -> Assign {
    if expected == Type::Any || expected == found {
        return Assign::Direct;
    }
    if found == Type::Any {
        return Assign::Checked;
    }
    if let (Some(expected), Some(found)) = (expected.map_parts(), found.map_parts()) {
        return map_assignability(expected, found);
    }
    match (expected, found) {
        (Type::Array, Type::ArrayOf(_)) => Assign::Direct,
        (Type::ArrayOf(_), Type::Array) => Assign::Checked,
        (Type::Named(a), Type::Named(b)) if generics::named_assignable(a, b) => Assign::Direct,
        _ => Assign::Invalid,
    }
}

fn constant_key(expr: &Expr) -> Option<MapKey> {
    match expr {
        Expr::Literal { value, .. } => MapKey::from_literal(value),
        Expr::Unary {
            op: UnaryOp::Negate,
            operand,
            ..
        } => match &**operand {
            Expr::Literal {
                value: Literal::Int(n),
                ..
            } => n.checked_neg().map(MapKey::Int),
            Expr::Literal {
                value: Literal::Float(f),
                ..
            } => MapKey::from_float(-f),
            _ => None,
        },
        _ => None,
    }
}

fn describe_key(key: &MapKey) -> String {
    match key {
        MapKey::Int(n) => n.to_string(),
        MapKey::Float(bits) => f64::from_bits(*bits).to_string(),
        MapKey::Str(s) => format!("\"{s}\""),
        MapKey::Bool(b) => b.to_string(),
    }
}

fn erase_any(ty: Type) -> Type {
    if let Some((key, value)) = ty.map_parts() {
        return Type::map_of(erase_any(key), erase_any(value));
    }
    if ty == Type::Any {
        Type::ERASED
    } else {
        ty
    }
}

fn array_of(element: Type) -> Type {
    BaseType::from_type(element).map_or(Type::Array, Type::ArrayOf)
}

impl Compiler {
    fn map_type_index(&mut self, ty: Type) -> u32 {
        let index = match self.map_types.iter().position(|known| *known == ty) {
            Some(index) => index,
            None => {
                self.map_types.push(ty);
                self.map_types.len() - 1
            }
        };
        index as u32
    }

    pub(super) fn emit_map_assert(&mut self, expected: Type, pos: Position) {
        let index = self.map_type_index(expected.runtime_form());
        self.chunk.emit(Instruction::AssertMap(index), pos);
    }

    pub(super) fn emit_map_check(&mut self, expected: Type, pos: Position) {
        self.emit_map_assert(expected, pos);
        self.facts
            .map_checks
            .insert(pos.key(), expected.runtime_form());
    }

    pub(in crate::compiler) fn compile_map_literal(
        &mut self,
        entries: &[MapEntry],
        explicit: Option<Type>,
        hint: Option<Type>,
        pos: Position,
    ) -> Result<Type> {
        if let Some(ty) = explicit {
            self.validate_type(ty, pos)?;
        }
        let target = explicit
            .or(hint.filter(|ty| ty.is_map()))
            .map(|ty| generics::subst(ty, &[]));
        let expected = target.and_then(Type::map_parts);
        if expected.is_none() && entries.is_empty() {
            return Err(match hint.filter(|ty| *ty != Type::Any) {
                Some(other) => ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!("a mapping cannot be used where a value of type {other} is expected"),
                ),
                None => ArgonError::new(
                    ErrorKind::InvalidMapping,
                    "cannot infer the key and value types of an empty mapping: write 'Map of K, V {}' or declare the type, as in 'let m: Map of String, Int = {}'",
                ),
            }
            .at(pos));
        }

        let at = self.chunk.emit(Instruction::NewMap(0), pos);
        let mut seen = HashSet::new();
        let mut key_type: Option<Type> = None;
        let mut value_type: Option<Type> = None;
        let mut dynamic_value = false;
        for entry in entries {
            self.chunk.emit(Instruction::Dup, entry.pos);
            let found_key = self.compile_expr(&entry.key)?;
            let key_pos = entry.key.position();
            check_key_type(expected.map_or(Type::Any, |(key, _)| key), found_key, key_pos)?;
            let concrete = found_key.strip_nullable();
            if expected.is_none() && concrete != Type::Any {
                match key_type {
                    Some(previous) if previous != concrete => {
                        return Err(ArgonError::new(
                            ErrorKind::TypeMismatch,
                            format!("the keys of this mapping have incompatible types: {previous} and {concrete}"),
                        )
                        .at(key_pos))
                    }
                    _ => key_type = Some(concrete),
                }
            }
            if let Some(key) = constant_key(&entry.key) {
                if !seen.insert(key.clone()) {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidMapping,
                        format!("duplicate key {} in a mapping literal", describe_key(&key)),
                    )
                    .at(key_pos));
                }
            }

            let slot = expected.map(|(_, value)| value).filter(|ty| *ty != Type::Any);
            let found = self.compile_expr_hint(&entry.value, slot)?;
            if let Some(slot) = slot {
                if matches!(assignability(slot, found), Assign::Invalid) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("invalid map value: expected {slot}, found {found}"),
                    )
                    .at(entry.value.position()));
                }
            }
            if found == Type::Any {
                dynamic_value = true;
            } else {
                value_type = Some(match value_type {
                    None => found,
                    Some(previous) => merge_return_types(previous, found).unwrap_or(Type::Any),
                });
            }
            self.chunk.emit(Instruction::SetIndex, entry.pos);
        }

        let (static_type, runtime_type) = match target {
            Some(ty) => (ty, ty.runtime_form()),
            None => {
                let key = key_type.unwrap_or(Type::Any);
                let runtime_key = key_type.unwrap_or(Type::ERASED);
                let (value, runtime_value) = match value_type {
                    Some(Type::Any) => (Type::Any, Type::Any),
                    _ if dynamic_value => (Type::Any, Type::ERASED),
                    None | Some(Type::Null) => (Type::Any, Type::ERASED),
                    Some(found) => (found, found.runtime_form()),
                };
                (
                    Type::map_of(key, value),
                    Type::map_of(runtime_key, runtime_value),
                )
            }
        };
        let in_generic = self.current_fn.as_ref().map_or(false, |state| state.generic);
        let runtime_type = if in_generic {
            erase_any(runtime_type)
        } else {
            runtime_type
        };
        let runtime_type = *self
            .facts
            .literals
            .entry(pos.key())
            .or_insert(runtime_type);
        let index = self.map_type_index(runtime_type);
        self.chunk.code[at] = Instruction::NewMap(index);
        Ok(static_type)
    }

    pub(in crate::compiler) fn compile_map_method(
        &mut self,
        map_type: Type,
        name: &str,
        args: &[Expr],
        pos: Position,
    ) -> Result<Type> {
        let (key, value) = map_type.map_parts().unwrap_or((Type::Any, Type::Any));
        if !matches!(name, "contains" | "remove" | "clear" | "keys" | "values") {
            return Err(ArgonError::new(
                ErrorKind::InvalidMapping,
                format!("{map_type} has no method '{name}'; maps have: contains, remove, clear, keys, values"),
            )
            .at(pos));
        }
        if let Some(arg) = args.first() {
            let found = self.compile_expr(arg)?;
            check_key_type(key, found, arg.position())?;
        }
        let (instruction, result) = match name {
            "contains" => (Instruction::ArrayContains, Type::Bool),
            "remove" => (Instruction::ArrayRemove, Type::Bool),
            "clear" => (Instruction::ArrayClear, Type::Null),
            "keys" => (
                Instruction::CallMethod(pack_call(Method::Keys.id(), 0)),
                array_of(key),
            ),
            _ => (
                Instruction::CallMethod(pack_call(Method::Values.id(), 0)),
                array_of(value),
            ),
        };
        self.chunk.emit(instruction, pos);
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn compile_entry_loop(
        &mut self,
        var: &str,
        index_var: Option<&str>,
        iterable_type: Type,
        iterable_pos: Position,
        body: &[Stmt],
        pos: Position,
    ) -> Result<()> {
        let parts = iterable_type.map_parts();
        if parts.is_some() && index_var.is_none() {
            return Err(ArgonError::new(
                ErrorKind::InvalidMapping,
                format!("looping over a map needs two variables: 'for key, {var} in ...'"),
            )
            .at(iterable_pos));
        }
        let (key_type, value_type) = parts.unwrap_or((Type::Any, Type::Any));
        let base = self.declare_hidden(None, Type::Any, pos)?;
        let position = self.declare_hidden(Some(Type::Int), Type::Int, pos)?;
        self.declare_hidden(None, Type::Any, pos)?;
        let init = base
            .checked_mul(2)
            .map(|doubled| doubled | u32::from(index_var.is_some()))
            .ok_or_else(|| {
                ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables").at(pos)
            })?;
        self.chunk.emit(Instruction::IterInit(init), iterable_pos);

        let top = self.chunk.code.len();
        self.chunk.emit(Instruction::IterTest(base), iterable_pos);
        let exit = self.chunk.emit(Instruction::JumpIfFalse(0), pos);

        self.scopes.push(HashMap::new());
        let declared = |ty: Type| Some(ty).filter(|ty| *ty != Type::Any);
        let value_slot = self.declare_loop_variable(var, declared(value_type), value_type, pos)?;
        let key_slot = match index_var {
            Some(name) => {
                Some(self.declare_loop_variable(name, declared(key_type), key_type, pos)?)
            }
            None => None,
        };
        self.chunk.emit(Instruction::IterEntry(base), iterable_pos);
        self.store_var(value_slot, true, pos);
        match key_slot {
            Some(slot) => self.store_var(slot, true, pos),
            None => {
                self.chunk.emit(Instruction::Pop, pos);
            }
        };

        let context = self.compile_loop_body(body)?;
        for jump in &context.continues {
            self.patch_jump(*jump)?;
        }
        self.chunk.emit(Instruction::LoadLocal(position), pos);
        self.int_constant(1, pos)?;
        self.chunk.emit(Instruction::Add, pos);
        self.chunk.emit(Instruction::StoreLocal(position), pos);
        self.finish_loop(context, top, exit, pos)
    }
}
