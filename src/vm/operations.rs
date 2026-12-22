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
use super::maps;
use super::value::Value;
use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::numeric::{self, Arith, Operand};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::rc::Rc;

fn overflow(op: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::IntegerOverflow,
        format!("integer overflow in '{op}'"),
    )
}

fn division_by_zero(op: &str) -> ArgonError {
    let what = if op == "%" { "modulo" } else { "division" };
    ArgonError::new(ErrorKind::DivisionByZero, format!("{what} by zero"))
}

fn is_zero(value: &Value) -> bool {
    matches!(value, Value::Int(0)) || matches!(value, Value::Float(f) if *f == 0.0)
}

fn is_numeric(value: &Value) -> bool {
    matches!(value, Value::Int(_) | Value::Float(_))
}

pub(super) fn operand(value: &Value) -> Option<Operand<'_>> {
    match value {
        Value::Int(n) => Some(Operand::Int(*n)),
        Value::Float(f) => Some(Operand::Float(*f)),
        Value::Num(num) => Some(Operand::Num(num)),
        _ => None,
    }
}

fn involves_long_number(left: &Value, right: &Value) -> bool {
    matches!(left, Value::Num(_)) || matches!(right, Value::Num(_))
}

fn long_arithmetic(op: Arith, left: &Value, right: &Value) -> Result<Value> {
    match (operand(left), operand(right)) {
        (Some(a), Some(b)) => numeric::arithmetic(op, a, b).map(Value::num),
        _ => Err(ArgonError::invalid_operands(op.symbol(), left.type_of(), right.type_of())),
    }
}

fn numeric(
    op: &str,
    left: &Value,
    right: &Value,
    int_op: fn(i64, i64) -> Option<i64>,
    float_op: fn(f64, f64) -> f64,
) -> Result<Value> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => int_op(*a, *b).map(Value::Int).ok_or_else(|| overflow(op)),
        (Value::Int(a), Value::Float(b)) => Ok(Value::Float(float_op(*a as f64, *b))),
        (Value::Float(a), Value::Int(b)) => Ok(Value::Float(float_op(*a, *b as f64))),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(float_op(*a, *b))),
        _ => Err(ArgonError::invalid_operands(
            op,
            left.type_of(),
            right.type_of(),
        )),
    }
}

pub fn add(left: &Value, right: &Value) -> Result<Value> {
    if let (Value::Array(_), Value::Array(_)) = (left, right) {
        return arrays::concat(left, right);
    }
    if let (Value::Str(a), Value::Str(b)) = (left, right) {
        let mut joined = String::with_capacity(a.len() + b.len());
        joined.push_str(a);
        joined.push_str(b);
        return Ok(Value::Str(joined.into()));
    }
    if let (Value::Str(a), Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::Num(_)) = (left, right) {
        let tail = right.to_string();
        let mut joined = String::with_capacity(a.len() + tail.len());
        joined.push_str(a);
        joined.push_str(&tail);
        return Ok(Value::Str(joined.into()));
    }
    if involves_long_number(left, right) {
        return long_arithmetic(Arith::Add, left, right);
    }
    numeric("+", left, right, i64::checked_add, |a, b| a + b)
}

pub fn sub(left: &Value, right: &Value) -> Result<Value> {
    if involves_long_number(left, right) {
        return long_arithmetic(Arith::Sub, left, right);
    }
    numeric("-", left, right, i64::checked_sub, |a, b| a - b)
}

pub fn mul(left: &Value, right: &Value) -> Result<Value> {
    if involves_long_number(left, right) {
        return long_arithmetic(Arith::Mul, left, right);
    }
    numeric("*", left, right, i64::checked_mul, |a, b| a * b)
}

pub fn div(left: &Value, right: &Value) -> Result<Value> {
    if involves_long_number(left, right) {
        return long_arithmetic(Arith::Div, left, right);
    }
    if is_numeric(left) && is_numeric(right) && is_zero(right) {
        return Err(division_by_zero("/"));
    }
    numeric("/", left, right, i64::checked_div, |a, b| a / b)
}

pub fn rem(left: &Value, right: &Value) -> Result<Value> {
    if involves_long_number(left, right) {
        return long_arithmetic(Arith::Rem, left, right);
    }
    if is_numeric(left) && is_numeric(right) && is_zero(right) {
        return Err(division_by_zero("%"));
    }
    numeric("%", left, right, i64::checked_rem, |a, b| a % b)
}

