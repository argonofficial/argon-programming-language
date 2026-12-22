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

use super::maps;
use super::operations::values_equal;
use super::value::{ArrayData, ArrayRef, Value};
use crate::ast::BaseType;
use crate::errors::{ArgonError, ErrorKind, Result};
use std::cell::{Ref, RefMut};
use std::cmp::Ordering;
use std::rc::Rc;

fn as_array<'a>(value: &'a Value, action: &str) -> Result<&'a ArrayRef> {
    match value {
        Value::Array(array) => Ok(array),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot {action} a value of type {}: expected an array",
                other.type_of()
            ),
        )),
    }
}

fn busy() -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidOperation,
        "array is in use by another operation and cannot be accessed right now",
    )
}

fn read(array: &ArrayRef) -> Result<Ref<'_, ArrayData>> {
    array.try_borrow().map_err(|_| busy())
}

fn write(array: &ArrayRef) -> Result<RefMut<'_, ArrayData>> {
    array.try_borrow_mut().map_err(|_| busy())
}

fn check_element(elem: Option<BaseType>, value: &Value) -> Result<()> {
    match elem {
        Some(base) if value.type_of() != base.to_type() => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot store a value of type {} in a {}[] array",
                value.type_of(),
                base.to_type()
            ),
        )),
        _ => Ok(()),
    }
}

fn index_value(value: &Value) -> Result<i64> {
    match value {
        Value::Int(n) => Ok(*n),
        other => Err(ArgonError::new(
            ErrorKind::InvalidIndex,
            format!("array index must be an Int, found {}", other.type_of()),
        )),
    }
}

fn resolve(n: i64, len: usize, allow_end: bool, what: &str) -> Result<usize> {
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let real = if n < 0 { n + len_i } else { n };
    let limit = if allow_end { len_i } else { len_i - 1 };
    if real < 0 || real > limit {
        return Err(out_of_bounds(n, len, what));
    }
    Ok(usize::try_from(real).unwrap_or(usize::MAX))
}

fn out_of_bounds(index: i64, len: usize, what: &str) -> ArgonError {
    let message = if len == 0 {
        format!("index {index} is out of bounds: the {what} is empty")
    } else {
        let noun = if what == "array" { "an array" } else { "a string" };
        format!("index {index} is out of bounds for {noun} of length {len}")
    };
    ArgonError::new(ErrorKind::IndexOutOfBounds, message)
}

pub fn resolve_range(start: i64, end: Option<i64>, len: usize, what: &str) -> Result<(usize, usize)> {
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let normalize = |n: i64| if n < 0 { n + len_i } else { n };
    let from = normalize(start);
    let to = end.map_or(len_i, normalize);
    if from < 0 || to > len_i || from > to {
        let noun = if what == "array" { "an array" } else { "a string" };
        return Err(ArgonError::new(
            ErrorKind::IndexOutOfBounds,
            format!(
                "range {start}..{} is out of bounds for {noun} of length {len}",
                end.unwrap_or(len_i)
            ),
        ));
    }
    Ok((
        usize::try_from(from).unwrap_or(0),
        usize::try_from(to).unwrap_or(0),
    ))
}

pub fn build(items: Vec<Value>, elem: Option<BaseType>) -> Result<Value> {
    for item in &items {
        check_element(elem, item)?;
    }
    Ok(Value::Array(ArrayData::new_ref(elem, items)))
}

pub fn get(target: &Value, index: &Value) -> Result<Value> {
    if let Value::Map(map) = target {
        return maps::get(map, index);
    }
    if let Value::Str(text) = target {
        let n = index_value(index)?;
        let len = text.chars().count();
        let at = resolve(n, len, false, "string")?;
        let found = text.chars().nth(at).ok_or_else(|| out_of_bounds(n, len, "string"))?;
        return Ok(Value::Str(Rc::from(found.to_string())));
    }
    let array = as_array(target, "index")?;
    let n = index_value(index)?;
    let data = read(array)?;
    let at = resolve(n, data.items.len(), false, "array")?;
    data.items
        .get(at)
        .cloned()
        .ok_or_else(|| out_of_bounds(n, data.items.len(), "array"))
}

pub fn set(array: &Value, index: &Value, value: Value) -> Result<()> {
    if let Value::Map(map) = array {
        return maps::set(map, index, value);
    }
    if let Value::Str(_) = array {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            "cannot assign to an element of a String: strings are immutable",
        ));
    }
    let array = as_array(array, "assign to an element of")?;
    let n = index_value(index)?;
    let mut data = write(array)?;
    check_element(data.elem, &value)?;
    let at = resolve(n, data.items.len(), false, "array")?;
    let old = match data.items.get_mut(at) {
        Some(slot) => std::mem::replace(slot, value),
        None => return Err(out_of_bounds(n, data.items.len(), "array")),
    };
    drop(data);
    drop(old);
    Ok(())
}

pub fn push(array: &Value, value: Value) -> Result<()> {
    let array = as_array(array, "call 'push' on")?;
    let mut data = write(array)?;
    check_element(data.elem, &value)?;
    data.items.push(value);
    Ok(())
}

pub fn pop(array: &Value) -> Result<Value> {
    let array = as_array(array, "call 'pop' on")?;
    let popped = write(array)?.items.pop();
    Ok(popped.unwrap_or(Value::Null))
}

