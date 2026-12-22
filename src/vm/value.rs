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

use super::maps::MapRef;
use crate::errors::ArgonError;
use crate::ast::{BaseType, Type};
use crate::compiler::Constant;
use crate::numeric::Num;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

pub struct ArrayData {
    pub elem: Option<BaseType>,
    pub items: Vec<Value>,
}

pub type ArrayRef = Rc<RefCell<ArrayData>>;

pub type CellRef = Rc<RefCell<Option<Value>>>;

pub struct Closure {
    pub id: usize,
    pub name: Option<Rc<str>>,
    pub captured: Vec<Value>,
}

pub type FunctionRef = Rc<Closure>;

impl Closure {
    pub fn with_captured(id: usize, name: Option<&str>, captured: Vec<Value>) -> FunctionRef {
        Rc::new(Closure {
            id,
            name: name.map(Rc::from),
            captured,
        })
    }

    pub fn new_ref(id: usize, name: Option<&str>) -> FunctionRef {
        Rc::new(Closure {
            id,
            name: name.map(Rc::from),
            captured: Vec::new(),
        })
    }
}

impl ArrayData {
    pub fn new_ref(elem: Option<BaseType>, items: Vec<Value>) -> ArrayRef {
        let array = Rc::new(RefCell::new(ArrayData { elem, items }));
        if elem.is_none() {
            super::gc::track_array(&array);
        }
        array
    }
}

impl Drop for ArrayData {
    fn drop(&mut self) {
        dismantle(std::mem::take(&mut self.items));
    }
}

pub(super) fn dismantle(mut pending: Vec<Value>) {
    while let Some(value) = pending.pop() {
        match value {
            Value::Array(rc) => {
                if let Ok(cell) = Rc::try_unwrap(rc) {
                    let mut data = cell.into_inner();
                    pending.append(&mut data.items);
                }
            }
            Value::Map(rc) => {
                if let Ok(cell) = Rc::try_unwrap(rc) {
                    let mut data = cell.into_inner();
                    data.drain_values(&mut pending);
                }
            }
            Value::Struct(rc) => {
                if let Some(mut data) = Rc::into_inner(rc) {
                    pending.append(data.fields.get_mut());
                }
            }
            Value::Enum(rc) => {
                if let Some(mut data) = Rc::into_inner(rc) {
                    pending.append(&mut data.payload);
                }
            }
            Value::Function(rc) => {
                if let Some(mut closure) = Rc::into_inner(rc) {
                    pending.append(&mut closure.captured);
                }
            }
            Value::Cell(rc) => {
                if let Some(cell) = Rc::into_inner(rc) {
                    pending.extend(cell.into_inner());
                }
            }
            _ => {}
        }
    }
}

impl Drop for Closure {
    fn drop(&mut self) {
        dismantle(std::mem::take(&mut self.captured));
    }
}

/// Only values that can own other values need the work list; plain ones are freed directly.
fn can_nest(value: &Value) -> bool {
    !matches!(
        value,
        Value::Null | Value::Int(_) | Value::Float(_) | Value::Num(_) | Value::Bool(_) | Value::Str(_)
    )
}

impl Drop for StructData {
    fn drop(&mut self) {
        if self.fields.get_mut().iter().any(can_nest) {
            dismantle(std::mem::take(self.fields.get_mut()));
        }
    }
}

impl Drop for EnumData {
    fn drop(&mut self) {
        if self.payload.iter().any(can_nest) {
            dismantle(std::mem::take(&mut self.payload));
        }
    }
}

#[derive(Clone)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Num(Rc<Num>),
    Bool(bool),
    Str(Rc<str>),
    Array(ArrayRef),
    Map(MapRef),
    Function(FunctionRef),
    Error(Rc<ArgonError>),
    Struct(Rc<StructData>),
    Enum(Rc<EnumData>),
    Cell(CellRef),
    Task(crate::tasks::TaskRef),
}

#[derive(Debug)]
pub struct StructData {
    pub def: u32,
    pub name: Rc<str>,
    pub names: Rc<Vec<String>>,
    pub fields: RefCell<Vec<Value>>,
}

impl StructData {
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|candidate| candidate == name)
    }
}

#[derive(Debug)]
pub struct EnumData {
    pub def: u32,
    pub variant: u32,
    pub name: Rc<str>,
    pub variant_name: Rc<str>,
    pub payload: Vec<Value>,
}

impl Value {
    pub fn num(num: Num) -> Value {
        Value::Num(Rc::new(num))
    }

    pub fn from_literal_number(kind: crate::numeric::NumKind, text: &str) -> Value {
        Value::num(Num::parse(kind, text).unwrap_or_else(|_| Num::from_int(kind, 0)))
    }

    pub fn type_of(&self) -> Type {
        match self {
            Value::Null => Type::Null,
            Value::Int(_) => Type::Int,
            Value::Float(_) => Type::Float,
            Value::Num(num) => num.to_type(),
            Value::Bool(_) => Type::Bool,
            Value::Str(_) => Type::String,
            Value::Function(_) => Type::Function,
            Value::Task(_) => Type::Task,
            Value::Error(_) => Type::Error,
            Value::Cell(_) => Type::Null,
            Value::Struct(data) => crate::ast::generic_types::intern(&data.name, &[]),
            Value::Enum(data) => crate::ast::generic_types::intern(&data.name, &[]),
            Value::Array(array) => match array.try_borrow().map(|data| data.elem) {
                Ok(Some(base)) => Type::ArrayOf(base),
                _ => Type::Array,
            },
            Value::Map(map) => match map.try_borrow() {
                Ok(data) => Type::map_of(data.key_type, data.value_type),
                Err(_) => Type::map_of(Type::Any, Type::Any),
            },
        }
    }
}

