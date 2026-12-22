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

use super::arrays;
use super::value::{dismantle, ArrayData, Value};
use crate::ast::{BaseType, Type};
use crate::builtins::MapKey;
use crate::errors::{short_name, ArgonError, ErrorKind, Result};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::rc::Rc;

pub struct MapData {
    pub key_type: Type,
    pub value_type: Type,
    slots: Vec<Option<(Value, Value)>>,
    index: HashMap<MapKey, usize>,
    version: u64,
}

pub type MapRef = Rc<RefCell<MapData>>;

impl MapData {
    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn lookup(&self, key: &MapKey) -> Option<&Value> {
        let slot = *self.index.get(key)?;
        self.slots.get(slot)?.as_ref().map(|(_, value)| value)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.slots.iter().flatten().map(|(key, value)| (key, value))
    }

    fn insert(&mut self, id: MapKey, key: Value, value: Value) -> Option<Value> {
        if let Some(&slot) = self.index.get(&id) {
            if let Some(Some((_, current))) = self.slots.get_mut(slot) {
                return Some(std::mem::replace(current, value));
            }
        }
        self.index.insert(id, self.slots.len());
        self.slots.push(Some((key, value)));
        self.version += 1;
        None
    }

    fn remove(&mut self, id: &MapKey) -> Option<(Value, Value)> {
        let slot = self.index.remove(id)?;
        let entry = self.slots.get_mut(slot)?.take();
        self.version += 1;
        if self.slots.len() > 2 * self.index.len() {
            self.compact();
        }
        entry
    }

    fn compact(&mut self) {
        if self.slots.len() == self.index.len() {
            return;
        }
        self.slots.retain(Option::is_some);
        for (slot, entry) in self.slots.iter().enumerate() {
            if let Some(id) = entry.as_ref().and_then(|(key, _)| identity(key)) {
                self.index.insert(id, slot);
            }
        }
    }

    pub(super) fn drain_values(&mut self, out: &mut Vec<Value>) {
        self.index.clear();
        out.extend(self.slots.drain(..).flatten().map(|(_, value)| value));
    }
}

impl Drop for MapData {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        self.drain_values(&mut pending);
        dismantle(pending);
    }
}

fn identity(key: &Value) -> Option<MapKey> {
    match key {
        Value::Int(n) => Some(MapKey::Int(*n)),
        Value::Float(f) => MapKey::from_float(*f),
        Value::Str(s) => Some(MapKey::Str(Rc::clone(s))),
        Value::Bool(b) => Some(MapKey::Bool(*b)),
        _ => None,
    }
}

fn busy() -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidMapping,
        "map is already being modified",
    )
}

fn read(map: &MapRef) -> Result<Ref<'_, MapData>> {
    map.try_borrow().map_err(|_| busy())
}

fn write(map: &MapRef) -> Result<RefMut<'_, MapData>> {
    map.try_borrow_mut().map_err(|_| busy())
}

fn types(map: &MapRef) -> Result<(Type, Type)> {
    read(map).map(|data| (data.key_type, data.value_type))
}

fn key_for(expected: Type, key: &Value) -> Result<MapKey> {
    if matches!(key, Value::Float(f) if f.is_nan()) {
        return Err(ArgonError::new(
            ErrorKind::InvalidMapping,
            "NaN cannot be used as a map key: it is not equal to itself",
        ));
    }
    let Some(id) = identity(key) else {
        return Err(ArgonError::new(
            ErrorKind::InvalidMapping,
            format!(
                "a value of type {} cannot be used as a map key: keys are Int, Float, String or Bool",
                key.type_of()
            ),
        ));
    };
    if !matches!(expected, Type::Any | Type::ERASED) && key.type_of() != expected {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("invalid map key: expected {expected}, found {}", key.type_of()),
        ));
    }
    Ok(id)
}

fn describe_key(key: &Value) -> String {
    match key {
        Value::Str(s) => format!("\"{s}\""),
        other => other.to_string(),
    }
}

pub(super) fn lookup_value<'a>(data: &'a MapData, key: &Value) -> Option<&'a Value> {
    data.lookup(&identity(key)?)
}

pub fn new(map_type: Type) -> Value {
    let (key_type, value_type) = map_type
        .map_parts()
        .unwrap_or((Type::ERASED, Type::ERASED));
    let map = Rc::new(RefCell::new(MapData {
        key_type,
        value_type,
        slots: Vec::new(),
        index: HashMap::new(),
        version: 0,
    }));
    if super::gc::values_may_hold_containers(value_type) {
        super::gc::track_map(&map);
    }
    Value::Map(map)
}

pub fn get(map: &MapRef, key: &Value) -> Result<Value> {
    let data = read(map)?;
    let id = key_for(data.key_type, key)?;
    data.lookup(&id).cloned().ok_or_else(|| {
        ArgonError::new(
            ErrorKind::MissingKey,
            format!("the map has no key {}", describe_key(key)),
        )
    })
}

pub fn set(map: &MapRef, key: &Value, value: Value) -> Result<()> {
    let (key_type, value_type) = types(map)?;
    let id = key_for(key_type, key)?;
    if !satisfies(&value, value_type, 0) {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot store a value of type {} in {}",
                value.type_of(),
                Type::map_of(key_type, value_type)
            ),
        ));
    }
    let replaced = write(map)?.insert(id, key.clone(), value);
    drop(replaced);
    Ok(())
}

pub fn contains(map: &MapRef, key: &Value) -> Result<bool> {
    let data = read(map)?;
    let id = key_for(data.key_type, key)?;
    Ok(data.lookup(&id).is_some())
}

pub fn remove(map: &MapRef, key: &Value) -> Result<bool> {
    let (key_type, _) = types(map)?;
    let id = key_for(key_type, key)?;
    let removed = write(map)?.remove(&id);
    Ok(removed.is_some())
}