pub fn negate(value: &Value) -> Result<Value> {
    match value {
        Value::Int(n) => n
            .checked_neg()
            .map(Value::Int)
            .ok_or_else(|| overflow("-")),
        Value::Float(n) => Ok(Value::Float(-n)),
        Value::Num(num) => Ok(Value::num(num.negated())),
        other => Err(ArgonError::invalid_operand("-", other.type_of())),
    }
}


pub fn values_equal(left: &Value, right: &Value) -> bool {
    if !is_compound(left) || !is_compound(right) {
        return scalar_equal(left, right);
    }
    let mut pending = vec![(left.clone(), right.clone())];
    let mut seen = HashSet::new();
    while let Some((left, right)) = pending.pop() {
        match (&left, &right) {
            (Value::Array(a), Value::Array(b)) => {
                if Rc::ptr_eq(a, b) || !seen.insert((Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize)) {
                    continue;
                }
                let (Ok(x), Ok(y)) = (a.try_borrow(), b.try_borrow()) else {
                    return false;
                };
                if x.items.len() != y.items.len() {
                    return false;
                }
                pending.extend(x.items.iter().cloned().zip(y.items.iter().cloned()));
            }
            (Value::Map(a), Value::Map(b)) => {
                if Rc::ptr_eq(a, b) || !seen.insert((Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize)) {
                    continue;
                }
                let (Ok(x), Ok(y)) = (a.try_borrow(), b.try_borrow()) else {
                    return false;
                };
                if x.len() != y.len() {
                    return false;
                }
                for (key, item) in x.entries() {
                    let Some(other) = maps::lookup_value(&y, key) else {
                        return false;
                    };
                    pending.push((item.clone(), other.clone()));
                }
            }
            (Value::Enum(a), Value::Enum(b)) => {
                if a.def != b.def || a.variant != b.variant || a.payload.len() != b.payload.len() {
                    return false;
                }
                if seen.insert((Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize)) {
                    pending.extend(a.payload.iter().cloned().zip(b.payload.iter().cloned()));
                }
            }
            _ => {
                if !scalar_equal(&left, &right) {
                    return false;
                }
            }
        }
    }
    true
}

fn is_compound(value: &Value) -> bool {
    matches!(value, Value::Array(_) | Value::Map(_) | Value::Enum(_))
}

fn int_float_equal(int: i64, float: f64) -> bool {
    float.is_finite()
        && float.fract() == 0.0
        && float >= -9_223_372_036_854_775_808.0
        && float < 9_223_372_036_854_775_808.0
        && float as i64 == int
}

fn scalar_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Int(a), Value::Float(b)) => int_float_equal(*a, *b),
        (Value::Float(a), Value::Int(b)) => int_float_equal(*b, *a),
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::Num(_), Value::Int(_) | Value::Float(_) | Value::Num(_))
        | (Value::Int(_) | Value::Float(_), Value::Num(_)) => {
            match (operand(left), operand(right)) {
                (Some(a), Some(b)) => numeric::compare(a, b) == Some(Ordering::Equal),
                _ => false,
            }
        }
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Null, Value::Null) => true,
        (Value::Task(a), Value::Task(b)) => std::rc::Rc::ptr_eq(a, b),
        (Value::Function(a), Value::Function(b)) => {
            if a.captured.is_empty() && b.captured.is_empty() {
                a.id == b.id
            } else {
                std::rc::Rc::ptr_eq(a, b)
            }
        }
        (Value::Error(a), Value::Error(b)) => std::rc::Rc::ptr_eq(a, b),
        (Value::Struct(a), Value::Struct(b)) => std::rc::Rc::ptr_eq(a, b),
        _ => false,
    }
}

pub fn equal(left: &Value, right: &Value) -> Value {
    Value::Bool(values_equal(left, right))
}

pub fn not_equal(left: &Value, right: &Value) -> Value {
    Value::Bool(!values_equal(left, right))
}

