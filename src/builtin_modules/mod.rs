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

pub mod builtin_binary;
pub mod builtin_encoding;
pub mod builtin_gc;
pub mod builtin_io;
pub mod builtin_json;
pub mod builtin_math;
pub mod builtin_network;
pub mod builtin_numeric;
pub mod builtin_os;
pub mod builtin_path;
pub mod builtin_random;
pub mod builtin_urandom;
mod rng;
pub mod builtin_tasks;
pub mod builtin_timer;

use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result, MODULE_SEPARATOR};
use crate::vm::Value;
use std::collections::HashMap;
use std::io::Write;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Any,
    Number,
    AnyNumber,
    Int,
    Integer,
    Text,
    Bool,
    Array,
}

impl ArgKind {
    fn expected(self) -> &'static str {
        match self {
            ArgKind::Any => "any value",
            ArgKind::Number => "a number",
            ArgKind::AnyNumber => "a number (Int, Float or a long number)",
            ArgKind::Int => "an Int",
            ArgKind::Integer => "an Int or a LongInt",
            ArgKind::Text => "a String",
            ArgKind::Bool => "a Bool",
            ArgKind::Array => "an array",
        }
    }

    fn accepts_value(self, value: &Value) -> bool {
        match self {
            ArgKind::Any => true,
            ArgKind::Number => matches!(value, Value::Int(_) | Value::Float(_)),
            ArgKind::AnyNumber => matches!(value, Value::Int(_) | Value::Float(_) | Value::Num(_)),
            ArgKind::Int => matches!(value, Value::Int(_)),
            ArgKind::Integer => match value {
                Value::Int(_) => true,
                Value::Num(num) => matches!(**num, crate::numeric::Num::LongInt(_)),
                _ => false,
            },
            ArgKind::Text => matches!(value, Value::Str(_)),
            ArgKind::Bool => matches!(value, Value::Bool(_)),
            ArgKind::Array => matches!(value, Value::Array(_)),
        }
    }

    fn accepts_type(self, ty: Type) -> bool {
        let ty = ty.strip_nullable();
        if ty == Type::Any {
            return true;
        }
        match self {
            ArgKind::Any => true,
            ArgKind::Number => ty.is_numeric(),
            ArgKind::AnyNumber => ty.is_any_number(),
            ArgKind::Int => ty == Type::Int,
            ArgKind::Integer => matches!(ty, Type::Int | Type::LongInt),
            ArgKind::Text => ty == Type::String,
            ArgKind::Bool => ty == Type::Bool,
            ArgKind::Array => ty.is_array(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub name: &'static str,
    pub kind: ArgKind,
}

pub const fn param(name: &'static str, kind: ArgKind) -> Param {
    Param { name, kind }
}

#[derive(Debug, Clone, Copy)]
pub enum ResultType {
    Fixed(Type),
    SameAsFirst,
    Numeric,
    ElementOfFirst,
    FirstArg,
}

pub struct NativeContext<'a> {
    pub out: &'a mut dyn Write,
}

pub type NativeImpl = fn(&mut NativeContext<'_>, &[Value]) -> Result<Value>;

pub struct NativeFn {
    pub name: &'static str,
    pub params: &'static [Param],
    pub required: usize,
    pub result: ResultType,
    pub run: NativeImpl,
}

pub struct NativeConst {
    pub name: &'static str,
    pub value: f64,
}

pub struct BuiltinModule {
    pub name: &'static str,
    pub functions: &'static [NativeFn],
    pub constants: &'static [NativeConst],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeId(pub u32);

impl NativeId {
    pub const MAX_FUNCTIONS: usize = 256;

    fn new(module: usize, function: usize) -> NativeId {
        NativeId(((module as u32) << 8) | function as u32)
    }

    fn module(self) -> usize {
        (self.0 >> 8) as usize
    }

    fn function(self) -> usize {
        (self.0 & 0xFF) as usize
    }
}

#[derive(Clone, Copy)]
pub struct NativeRef {
    pub id: NativeId,
    pub module: &'static BuiltinModule,
    pub function: &'static NativeFn,
}

impl NativeRef {
    pub fn display_name(&self) -> String {
        format!("{}.{}", self.module.name, self.function.name)
    }
}

#[derive(Default)]
pub struct Registry {
    modules: Vec<&'static BuiltinModule>,
    by_name: HashMap<&'static str, usize>,
    by_native_name: HashMap<String, NativeRef>,
    constants: HashMap<String, f64>,
}

impl Registry {
    pub fn register(&mut self, module: &'static BuiltinModule) {
        debug_assert!(!self.by_name.contains_key(module.name), "duplicate built-in module");
        debug_assert!(module.functions.len() <= NativeId::MAX_FUNCTIONS);
        let index = self.modules.len();
        self.modules.push(module);
        self.by_name.insert(module.name, index);
        for (position, function) in module.functions.iter().enumerate() {
            self.by_native_name.insert(
                native_name(module.name, function.name),
                NativeRef {
                    id: NativeId::new(index, position),
                    module,
                    function,
                },
            );
        }
        for constant in module.constants {
            self.constants
                .insert(native_name(module.name, constant.name), constant.value);
        }
    }

    pub fn module(&self, name: &str) -> Option<&'static BuiltinModule> {
        self.by_name.get(name).map(|&index| self.modules[index])
    }

    pub fn modules(&self) -> &[&'static BuiltinModule] {
        &self.modules
    }

    pub fn function(&self, id: NativeId) -> Option<NativeRef> {
        let module = *self.modules.get(id.module())?;
        let function = module.functions.get(id.function())?;
        Some(NativeRef { id, module, function })
    }

    pub fn function_named(&self, mangled: &str) -> Option<NativeRef> {
        if !mangled.starts_with('@') {
            return None;
        }
        self.by_native_name.get(mangled).copied()
    }

    pub fn constant_named(&self, mangled: &str) -> Option<f64> {
        if !mangled.starts_with('@') {
            return None;
        }
        self.constants.get(mangled).copied()
    }
}

pub fn register_builtin_modules(registry: &mut Registry) {
    registry.register(&builtin_os::MODULE);
    registry.register(&builtin_math::MODULE);
    registry.register(&builtin_timer::MODULE);
    registry.register(&builtin_random::MODULE);
    registry.register(&builtin_gc::MODULE);
    registry.register(&builtin_io::MODULE);
    registry.register(&builtin_network::MODULE);
    registry.register(&builtin_path::MODULE);
    registry.register(&builtin_json::MODULE);
    registry.register(&builtin_encoding::MODULE);
    registry.register(&builtin_tasks::MODULE);
    registry.register(&builtin_numeric::MODULE);
    registry.register(&builtin_binary::MODULE);
    registry.register(&builtin_urandom::MODULE);
}

pub fn release_handles() {
    builtin_io::release_all();
    builtin_network::release_all();
}

pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = Registry::default();
        register_builtin_modules(&mut registry);
        registry
    })
}

