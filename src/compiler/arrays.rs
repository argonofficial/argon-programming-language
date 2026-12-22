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

use super::compiler::maps::check_key_type;
use super::compiler::{assignability, Assign, Compiler};
use super::instructions::{pack_call, Instruction, MAX_ARRAY_LITERAL};
use crate::ast::{BaseType, Expr, Type};
use crate::builtins::{ErrorField, Method, Receiver};
use crate::errors::{ArgonError, ErrorKind, Position, Result};

fn expect_array(ty: Type, what: &str, pos: Position) -> Result<()> {
    if ty.is_array() || ty == Type::Any {
        Ok(())
    } else {
        Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("cannot {what} a value of type {ty}: expected an array"),
        )
        .at(pos))
    }
}

fn is_string(ty: Type) -> bool {
    ty.strip_nullable() == Type::String
}

fn expect_indexable(ty: Type, what: &str, pos: Position) -> Result<()> {
    if is_string(ty) {
        Ok(())
    } else {
        expect_array(ty, what, pos)
    }
}

fn expect_string_arg(ty: Type, method: &str, index: usize, pos: Position) -> Result<()> {
    match ty.strip_nullable() {
        Type::String | Type::Any => Ok(()),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("argument {} of '{method}' must be a String, found {other}", index + 1),
        )
        .at(pos)),
    }
}

fn expect_int_arg(ty: Type, method: &str, index: usize, pos: Position) -> Result<()> {
    match ty.strip_nullable() {
        Type::Int | Type::Any => Ok(()),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("argument {} of '{method}' must be an Int, found {other}", index + 1),
        )
        .at(pos)),
    }
}

fn method_result_type(method: Method, target: Type) -> Type {
    match method {
        Method::Upper
        | Method::Lower
        | Method::Trim
        | Method::Substring
        | Method::Replace
        | Method::Repeat
        | Method::Reversed
        | Method::Join => Type::String,
        Method::StartsWith | Method::EndsWith | Method::Contains | Method::IsEmpty => Type::Bool,
        Method::IndexOf => Type::Int,
        Method::Split | Method::Chars => Type::ArrayOf(BaseType::String),
        Method::Insert | Method::Reverse | Method::Sort => Type::Null,
        Method::Slice => {
            if target.is_array() {
                target
            } else {
                Type::Any
            }
        }
        Method::First | Method::Last => match target {
            Type::ArrayOf(base) => Type::Nullable(base),
            _ => Type::Any,
        },
        Method::Keys | Method::Values => Type::Array,
    }
}

fn expect_index(ty: Type, pos: Position) -> Result<()> {
    match ty.strip_nullable() {
        Type::Int | Type::Any => Ok(()),
        _ => Err(ArgonError::new(
            ErrorKind::InvalidIndex,
            format!("array index must be an Int, found {ty}"),
        )
        .at(pos)),
    }
}

fn expect_subscript(target: Type, index: Type, pos: Position) -> Result<()> {
    let scalar = matches!(
        index.strip_nullable(),
        Type::Int | Type::Float | Type::String | Type::Bool | Type::Any
    );
    if target == Type::Any && scalar {
        Ok(())
    } else {
        expect_index(index, pos)
    }
}

