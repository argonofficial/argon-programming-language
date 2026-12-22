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

use super::{assignability, Assign, Compiler, Resolved};
use crate::ast::generic_types;
use crate::ast::{
    EnumDecl, Expr, FieldDecl, GenericParam, Stmt, StructDecl, Type, VariantDecl, MAP_TYPE_NAME,
};
use crate::compiler::constants::Constant;
use crate::compiler::instructions::Instruction;
use crate::errors::{short_name, ArgonError, ErrorKind, Position, Result};

pub(super) struct StructInfo {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
}

pub(super) struct EnumInfo {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<VariantDecl>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TypeKind {
    Struct(usize),
    Enum(usize),
}

fn generic_error(message: impl Into<String>, pos: Position) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidGeneric, message).at(pos)
}

pub(super) fn subst(ty: Type, args: &[Type]) -> Type {
    match ty {
        Type::Param(index) => args.get(index as usize).copied().unwrap_or(Type::Any),
        Type::Named(index) => match generic_types::lookup(index) {
            Some(entry) if !entry.args.is_empty() => {
                let replaced: Vec<Type> = entry.args.iter().map(|arg| subst(*arg, args)).collect();
                if entry.name == crate::ast::GENERIC_ARRAY_NAME {
                    return match replaced.first() {
                        Some(element) if !mentions_param(*element) => Type::array_of_element(*element),
                        _ => generic_types::intern(&entry.name, &replaced),
                    };
                }
                generic_types::intern(&entry.name, &replaced)
            }
            _ => ty,
        },
        other => other,
    }
}

pub(super) fn mentions_param(ty: Type) -> bool {
    match ty {
        Type::Param(_) => true,
        Type::Named(index) => generic_types::lookup(index)
            .map_or(false, |entry| entry.args.iter().any(|arg| mentions_param(*arg))),
        _ => false,
    }
}

pub(super) fn named_assignable(expected: u32, actual: u32) -> bool {
    if expected == actual {
        return true;
    }
    let (Some(e), Some(a)) = (generic_types::lookup(expected), generic_types::lookup(actual)) else {
        return false;
    };
    e.name == a.name
        && e.args.len() == a.args.len()
        && e.args.iter().zip(&a.args).all(|(x, y)| match (*x, *y) {
            (Type::Any, _) | (_, Type::Any) => true,
            (Type::Named(p), Type::Named(q)) => named_assignable(p, q),
            (p, q) => p == q,
        })
}

fn is_scalar(ty: Type) -> bool {
    matches!(ty, Type::Int | Type::Float | Type::String | Type::Bool)
}

impl Compiler {

    pub(super) fn register_types(&mut self, statements: &[Stmt]) -> Result<()> {
        for statement in statements {
            match statement {
                Stmt::Struct(decl) => self.register_struct(decl)?,
                Stmt::Enum(decl) => self.register_enum(decl)?,
                _ => {}
            }
        }
        for index in 0..self.structs.len() {
            let (generics, fields) = {
                let info = &self.structs[index];
                (info.generics.clone(), info.fields.clone())
            };
            check_generics(&generics)?;
            let mut seen = Vec::new();
            for field in &fields {
                if seen.contains(&field.name.as_str()) {
                    return Err(generic_error(
                        format!("duplicate field '{}' in struct {}", field.name, self.structs[index].name),
                        field.pos,
                    ));
                }
                seen.push(field.name.as_str());
                self.validate_type(field.ty, field.pos)?;
            }
        }
        for index in 0..self.enums.len() {
            let (generics, variants) = {
                let info = &self.enums[index];
                (info.generics.clone(), info.variants.clone())
            };
            check_generics(&generics)?;
            let mut seen = Vec::new();
            for variant in &variants {
                if seen.contains(&variant.name.as_str()) {
                    return Err(generic_error(
                        format!("duplicate variant '{}' in enum {}", variant.name, self.enums[index].name),
                        variant.pos,
                    ));
                }
                seen.push(variant.name.as_str());
                if variant.payload.len() > 255 {
                    return Err(generic_error("too many values in a variant", variant.pos));
                }
                for ty in &variant.payload {
                    self.validate_type(*ty, variant.pos)?;
                }
            }
            if variants.len() > 0xFFFF || index > 0xFFFF {
                return Err(generic_error("too many enum variants", self.enums[index].variants[0].pos));
            }
        }
        Ok(())
    }