pub fn native_name(module: &str, member: &str) -> String {
    format!("@{module}{MODULE_SEPARATOR}{member}")
}

pub fn is_native_name(name: &str) -> bool {
    name.starts_with('@')
}

pub fn lookup_function(name: &str) -> Option<NativeRef> {
    registry().function_named(name)
}

pub fn check_call(native: &NativeRef, args: &[Type]) -> std::result::Result<(), (Option<usize>, ArgonError)> {
    let function = native.function;
    if args.len() < function.required || args.len() > function.params.len() {
        return Err((
            None,
            ArgonError::wrong_argument_count(
                Some(function.name),
                function.required,
                function.params.len(),
                args.len(),
            ),
        ));
    }
    for (index, (ty, param)) in args.iter().zip(function.params).enumerate() {
        if !param.kind.accepts_type(*ty) {
            return Err((Some(index), type_error(native, index, param, &ty.to_string())));
        }
    }
    Ok(())
}

pub fn result_type(native: &NativeRef, args: &[Type]) -> Type {
    let arg = |index: usize| args.get(index).map_or(Type::Any, |ty| ty.strip_nullable());
    match native.function.result {
        ResultType::Fixed(ty) => ty,
        ResultType::SameAsFirst => {
            if arg(0).is_any_number() {
                arg(0)
            } else {
                Type::Any
            }
        }
        ResultType::Numeric => match (arg(0), arg(1)) {
            (Type::Int, Type::Int) => Type::Int,
            (a, b) if a.is_numeric() && b.is_numeric() => Type::Float,
            _ => Type::Any,
        },
        ResultType::ElementOfFirst => arg(0).element_type().unwrap_or(Type::Any),
        ResultType::FirstArg => arg(0),
    }
}