pub fn clear(map: &MapRef) -> Result<()> {
    let mut removed = Vec::new();
    {
        let mut data = write(map)?;
        if !data.is_empty() {
            data.version += 1;
        }
        data.drain_values(&mut removed);
    }
    dismantle(removed);
    Ok(())
}

pub fn length(map: &MapRef) -> Result<usize> {
    read(map).map(|data| data.len())
}

fn element_base(ty: Type) -> Option<BaseType> {
    BaseType::from_type(ty)
}

pub fn keys(map: &MapRef) -> Result<Value> {
    let data = read(map)?;
    let items = data.entries().map(|(key, _)| key.clone()).collect();
    Ok(Value::Array(ArrayData::new_ref(element_base(data.key_type), items)))
}

pub fn values(map: &MapRef) -> Result<Value> {
    let data = read(map)?;
    let items = data.entries().map(|(_, value)| value.clone()).collect();
    Ok(Value::Array(ArrayData::new_ref(element_base(data.value_type), items)))
}

fn fits(expected: Type, actual: Type) -> bool {
    if matches!(expected, Type::Any | Type::ERASED) || expected == actual {
        return true;
    }
    if let (Some((expected_key, expected_value)), Some((key, value))) =
        (expected.map_parts(), actual.map_parts())
    {
        return fits(expected_key, key) && fits(expected_value, value);
    }
    expected == Type::Array && actual.is_array()
}

fn has_erased(ty: Type) -> bool {
    match ty.map_parts() {
        Some((key, value)) => has_erased(key) || has_erased(value),
        None => ty == Type::ERASED,
    }
}

const MAX_CHECK_DEPTH: usize = 64;

fn satisfies(value: &Value, expected: Type, depth: usize) -> bool {
    if let Some((expected_key, expected_value)) = expected.map_parts() {
        let Value::Map(map) = value else {
            return false;
        };
        let Ok((key_type, value_type)) = types(map) else {
            return false;
        };
        let keys_fit = fits(expected_key, key_type);
        let values_fit = fits(expected_value, value_type);
        if keys_fit && values_fit {
            return true;
        }
        if depth >= MAX_CHECK_DEPTH
            || !(keys_fit || has_erased(key_type))
            || !(values_fit || has_erased(value_type))
        {
            return false;
        }
        let entries: Vec<(Value, Value)> = match read(map) {
            Ok(data) => data
                .entries()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            Err(_) => return false,
        };
        let conforming = entries.iter().all(|(k, v)| {
            (keys_fit || satisfies(k, expected_key, depth + 1))
                && (values_fit || satisfies(v, expected_value, depth + 1))
        });
        if !conforming {
            return false;
        }
        let Ok(mut data) = write(map) else {
            return false;
        };
        if !keys_fit {
            data.key_type = expected_key;
        }
        if !values_fit {
            data.value_type = expected_value;
        }
        return true;
    }
    match expected {
        Type::Any | Type::Param(_) => true,
        Type::Nullable(base) => matches!(value, Value::Null) || value.type_of() == base.to_type(),
        Type::Array => matches!(value, Value::Array(_)),
        Type::Named(index) => {
            let name = crate::ast::generic_types::lookup(index).map(|entry| entry.name);
            match value {
                Value::Struct(data) => name.as_deref() == Some(&*data.name),
                Value::Enum(data) => name.as_deref() == Some(&*data.name),
                _ => false,
            }
        }
        other => value.type_of() == other,
    }
}

pub fn assert_type(value: &Value, expected: Type) -> Result<()> {
    if satisfies(value, expected, 0) {
        return Ok(());
    }
    let shown = match expected {
        Type::Named(index) if !expected.is_map() => crate::ast::generic_types::lookup(index)
            .map_or(String::new(), |entry| short_name(&entry.name).to_string()),
        other => other.to_string(),
    };
    Err(ArgonError::new(
        ErrorKind::TypeMismatch,
        format!("expected a value of type {shown}, found {}", value.type_of()),
    ))
}

pub fn iteration_start(target: &Value, has_key_variable: bool) -> Result<Value> {
    let Value::Map(map) = target else {
        return Ok(Value::Null);
    };
    if !has_key_variable {
        return Err(ArgonError::new(
            ErrorKind::InvalidMapping,
            "looping over a map needs two variables: 'for key, value in ...'",
        ));
    }
    let mut data = write(map)?;
    data.compact();
    Ok(Value::Int(data.version as i64))
}

pub fn iteration_has_next(target: &Value, position: i64, stamp: &Value) -> Result<bool> {
    let length = match target {
        Value::Map(map) => {
            let data = read(map)?;
            if !matches!(stamp, Value::Int(version) if *version == data.version as i64) {
                return Err(ArgonError::new(
                    ErrorKind::InvalidMapping,
                    "the map was changed while looping over it: keys cannot be added or removed inside the loop",
                ));
            }
            data.len() as i64
        }
        other => match arrays::length(other)? {
            Value::Int(n) => n,
            _ => 0,
        },
    };
    Ok(position < length)
}

pub fn iteration_entry(target: &Value, position: i64) -> Result<(Value, Value)> {
    match target {
        Value::Map(map) => {
            let data = read(map)?;
            let slots = &data.slots;
            usize::try_from(position)
                .ok()
                .and_then(|slot| slots.get(slot))
                .and_then(Option::as_ref)
                .cloned()
                .ok_or_else(|| {
                    ArgonError::new(ErrorKind::InvalidMapping, "map loop position is out of range")
                })
        }
        other => {
            let key = Value::Int(position);
            let element = arrays::get(other, &key)?;
            Ok((key, element))
        }
    }
}