    fn register_struct(&mut self, decl: &StructDecl) -> Result<()> {
        self.check_type_name(&decl.name, decl.pos)?;
        self.type_kinds
            .insert(decl.name.clone(), TypeKind::Struct(self.structs.len()));
        self.structs.push(StructInfo {
            name: decl.name.clone(),
            generics: decl.generics.clone(),
            fields: decl.fields.clone(),
        });
        Ok(())
    }

    fn register_enum(&mut self, decl: &EnumDecl) -> Result<()> {
        self.check_type_name(&decl.name, decl.pos)?;
        self.type_kinds
            .insert(decl.name.clone(), TypeKind::Enum(self.enums.len()));
        self.enums.push(EnumInfo {
            name: decl.name.clone(),
            generics: decl.generics.clone(),
            variants: decl.variants.clone(),
        });
        Ok(())
    }

    fn check_type_name(&self, name: &str, pos: Position) -> Result<()> {
        if self.type_kinds.contains_key(name) {
            return Err(ArgonError::new(
                ErrorKind::DuplicateDeclaration,
                format!("the type '{name}' is declared twice"),
            )
            .at(pos));
        }
        if Type::from_name(name).is_some() || short_name(name) == MAP_TYPE_NAME {
            return Err(generic_error(
                format!("'{name}' is the name of a built-in type and cannot be declared again"),
                pos,
            ));
        }
        Ok(())
    }

    fn generic_count(&self, kind: TypeKind) -> usize {
        match kind {
            TypeKind::Struct(index) => self.structs[index].generics.len(),
            TypeKind::Enum(index) => self.enums[index].generics.len(),
        }
    }