impl From<&Constant> for Value {
    fn from(constant: &Constant) -> Self {
        match constant {
            Constant::Int(n) => Value::Int(*n),
            Constant::Float(n) => Value::Float(*n),
            Constant::Bool(b) => Value::Bool(*b),
            Constant::Str(s) => Value::Str(Rc::from(s.as_str())),
            Constant::Num(kind, text) => Value::from_literal_number(*kind, text),
        }
    }
}

const MAX_DISPLAY_DEPTH: usize = 64;

fn write_quoted(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in text.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            '\r' => f.write_str("\\r")?,
            other => write!(f, "{other}")?,
        }
    }
    f.write_str("\"")
}

fn write_value(
    f: &mut fmt::Formatter<'_>,
    value: &Value,
    nested: bool,
    active: &mut Vec<*const RefCell<ArrayData>>,
) -> fmt::Result {
    match value {
        Value::Null => f.write_str("null"),
        Value::Int(n) => write!(f, "{n}"),
        Value::Float(n) => write!(f, "{n:?}"),
        Value::Num(num) => write!(f, "{num}"),
        Value::Bool(b) => write!(f, "{b}"),
        Value::Str(s) if nested => write_quoted(f, s),
        Value::Str(s) => f.write_str(s),
        Value::Error(error) => write!(f, "{}: {}", error.type_name(), error.message),
        Value::Cell(_) => f.write_str("<cell>"),
        Value::Struct(data) => {
            let id = Rc::as_ptr(data) as *const RefCell<ArrayData>;
            if active.contains(&id) || active.len() >= MAX_DISPLAY_DEPTH {
                return write!(f, "{}(...)", crate::errors::short_name(&data.name));
            }
            let Ok(fields) = data.fields.try_borrow() else {
                return write!(f, "{}(...)", crate::errors::short_name(&data.name));
            };
            active.push(id);
            write!(f, "{}(", crate::errors::short_name(&data.name))?;
            for (index, (name, field)) in data.names.iter().zip(fields.iter()).enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{name}: ")?;
                write_value(f, field, true, active)?;
            }
            f.write_str(")")?;
            active.pop();
            Ok(())
        }
        Value::Enum(data) => {
            write!(f, "{}.{}", crate::errors::short_name(&data.name), data.variant_name)?;
            if !data.payload.is_empty() {
                let id = Rc::as_ptr(data) as *const RefCell<ArrayData>;
                if active.contains(&id) || active.len() >= MAX_DISPLAY_DEPTH {
                    return f.write_str("(...)");
                }
                active.push(id);
                f.write_str("(")?;
                for (index, item) in data.payload.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write_value(f, item, true, active)?;
                }
                f.write_str(")")?;
                active.pop();
            }
            Ok(())
        }
        Value::Task(task) => write!(f, "<task {}>", crate::errors::short_name(task.label())),
        Value::Function(function) => match &function.name {
            Some(name) => write!(f, "<fn {}>", crate::errors::short_name(name)),
            None => f.write_str("<fn>"),
        },
        Value::Array(array) => {
            let id = Rc::as_ptr(array);
            if active.contains(&id) || active.len() >= MAX_DISPLAY_DEPTH {
                return f.write_str("[...]");
            }
            let Ok(data) = array.try_borrow() else {
                return f.write_str("[...]");
            };
            active.push(id);
            f.write_str("[")?;
            for (index, item) in data.items.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write_value(f, item, true, active)?;
            }
            f.write_str("]")?;
            active.pop();
            Ok(())
        }
        Value::Map(map) => {
            let id = Rc::as_ptr(map) as *const RefCell<ArrayData>;
            if active.contains(&id) || active.len() >= MAX_DISPLAY_DEPTH {
                return f.write_str("{...}");
            }
            let Ok(data) = map.try_borrow() else {
                return f.write_str("{...}");
            };
            active.push(id);
            f.write_str("{")?;
            for (index, (key, item)) in data.entries().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write_value(f, key, true, active)?;
                f.write_str(": ")?;
                write_value(f, item, true, active)?;
            }
            f.write_str("}")?;
            active.pop();
            Ok(())
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_value(f, self, false, &mut Vec::new())
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Str(s) => write!(f, "Str({s:?})"),
            Value::Array(_) => write!(f, "Array({self})"),
            Value::Map(_) => write!(f, "Map({self})"),
            Value::Function(_) => write!(f, "Function({self})"),
            Value::Task(_) => write!(f, "Task({self})"),
            Value::Error(_) => write!(f, "Error({self})"),
            Value::Struct(_) | Value::Enum(_) => write!(f, "{self}"),
            Value::Cell(_) => f.write_str("Cell"),
            Value::Null => f.write_str("Null"),
            Value::Int(n) => write!(f, "Int({n})"),
            Value::Float(n) => write!(f, "Float({n:?})"),
            Value::Num(num) => write!(f, "{}({num})", num.kind().name()),
            Value::Bool(b) => write!(f, "Bool({b})"),
        }
    }
}