fn type_error(native: &NativeRef, index: usize, param: &Param, found: &str) -> ArgonError {
    ArgonError::argument_type(
        Some(&native_name(native.module.name, native.function.name)),
        index + 1,
        param.name,
        param.kind.expected(),
        found,
    )
}

pub fn call(id: NativeId, args: &[Value], context: &mut NativeContext<'_>) -> Result<Value> {
    let native = registry().function(id).ok_or_else(|| {
        ArgonError::new(
            ErrorKind::InvalidBytecode,
            format!("CALL_NATIVE refers to unknown native function {}", id.0),
        )
    })?;
    let function = native.function;
    if args.len() < function.required || args.len() > function.params.len() {
        return Err(ArgonError::wrong_argument_count(
            Some(function.name),
            function.required,
            function.params.len(),
            args.len(),
        ));
    }
    for (index, (value, param)) in args.iter().zip(function.params).enumerate() {
        if !param.kind.accepts_value(value) {
            return Err(type_error(&native, index, param, &value.type_of().to_string()));
        }
    }
    (function.run)(context, args)
}

pub(crate) fn as_f64(value: &Value) -> f64 {
    match value {
        Value::Int(n) => *n as f64,
        Value::Float(f) => *f,
        _ => f64::NAN,
    }
}

pub(crate) fn as_str(value: &Value) -> &str {
    match value {
        Value::Str(text) => text,
        _ => "",
    }
}

pub(crate) fn as_i64(value: &Value) -> i64 {
    match value {
        Value::Int(n) => *n,
        _ => 0,
    }
}

pub(crate) const fn native(
    name: &'static str,
    params: &'static [Param],
    result: ResultType,
    run: NativeImpl,
) -> NativeFn {
    NativeFn {
        name,
        params,
        required: params.len(),
        result,
        run,
    }
}

pub(crate) const fn native_with_optional(
    name: &'static str,
    params: &'static [Param],
    required: usize,
    result: ResultType,
    run: NativeImpl,
) -> NativeFn {
    NativeFn {
        name,
        params,
        required,
        result,
        run,
    }
}

pub(crate) fn bytes_value(bytes: &[u8]) -> Value {
    let items = bytes.iter().map(|&byte| Value::Int(i64::from(byte))).collect();
    Value::Array(crate::vm::ArrayData::new_ref(Some(crate::ast::BaseType::Int), items))
}

pub(crate) fn string_array(items: impl IntoIterator<Item = String>) -> Value {
    let items = items.into_iter().map(text_value).collect();
    Value::Array(crate::vm::ArrayData::new_ref(Some(crate::ast::BaseType::String), items))
}

pub(crate) fn bytes_arg(value: &Value, function: &str) -> Result<Vec<u8>> {
    let Value::Array(array) = value else {
        return Err(invalid_argument(format!("{function}: expected an array of bytes")));
    };
    let data = array
        .try_borrow()
        .map_err(|_| invalid_argument(format!("{function}: the array is in use")))?;
    data.items
        .iter()
        .enumerate()
        .map(|(index, item)| match item {
            Value::Int(n) if (0..=255).contains(n) => Ok(*n as u8),
            Value::Int(n) => Err(invalid_argument(format!(
                "{function}: element {index} is {n}, which is not a byte (0 to 255)"
            ))),
            other => Err(invalid_argument(format!(
                "{function}: element {index} must be an Int from 0 to 255, found {}",
                other.type_of()
            ))),
        })
        .collect()
}

pub(crate) fn strings_arg(value: &Value, function: &str) -> Result<Vec<String>> {
    let Value::Array(array) = value else {
        return Err(invalid_argument(format!("{function}: expected an array of Strings")));
    };
    let data = array
        .try_borrow()
        .map_err(|_| invalid_argument(format!("{function}: the array is in use")))?;
    data.items
        .iter()
        .enumerate()
        .map(|(index, item)| match item {
            Value::Str(text) => Ok(text.to_string()),
            other => Err(invalid_argument(format!(
                "{function}: element {index} must be a String, found {}",
                other.type_of()
            ))),
        })
        .collect()
}

pub(crate) fn text_value(text: impl AsRef<str>) -> Value {
    Value::Str(std::rc::Rc::from(text.as_ref()))
}

pub(crate) fn invalid_argument(message: impl Into<String>) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidArgument, message)
}