    pub(super) fn validate_type(&self, ty: Type, pos: Position) -> Result<()> {
        if let Some((key, value)) = ty.map_parts() {
            if !matches!(
                key,
                Type::Int | Type::Float | Type::String | Type::Bool | Type::Any | Type::Param(_)
            ) {
                return Err(ArgonError::new(
                    ErrorKind::InvalidMapping,
                    format!("unsupported map key type {key}: keys are Int, Float, String or Bool (or Any)"),
                )
                .at(pos));
            }
            return self.validate_type(value, pos);
        }
        let Type::Named(index) = ty else {
            return Ok(());
        };
        let Some(entry) = generic_types::lookup(index) else {
            return Ok(());
        };
        if ty.generic_array_element().is_some() {
            return Ok(());
        }
        let Some(kind) = self.type_kinds.get(&entry.name).copied() else {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                format!("unknown type '{}'; expected Int, Float, String, Bool, Any or a declared struct or enum", entry.name),
            )
            .at(pos));
        };
        let expected = self.generic_count(kind);
        if entry.args.len() != expected {
            return Err(generic_error(
                format!(
                    "expected {expected} generic argument{}, found {} for {}",
                    if expected == 1 { "" } else { "s" },
                    entry.args.len(),
                    entry.name
                ),
                pos,
            ));
        }
        for arg in &entry.args {
            self.validate_type(*arg, pos)?;
        }
        Ok(())
    }

    pub(super) fn check_function_generics(&self, generics: &[GenericParam]) -> Result<()> {
        check_generics(generics)
    }

    pub(super) fn is_enum_name(&self, name: &str) -> Option<usize> {
        match self.type_kinds.get(name) {
            Some(TypeKind::Enum(index)) => Some(*index),
            _ => None,
        }
    }

    pub(in crate::compiler) fn enum_target(&self, target: &Expr) -> Option<usize> {
        let Expr::Variable { name, .. } = target else {
            return None;
        };
        if !matches!(self.probe(name), Resolved::Missing) {
            return None;
        }
        self.is_enum_name(name)
    }

    fn unify(
        &self,
        param: Type,
        actual: Type,
        bindings: &mut [Option<Type>],
        generics: &[GenericParam],
        pos: Position,
    ) -> Result<()> {
        match param {
            Type::Param(index) => {
                let slot = index as usize;
                let name = generics.get(slot).map_or("T", |g| g.name.as_str());
                match bindings.get(slot).copied().flatten() {
                    None => bindings[slot] = Some(actual),
                    Some(Type::Any) => bindings[slot] = Some(actual),
                    Some(previous) => {
                        if actual != Type::Any && !same_or_compatible(previous, actual) {
                            return Err(generic_error(
                                format!("conflicting types for the generic parameter {name}: {previous} and {actual}"),
                                pos,
                            ));
                        }
                    }
                }
                Ok(())
            }
            Type::Named(expected) if param.generic_array_element().is_some() => {
                let element = param.generic_array_element().unwrap_or(Type::Any);
                let found = match actual {
                    Type::ArrayOf(base) => Some(base.to_type()),
                    Type::Array | Type::Any => Some(Type::Any),
                    other => other.generic_array_element(),
                };
                match found {
                    Some(found) => self.unify(element, found, bindings, generics, pos),
                    None => {
                        let _ = expected;
                        Ok(())
                    }
                }
            }
            Type::Named(expected) => {
                let (Type::Named(found), Some(e)) = (actual, generic_types::lookup(expected)) else {
                    return Ok(());
                };
                let Some(a) = generic_types::lookup(found) else {
                    return Ok(());
                };
                if e.name == a.name && e.args.len() == a.args.len() {
                    for (x, y) in e.args.iter().zip(&a.args) {
                        self.unify(*x, *y, bindings, generics, pos)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_generics(
        &self,
        generics: &[GenericParam],
        param_types: &[Option<Type>],
        actuals: &[Type],
        arg_positions: &[Position],
        explicit: &[Type],
        name: &str,
        pos: Position,
    ) -> Result<Vec<Type>> {
        let mut bindings: Vec<Option<Type>> = vec![None; generics.len()];
        if !explicit.is_empty() {
            for (slot, ty) in explicit.iter().enumerate() {
                self.validate_type(*ty, pos)?;
                bindings[slot] = Some(*ty);
            }
        }
        for (index, actual) in actuals.iter().enumerate() {
            if let Some(Some(param)) = param_types.get(index) {
                let at = arg_positions.get(index).copied().unwrap_or(pos);
                if explicit.is_empty() {
                    self.unify(*param, *actual, &mut bindings, generics, at)?;
                }
            }
        }
        let mut resolved = Vec::with_capacity(generics.len());
        for (slot, binding) in bindings.into_iter().enumerate() {
            match binding {
                Some(ty) => resolved.push(ty),
                None => {
                    return Err(generic_error(
                        format!(
                            "cannot infer the generic parameter {} of '{name}': no argument mentions it; write the type arguments explicitly, e.g. '{name} of Int(...)'",
                            generics[slot].name
                        ),
                        pos,
                    ))
                }
            }
        }
        Ok(resolved)
    }

    pub(super) fn compile_generic_call(
        &mut self,
        name: &str,
        type_args: &[Type],
        args: &[Expr],
        name_pos: Position,
        pos: Position,
    ) -> Result<Type> {
        match self.probe(name) {
            Resolved::Function(index) => self.compile_direct_call(index, args, name_pos, pos, type_args),
            Resolved::Missing => match self.type_kinds.get(name).copied() {
                Some(TypeKind::Struct(index)) => {
                    self.compile_construct(index, type_args, args, name_pos, pos)
                }
                Some(TypeKind::Enum(_)) => Err(generic_error(
                    format!("'{name}' is an enum: build a value with '{name} of Types.Variant(...)'"),
                    name_pos,
                )),
                None => Err(ArgonError::new(
                    ErrorKind::UndefinedFunction,
                    format!("undefined function '{name}'"),
                )
                .at(name_pos)),
            },
            _ => Err(generic_error(
                format!("'{name}' is a variable, not a generic function or struct"),
                name_pos,
            )),
        }
    }

    pub(super) fn compile_construct(
        &mut self,
        index: usize,
        explicit: &[Type],
        args: &[Expr],
        name_pos: Position,
        pos: Position,
    ) -> Result<Type> {
        let (name, generics, fields) = {
            let info = &self.structs[index];
            (info.name.clone(), info.generics.clone(), info.fields.clone())
        };
        if !explicit.is_empty() && explicit.len() != generics.len() {
            return Err(generic_error(
                format!(
                    "expected {} generic argument{}, found {} for {name}",
                    generics.len(),
                    if generics.len() == 1 { "" } else { "s" },
                    explicit.len()
                ),
                name_pos,
            ));
        }
        for ty in explicit {
            self.validate_type(*ty, name_pos)?;
        }
        if args.len() != fields.len() {
            return Err(ArgonError::new(
                ErrorKind::InvalidCall,
                format!(
                    "struct {name} has {} field{} but {} value{} given",
                    fields.len(),
                    if fields.len() == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { " was" } else { "s were" }
                ),
            )
            .at(pos));
        }
        let mut bindings: Vec<Option<Type>> = vec![None; generics.len()];
        for (slot, ty) in explicit.iter().enumerate() {
            bindings[slot] = Some(*ty);
        }
        for (arg, field) in args.iter().zip(&fields) {
            let known: Vec<Type> = bindings.iter().map(|b| b.unwrap_or(Type::Param(255))).collect();
            let expected_now = subst(field.ty, &known);
            let hint = (!mentions_param(expected_now) && expected_now != Type::Any).then_some(expected_now);
            let actual = self.compile_expr_hint(arg, hint)?;
            self.check_value_against(
                field.ty,
                actual,
                &mut bindings,
                &generics,
                arg.position(),
                &format!("field '{}' of {name}", field.name),
                explicit.is_empty(),
            )?;
        }
        let type_args: Vec<Type> = bindings.iter().map(|b| b.unwrap_or(Type::Any)).collect();
        self.chunk.emit(Instruction::NewStruct(index as u32), pos);
        Ok(generic_types::intern(&name, &type_args))
    }

    fn check_value_against(
        &mut self,
        declared: Type,
        actual: Type,
        bindings: &mut [Option<Type>],
        generics: &[GenericParam],
        pos: Position,
        what: &str,
        infer: bool,
    ) -> Result<()> {
        if infer && mentions_param(declared) {
            self.unify(declared, actual, bindings, generics, pos)?;
        }
        let known: Vec<Type> = bindings.iter().map(|b| b.unwrap_or(Type::Any)).collect();
        let expected = subst(declared, &known);
        match assignability(expected, actual) {
            Assign::Direct => Ok(()),
            Assign::Checked => {
                if is_scalar(expected) {
                    self.chunk.emit(Instruction::AssertType(expected), pos);
                } else if expected.is_map() {
                    self.emit_map_check(expected, pos);
                }
                Ok(())
            }
            Assign::Invalid => Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("{what} expects a value of type {expected}, found {actual}"),
            )
            .at(pos)),
        }
    }

    fn struct_field_type(&self, struct_type: Type, name: &str, pos: Position) -> Result<Option<Type>> {
        let Type::Named(index) = struct_type else {
            return Ok(None);
        };
        let Some(entry) = generic_types::lookup(index) else {
            return Ok(None);
        };
        match self.type_kinds.get(&entry.name) {
            Some(TypeKind::Struct(def)) => {
                let info = &self.structs[*def];
                match info.fields.iter().find(|field| field.name == name) {
                    Some(field) => Ok(Some(subst(field.ty, &entry.args))),
                    None => Err(ArgonError::new(
                        ErrorKind::InvalidOperation,
                        format!("struct {} has no field '{name}'", info.name),
                    )
                    .at(pos)),
                }
            }
            _ => Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("{} is an enum and has no field '{name}'", entry.name),
            )
            .at(pos)),
        }
    }

    pub(in crate::compiler) fn name_constant(&mut self, name: &str, pos: Position) -> Result<u32> {
        self.constants
            .add(Constant::Str(name.to_string()))
            .map_err(|e| e.at(pos))
    }

    pub(in crate::compiler) fn compile_field_read(
        &mut self,
        target_type: Type,
        name: &str,
        pos: Position,
    ) -> Result<Type> {
        let field_type = self.struct_field_type(target_type, name, pos)?;
        let index = self.name_constant(name, pos)?;
        self.chunk.emit(Instruction::GetField(index), pos);
        Ok(field_type.unwrap_or(Type::Any))
    }

    pub(super) fn compile_field_assign(
        &mut self,
        target: &Expr,
        name: &str,
        value: &Expr,
        pos: Position,
    ) -> Result<()> {
        let target_type = self.compile_expr(target)?;
        if target_type.is_map() {
            return Err(ArgonError::new(
                ErrorKind::InvalidMapping,
                format!("{target_type} has no field '{name}'; a key is assigned with [\"{name}\"] = value"),
            )
            .at(pos));
        }
        if !matches!(target_type, Type::Named(_) | Type::Any) {
            return Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("cannot assign the field '{name}' of a value of type {target_type}: expected a struct"),
            )
            .at(pos));
        }
        let field_type = self.struct_field_type(target_type, name, pos)?;
        let hint = field_type.filter(|ty| *ty != Type::Any);
        let actual = self.compile_expr_hint(value, hint)?;
        if let Some(expected) = field_type {
            match assignability(expected, actual) {
                Assign::Direct => {}
                Assign::Checked => {
                    if is_scalar(expected) {
                        self.chunk.emit(Instruction::AssertType(expected), value.position());
                    } else if expected.is_map() {
                        self.emit_map_check(expected, value.position());
                    }
                }
                Assign::Invalid => {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("cannot assign a value of type {actual} to the field '{name}' of type {expected}"),
                    )
                    .at(value.position()))
                }
            }
        }
        let index = self.name_constant(name, pos)?;
        self.chunk.emit(Instruction::SetField(index), pos);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::compiler) fn compile_variant(
        &mut self,
        index: usize,
        variant_name: &str,
        explicit: &[Type],
        args: Option<&[Expr]>,
        hint: Option<Type>,
        name_pos: Position,
        pos: Position,
    ) -> Result<Type> {
        let (name, generics, variants) = {
            let info = &self.enums[index];
            (info.name.clone(), info.generics.clone(), info.variants.clone())
        };
        let Some(variant_index) = variants.iter().position(|v| v.name == variant_name) else {
            return Err(generic_error(
                format!("enum {name} has no variant '{variant_name}'"),
                pos,
            ));
        };
        let payload = variants[variant_index].payload.clone();
        let given = args.map_or(0, |a| a.len());
        if given != payload.len() {
            return Err(generic_error(
                format!(
                    "the variant {name}.{variant_name} takes {} value{}, found {given}",
                    payload.len(),
                    if payload.len() == 1 { "" } else { "s" }
                ),
                pos,
            ));
        }
        if !explicit.is_empty() && explicit.len() != generics.len() {
            return Err(generic_error(
                format!(
                    "expected {} generic argument{}, found {} for {name}",
                    generics.len(),
                    if generics.len() == 1 { "" } else { "s" },
                    explicit.len()
                ),
                name_pos,
            ));
        }
        for ty in explicit {
            self.validate_type(*ty, name_pos)?;
        }
        let mut bindings: Vec<Option<Type>> = vec![None; generics.len()];
        for (slot, ty) in explicit.iter().enumerate() {
            bindings[slot] = Some(*ty);
        }
        if explicit.is_empty() {
            if let Some(Type::Named(wanted)) = hint {
                if let Some(entry) = generic_types::lookup(wanted) {
                    if entry.name == name && entry.args.len() == generics.len() {
                        for (slot, ty) in entry.args.iter().enumerate() {
                            if *ty != Type::Any {
                                bindings[slot] = Some(*ty);
                            }
                        }
                    }
                }
            }
        }
        for (arg, declared) in args.unwrap_or(&[]).iter().zip(&payload) {
            let known: Vec<Type> = bindings.iter().map(|b| b.unwrap_or(Type::Param(255))).collect();
            let expected_now = subst(*declared, &known);
            let element_hint = (!mentions_param(expected_now) && expected_now != Type::Any).then_some(expected_now);
            let actual = self.compile_expr_hint(arg, element_hint)?;
            self.check_value_against(
                *declared,
                actual,
                &mut bindings,
                &generics,
                arg.position(),
                &format!("the variant {name}.{variant_name}"),
                explicit.is_empty(),
            )?;
        }
        let type_args: Vec<Type> = bindings.iter().map(|b| b.unwrap_or(Type::Any)).collect();
        let pack = ((index as u32) << 16) | variant_index as u32;
        self.chunk.emit(Instruction::NewVariant(pack), pos);
        Ok(generic_types::intern(&name, &type_args))
    }

    pub(super) fn variant_info(
        &self,
        enum_name: &str,
        variant: &str,
        pos: Position,
    ) -> Result<(usize, usize, Vec<Type>)> {
        let Some(index) = self.is_enum_name(enum_name) else {
            return Err(generic_error(format!("'{enum_name}' is not an enum"), pos));
        };
        let info = &self.enums[index];
        match info.variants.iter().position(|v| v.name == variant) {
            Some(variant_index) => Ok((index, variant_index, info.variants[variant_index].payload.clone())),
            None => Err(generic_error(
                format!("enum {enum_name} has no variant '{variant}'"),
                pos,
            )),
        }
    }

    pub(super) fn enum_variant_count(&self, index: usize) -> usize {
        self.enums[index].variants.len()
    }

    pub(super) fn enum_variant_name(&self, index: usize, variant: usize) -> String {
        self.enums[index].variants[variant].name.clone()
    }

    pub(super) fn enum_name_of(&self, index: usize) -> String {
        self.enums[index].name.clone()
    }
}

fn check_generics(generics: &[GenericParam]) -> Result<()> {
    for param in generics {
        if let Some(constraint) = &param.constraint {
            return Err(generic_error(
                format!(
                    "unsupported generic constraint '{}: {constraint}': Argon has no traits or interfaces yet, so a generic parameter cannot be constrained",
                    param.name
                ),
                param.pos,
            ));
        }
    }
    Ok(())
}

fn same_or_compatible(a: Type, b: Type) -> bool {
    match (a, b) {
        (Type::Named(x), Type::Named(y)) => named_assignable(x, y),
        _ => a == b,
    }
}