fn compare_int_float(int: i64, float: f64) -> Option<Ordering> {
    if float.is_nan() {
        return None;
    }
    if float >= 9_223_372_036_854_775_808.0 {
        return Some(Ordering::Less);
    }
    if float < -9_223_372_036_854_775_808.0 {
        return Some(Ordering::Greater);
    }
    let whole = float.trunc();
    match int.cmp(&(whole as i64)) {
        Ordering::Equal => {
            let fraction = float - whole;
            if fraction > 0.0 {
                Some(Ordering::Less)
            } else if fraction < 0.0 {
                Some(Ordering::Greater)
            } else {
                Some(Ordering::Equal)
            }
        }
        other => Some(other),
    }
}

pub fn in_range(value: &Value, start: &Value, end: &Value, inclusive: bool) -> Result<bool> {
    let numeric = |v: &Value| matches!(v, Value::Int(_) | Value::Float(_));
    if !numeric(start) || !numeric(end) {
        return Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            format!(
                "the bounds of a range must be numbers, found {} and {}",
                start.type_of(),
                end.type_of()
            ),
        ));
    }
    if !numeric(value) {
        return Ok(false);
    }
    let at_least = matches!(
        order(">=", value, start)?,
        Some(Ordering::Greater) | Some(Ordering::Equal)
    );
    let at_most = match order(if inclusive { "<=" } else { "<" }, value, end)? {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => inclusive,
        _ => false,
    };
    Ok(at_least && at_most)
}

fn order(op: &str, left: &Value, right: &Value) -> Result<Option<Ordering>> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Ok(Some(a.cmp(b))),
        (Value::Int(a), Value::Float(b)) => Ok(compare_int_float(*a, *b)),
        (Value::Float(a), Value::Int(b)) => Ok(compare_int_float(*b, *a).map(Ordering::reverse)),
        (Value::Float(a), Value::Float(b)) => Ok(a.partial_cmp(b)),
        (Value::Str(a), Value::Str(b)) => Ok(Some(a.cmp(b))),
        (Value::Num(_), Value::Int(_) | Value::Float(_) | Value::Num(_))
        | (Value::Int(_) | Value::Float(_), Value::Num(_)) => match (operand(left), operand(right)) {
            (Some(a), Some(b)) => Ok(numeric::compare(a, b)),
            _ => Ok(None),
        },
        _ => Err(ArgonError::invalid_operands(
            op,
            left.type_of(),
            right.type_of(),
        )),
    }
}

pub fn greater(left: &Value, right: &Value) -> Result<Value> {
    Ok(Value::Bool(order(">", left, right)? == Some(Ordering::Greater)))
}

pub fn less(left: &Value, right: &Value) -> Result<Value> {
    Ok(Value::Bool(order("<", left, right)? == Some(Ordering::Less)))
}

pub fn greater_equal(left: &Value, right: &Value) -> Result<Value> {
    Ok(Value::Bool(matches!(
        order(">=", left, right)?,
        Some(Ordering::Greater | Ordering::Equal)
    )))
}

pub fn less_equal(left: &Value, right: &Value) -> Result<Value> {
    Ok(Value::Bool(matches!(
        order("<=", left, right)?,
        Some(Ordering::Less | Ordering::Equal)
    )))
}

pub fn expect_bool(value: &Value, what: &str) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("{what} must be Bool, found {}", other.type_of()),
        )),
    }
}

pub fn conforms(value: &Value, ty: Type) -> bool {
    match ty {
        Type::Any => true,
        Type::Param(_) | Type::Named(_) => true,
        Type::Nullable(base) => matches!(value, Value::Null) || value.type_of() == base.to_type(),
        Type::Array => matches!(value, Value::Array(_)),
        other => value.type_of() == other,
    }
}

pub fn type_assertion(value: &Value, expected: Type) -> Result<()> {
    if conforms(value, expected) {
        Ok(())
    } else {
        Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "expected a value of type {expected}, found {}",
                value.type_of()
            ),
        ))
    }
}

pub fn not(value: &Value) -> Result<Value> {
    Ok(Value::Bool(!expect_bool(value, "operand of '!'")?))
}

pub fn and(left: &Value, right: &Value) -> Result<Value> {
    let l = expect_bool(left, "operand of '&&'")?;
    let r = expect_bool(right, "operand of '&&'")?;
    Ok(Value::Bool(l && r))
}

pub fn or(left: &Value, right: &Value) -> Result<Value> {
    let l = expect_bool(left, "operand of '||'")?;
    let r = expect_bool(right, "operand of '||'")?;
    Ok(Value::Bool(l || r))
}