impl Compiler {
    pub(super) fn compile_array_literal(
        &mut self,
        elements: &[Expr],
        hint: Option<Type>,
        pos: Position,
    ) -> Result<Type> {
        let elem = match hint {
            Some(Type::ArrayOf(base)) => Some(base),
            _ => None,
        };
        for element in elements {
            let ty = self.compile_expr(element)?;
            if let Some(base) = elem {
                if matches!(assignability(base.to_type(), ty), Assign::Invalid) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!(
                            "array element of type {ty} cannot be stored in {}",
                            Type::ArrayOf(base)
                        ),
                    )
                    .at(element.position()));
                }
            }
        }
        let count = u32::try_from(elements.len())
            .ok()
            .filter(|count| *count <= MAX_ARRAY_LITERAL)
            .ok_or_else(|| {
                ArgonError::new(ErrorKind::InvalidArgument, "array literal has too many elements")
                    .at(pos)
            })?;
        self.chunk.emit(Instruction::BuildArray { count, elem }, pos);
        if let Some(base) = elem {
            self.facts
                .literals
                .insert(pos.key(), Type::ArrayOf(base));
        }
        Ok(match elem {
            Some(base) => Type::ArrayOf(base),
            None => Type::Array,
        })
    }

    pub(super) fn compile_index(&mut self, target: &Expr, index: &Expr, pos: Position) -> Result<Type> {
        let target_type = self.compile_expr(target)?;
        if let Some((key, value)) = target_type.map_parts() {
            let found = self.compile_expr(index)?;
            check_key_type(key, found, index.position())?;
            self.chunk.emit(Instruction::GetIndex, pos);
            return Ok(value);
        }
        expect_indexable(target_type, "index", pos)?;
        let index_type = self.compile_expr(index)?;
        expect_subscript(target_type, index_type, index.position())?;
        self.chunk.emit(Instruction::GetIndex, pos);
        if is_string(target_type) {
            return Ok(Type::String);
        }
        Ok(target_type.element_type().unwrap_or(Type::Any))
    }

    pub(super) fn compile_index_assign(
        &mut self,
        target: &Expr,
        index: &Expr,
        value: &Expr,
        pos: Position,
    ) -> Result<()> {
        let target_type = self.compile_expr(target)?;
        if let Some((key, element)) = target_type.map_parts() {
            let found = self.compile_expr(index)?;
            check_key_type(key, found, index.position())?;
            let slot = Some(element).filter(|ty| *ty != Type::Any);
            let value_type = self.compile_expr_hint(value, slot)?;
            if let Some(slot) = slot {
                if matches!(assignability(slot, value_type), Assign::Invalid) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("cannot store a value of type {value_type} in {target_type}"),
                    )
                    .at(value.position()));
                }
            }
            self.chunk.emit(Instruction::SetIndex, pos);
            return Ok(());
        }
        if is_string(target_type) {
            return Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                "cannot assign to an element of a String: strings are immutable",
            )
            .at(pos));
        }
        expect_array(target_type, "assign to an element of", pos)?;
        let index_type = self.compile_expr(index)?;
        expect_subscript(target_type, index_type, index.position())?;
        let value_type = self.compile_expr(value)?;
        if let Type::ArrayOf(base) = target_type {
            if matches!(assignability(base.to_type(), value_type), Assign::Invalid) {
                return Err(ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!("cannot store a value of type {value_type} in {target_type}"),
                )
                .at(value.position()));
            }
        }
        self.chunk.emit(Instruction::SetIndex, pos);
        Ok(())
    }

    pub(super) fn compile_property(&mut self, target: &Expr, name: &str, pos: Position) -> Result<Type> {
        let hint = self.variant_hint.take();
        if let Some(index) = self.enum_target(target) {
            return self.compile_variant(index, name, &[], None, hint, target.position(), pos);
        }
        let target_type = self.compile_expr(target)?;
        if target_type.is_map() {
            if name == "length" {
                self.chunk.emit(Instruction::ArrayLength, pos);
                return Ok(Type::Int);
            }
            return Err(ArgonError::new(
                ErrorKind::InvalidMapping,
                format!("{target_type} has no property '{name}'; a key is read with [\"{name}\"]"),
            )
            .at(pos));
        }
        if let Type::Named(_) = target_type {
            return self.compile_field_read(target_type, name, pos);
        }
        if name == "length" {
            expect_indexable(target_type, "read 'length' of", pos)?;
            self.chunk.emit(Instruction::ArrayLength, pos);
            return Ok(Type::Int);
        }
        if let Some(field) = ErrorField::from_name(name) {
            if !matches!(target_type.strip_nullable(), Type::Error | Type::Any) {
                return Err(ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!("cannot read '{name}' of a value of type {target_type}: expected an Error"),
                )
                .at(pos));
            }
            if target_type == Type::Any {
                return self.compile_field_read(target_type, name, pos);
            }
            self.chunk.emit(Instruction::ErrorField(field.id()), pos);
            return Ok(field.static_type());
        }
        if target_type == Type::Any {
            return self.compile_field_read(target_type, name, pos);
        }
        Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            format!("unknown property '{name}'; arrays and Strings have 'length', errors have message, type, code, location, line, column, stack_trace and secondary, structs have their fields"),
        )
        .at(pos))
    }

    fn compile_field_call(
        &mut self,
        target: &Expr,
        name: &str,
        args: &[Expr],
        pos: Position,
    ) -> Result<Type> {
        if let Expr::Variable { name: variable, .. } = target {
            if let Some(function) = self.static_method(variable, name) {
                let mut all = Vec::with_capacity(args.len() + 1);
                all.push(target.clone());
                all.extend(args.iter().cloned());
                return self.compile_direct_call(function, &all, pos, pos, &[]);
            }
        }
        let target_type = self.compile_expr(target)?;
        if target_type == Type::Any {
            return self.emit_dynamic_member_call(name, args, pos);
        }
        if self.has_method(target_type, name) {
            return self.emit_dynamic_member_call(name, args, pos);
        }
        if !matches!(target_type, Type::Named(_)) || target_type.is_map() {
            return Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                format!(
                    "unknown method '{name}'; arrays have: push, pop, remove, clear, {}; Strings have: {}; maps have: contains, remove, clear, keys, values; a struct field that holds a function is called as value.name(...)",
                    Method::names_for(Receiver::Array).join(", "),
                    Method::names_for(Receiver::String).join(", ")
                ),
            )
            .at(pos));
        }
        let field_type = self.compile_field_read(target_type, name, pos).map_err(|error| {
            if error.message.contains("has no field") {
                ArgonError::new(
                    ErrorKind::UndefinedFunction,
                    error.message.replace("has no field", "has no method or field"),
                )
                .at(pos)
            } else {
                error
            }
        })?;
        if !matches!(field_type, Type::Function | Type::Any) {
            return Err(ArgonError::new(
                ErrorKind::InvalidCall,
                format!("cannot call field '{name}' of type {field_type}: it is not a function"),
            )
            .at(pos));
        }
        for arg in args {
            self.compile_expr(arg)?;
        }
        let count = self.argument_count(args, pos)?;
        self.chunk.emit(Instruction::Call(count), pos);
        Ok(Type::Any)
    }

    fn emit_dynamic_member_call(&mut self, name: &str, args: &[Expr], pos: Position) -> Result<Type> {
        for arg in args {
            self.compile_expr(arg)?;
        }
        let count = self.argument_count(args, pos)?;
        let name_index = self.name_constant(name, pos)?;
        if count > 255 || name_index >= (1 << 24) {
            return Err(ArgonError::new(ErrorKind::InvalidBytecode, "call has too many arguments").at(pos));
        }
        self.chunk
            .emit(Instruction::CallMethodDyn((name_index << 8) | count), pos);
        Ok(Type::Any)
    }

    pub(super) fn compile_method(
        &mut self,
        target: &Expr,
        name: &str,
        args: &[Expr],
        pos: Position,
    ) -> Result<Type> {
        let hint = self.variant_hint.take();
        if let Some(index) = self.enum_target(target) {
            return self.compile_variant(index, name, &[], Some(args), hint, target.position(), pos);
        }
        if let Expr::Variable { name: variable, .. } = target {
            if let Some(function) = self.static_method(variable, name) {
                let mut all = Vec::with_capacity(args.len() + 1);
                all.push(target.clone());
                all.extend(args.iter().cloned());
                return self.compile_direct_call(function, &all, pos, pos, &[]);
            }
        }
        let legacy_arity = match name {
            "push" | "remove" | "contains" => Some(1),
            "pop" | "clear" => Some(0),
            _ => None,
        };
        let method = Method::from_name(name);
        let (least, most) = match (legacy_arity, method) {
            (Some(arity), _) => (arity, arity),
            (None, Some(method)) => method.arity(),
            (None, None) => return self.compile_field_call(target, name, args, pos),
        };
        let arity_error = (args.len() < least || args.len() > most).then(|| {
            let expected = if least == most {
                format!("{least} argument{}", if least == 1 { "" } else { "s" })
            } else {
                format!("{least} to {most} arguments")
            };
            ArgonError::new(
                ErrorKind::InvalidArgument,
                format!("'{name}' expects {expected}, found {}", args.len()),
            )
            .at(pos)
        });
        let target_type = self.compile_expr(target)?;
        if self.has_method(target_type, name) {
            return self.emit_dynamic_member_call(name, args, pos);
        }
        if let Some(error) = arity_error {
            return Err(error);
        }
        if target_type.is_map() {
            return self.compile_map_method(target_type, name, args, pos);
        }
        let dynamic_or_string = target_type == Type::Any || is_string(target_type);
        let generic = match legacy_arity {
            None => true,
            Some(_) => name == "contains" && dynamic_or_string,
        };
        if generic {
            if let Some(method) = method {
                return self.compile_generic_method(method, target_type, args, pos);
            }
        }

        expect_array(target_type, &format!("call '{name}' on"), pos)?;
        let mut arg_types = Vec::with_capacity(args.len());
        for arg in args {
            arg_types.push(self.compile_expr(arg)?);
        }

        let element = target_type.element_type().unwrap_or(Type::Any);
        match name {
            "push" => {
                if let Type::ArrayOf(base) = target_type {
                    if matches!(assignability(base.to_type(), arg_types[0]), Assign::Invalid) {
                        return Err(ArgonError::new(
                            ErrorKind::TypeMismatch,
                            format!("cannot push a value of type {} into {target_type}", arg_types[0]),
                        )
                        .at(args[0].position()));
                    }
                }
                self.chunk.emit(Instruction::ArrayPush, pos);
                Ok(Type::Null)
            }
            "pop" => {
                self.chunk.emit(Instruction::ArrayPop, pos);
                Ok(match target_type {
                    Type::ArrayOf(base) => Type::Nullable(base),
                    _ => Type::Any,
                })
            }
            "remove" => {
                expect_subscript(target_type, arg_types[0], args[0].position())?;
                self.chunk.emit(Instruction::ArrayRemove, pos);
                Ok(element)
            }
            "clear" => {
                self.chunk.emit(Instruction::ArrayClear, pos);
                Ok(Type::Null)
            }
            _ => {
                self.chunk.emit(Instruction::ArrayContains, pos);
                Ok(Type::Bool)
            }
        }
    }

    fn compile_generic_method(
        &mut self,
        method: Method,
        target_type: Type,
        args: &[Expr],
        pos: Position,
    ) -> Result<Type> {
        let name = method.name();
        let is_text = is_string(target_type);
        let is_dynamic = target_type == Type::Any;
        let acceptable = match method.receiver() {
            Receiver::String => is_text || is_dynamic,
            Receiver::Array => target_type.is_array() || is_dynamic,
            Receiver::Both => is_text || is_dynamic || target_type.is_array(),
            Receiver::Map => is_dynamic,
        };
        if !acceptable {
            let expected = match method.receiver() {
                Receiver::String => "a String",
                Receiver::Array => "an array",
                Receiver::Both => "an array or a String",
                Receiver::Map => "a map",
            };
            return Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("cannot call '{name}' on a value of type {target_type}: expected {expected}"),
            )
            .at(pos));
        }
        let mut types = Vec::with_capacity(args.len());
        for arg in args {
            types.push(self.compile_expr(arg)?);
        }
        for (index, (ty, arg)) in types.iter().zip(args).enumerate() {
            let at = arg.position();
            match method {
                Method::StartsWith | Method::EndsWith | Method::Split | Method::Replace | Method::Join => {
                    expect_string_arg(*ty, name, index, at)?
                }
                Method::Contains | Method::IndexOf if is_text => {
                    expect_string_arg(*ty, name, index, at)?
                }
                Method::Substring | Method::Repeat => expect_int_arg(*ty, name, index, at)?,
                Method::Slice => expect_index(*ty, at)?,
                Method::Insert if index == 0 => expect_index(*ty, at)?,
                Method::Insert => {
                    if let Type::ArrayOf(base) = target_type {
                        if matches!(assignability(base.to_type(), *ty), Assign::Invalid) {
                            return Err(ArgonError::new(
                                ErrorKind::TypeMismatch,
                                format!("cannot insert a value of type {ty} into {target_type}"),
                            )
                            .at(at));
                        }
                    }
                }
                _ => {}
            }
        }
        let count = u32::try_from(args.len()).unwrap_or(u32::MAX);
        self.chunk
            .emit(Instruction::CallMethod(pack_call(method.id(), count)), pos);
        Ok(method_result_type(method, target_type))
    }
}