pub fn length(value: &Value) -> Result<Value> {
    let len = match value {
        Value::Str(text) => text.chars().count(),
        Value::Array(array) => read(array)?.items.len(),
        Value::Map(map) => maps::length(map)?,
        other => {
            return Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!(
                    "cannot read 'length' of a value of type {}: expected an array or a String",
                    other.type_of()
                ),
            ))
        }
    };
    Ok(Value::Int(i64::try_from(len).unwrap_or(i64::MAX)))
}

pub fn remove(array: &Value, index: &Value) -> Result<Value> {
    if let Value::Map(map) = array {
        return maps::remove(map, index).map(Value::Bool);
    }
    let array = as_array(array, "call 'remove' on")?;
    let n = index_value(index)?;
    let mut data = write(array)?;
    let at = resolve(n, data.items.len(), false, "array")?;
    Ok(data.items.remove(at))
}

pub fn clear(array: &Value) -> Result<()> {
    if let Value::Map(map) = array {
        return maps::clear(map);
    }
    let array = as_array(array, "call 'clear' on")?;
    let old = std::mem::take(&mut write(array)?.items);
    drop(old);
    Ok(())
}

pub fn contains(array: &Value, value: &Value) -> Result<bool> {
    if let Value::Map(map) = array {
        return maps::contains(map, value);
    }
    let array = as_array(array, "call 'contains' on")?;
    let data = read(array)?;
    Ok(data.items.iter().any(|item| values_equal(item, value)))
}

pub fn concat(left: &Value, right: &Value) -> Result<Value> {
    let left = as_array(left, "concatenate")?;
    let right = as_array(right, "concatenate")?;
    let (a, b) = (read(left)?, read(right)?);
    if let (Some(x), Some(y)) = (a.elem, b.elem) {
        if x != y {
            return Err(ArgonError::invalid_operands(
                "+",
                crate::ast::Type::ArrayOf(x),
                crate::ast::Type::ArrayOf(y),
            ));
        }
    }
    let elem = a.elem.or(b.elem);
    let mut items = Vec::with_capacity(a.items.len() + b.items.len());
    for item in a.items.iter().chain(b.items.iter()) {
        check_element(elem, item)?;
        items.push(item.clone());
    }
    Ok(Value::Array(ArrayData::new_ref(elem, items)))
}

pub fn insert(array: &Value, index: &Value, value: Value) -> Result<()> {
    let array = as_array(array, "call 'insert' on")?;
    let n = index_value(index)?;
    let mut data = write(array)?;
    check_element(data.elem, &value)?;
    let at = resolve(n, data.items.len(), true, "array")?;
    data.items.insert(at, value);
    Ok(())
}

pub fn index_of(array: &Value, value: &Value) -> Result<i64> {
    let array = as_array(array, "call 'indexOf' on")?;
    let data = read(array)?;
    Ok(data
        .items
        .iter()
        .position(|item| values_equal(item, value))
        .map_or(-1, |at| i64::try_from(at).unwrap_or(i64::MAX)))
}

pub fn is_empty(array: &Value) -> Result<bool> {
    let array = as_array(array, "call 'isEmpty' on")?;
    Ok(read(array)?.items.is_empty())
}

pub fn first(array: &Value) -> Result<Value> {
    let array = as_array(array, "call 'first' on")?;
    Ok(read(array)?.items.first().cloned().unwrap_or(Value::Null))
}

pub fn last(array: &Value) -> Result<Value> {
    let array = as_array(array, "call 'last' on")?;
    Ok(read(array)?.items.last().cloned().unwrap_or(Value::Null))
}

pub fn reverse(array: &Value) -> Result<()> {
    let array = as_array(array, "call 'reverse' on")?;
    write(array)?.items.reverse();
    Ok(())
}

fn as_f64(value: &Value) -> f64 {
    match value {
        Value::Int(n) => *n as f64,
        Value::Float(n) => *n,
        _ => 0.0,
    }
}

pub fn sort(array: &Value) -> Result<()> {
    let array = as_array(array, "call 'sort' on")?;
    let mut data = write(array)?;
    let all_int = data.items.iter().all(|v| matches!(v, Value::Int(_)));
    let all_numeric = data
        .items
        .iter()
        .all(|v| matches!(v, Value::Int(_) | Value::Float(_)));
    let all_text = data.items.iter().all(|v| matches!(v, Value::Str(_)));
    if all_int {
        data.items.sort_by(|a, b| match (a, b) {
            (Value::Int(x), Value::Int(y)) => x.cmp(y),
            _ => Ordering::Equal,
        });
    } else if all_numeric {
        data.items.sort_by(|a, b| as_f64(a).total_cmp(&as_f64(b)));
    } else if all_text {
        data.items.sort_by(|a, b| match (a, b) {
            (Value::Str(x), Value::Str(y)) => x.cmp(y),
            _ => Ordering::Equal,
        });
    } else {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            "cannot sort an array whose elements are not all numbers or all Strings",
        ));
    }
    Ok(())
}

pub fn join(array: &Value, separator: &str) -> Result<Value> {
    let array = as_array(array, "call 'join' on")?;
    let data = read(array)?;
    let text = data
        .items
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(separator);
    Ok(Value::Str(Rc::from(text)))
}

pub fn slice(array: &Value, start: i64, end: Option<i64>) -> Result<Value> {
    let array = as_array(array, "call 'slice' on")?;
    let data = read(array)?;
    let (from, to) = resolve_range(start, end, data.items.len(), "array")?;
    Ok(Value::Array(ArrayData::new_ref(
        data.elem,
        data.items[from..to].to_vec(),
    )))
}
