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
use super::value::{ArrayData, Value};
use crate::ast::BaseType;
use crate::builtins::{Builtin, Method, Receiver};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::numeric::{self, Arith, Num, NumKind, Operand, Rounding};
use std::rc::Rc;

const MAX_REPEAT_BYTES: usize = 100_000_000;

fn text(value: &str) -> Value {
    Value::Str(Rc::from(value))
}

fn owned(value: String) -> Value {
    Value::Str(Rc::from(value))
}

fn missing(what: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidBytecode,
        format!("{what} is missing an argument"),
    )
}

fn overflow(op: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::IntegerOverflow,
        format!("integer overflow in '{op}'"),
    )
}

fn wrong_type(what: &str, expected: &str, found: &Value) -> ArgonError {
    ArgonError::new(
        ErrorKind::TypeMismatch,
        format!("{what} must be {expected}, found {}", found.type_of()),
    )
}

fn describe(value: &Value) -> String {
    match value {
        Value::Str(s) => format!("\"{s}\""),
        Value::Float(f) => format!("{f:?}"),
        other => format!("a value of type {}", other.type_of()),
    }
}

fn conversion_error(value: &Value, target: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidConversion,
        format!("cannot convert {} to {target}", describe(value)),
    )
}

fn float_to_int(value: f64) -> Option<i64> {
    if !value.is_finite() {
        return None;
    }
    let whole = value.trunc();
    if whole >= -9_223_372_036_854_775_808.0 && whole < 9_223_372_036_854_775_808.0 {
        Some(whole as i64)
    } else {
        None
    }
}

fn parse_float(source: &str) -> Option<f64> {
    source.trim().parse::<f64>().ok().filter(|f| f.is_finite())
}

fn quoted(source: &str) -> String {
    const LIMIT: usize = 40;
    if source.chars().count() > LIMIT {
        let head: String = source.chars().take(LIMIT).collect();
        format!("{head:?}...")
    } else {
        format!("{source:?}")
    }
}

fn parse_error(message: String) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidConversion, message)
}

fn separators_are_between_digits(digits: &str, is_digit: impl Fn(char) -> bool) -> bool {
    let chars: Vec<char> = digits.chars().collect();
    chars.iter().enumerate().all(|(index, c)| {
        *c != '_'
            || (index > 0
                && index + 1 < chars.len()
                && is_digit(chars[index - 1])
                && is_digit(chars[index + 1]))
    })
}

pub(crate) fn parse_int_text(source: &str, radix: i64) -> Result<i64> {
    if !(2..=36).contains(&radix) {
        return Err(ArgonError::new(
            ErrorKind::InvalidArgument,
            format!("parse_int: the radix must be between 2 and 36, found {radix}"),
        ));
    }
    let radix = radix as u32;
    let fail = |why: &str| {
        parse_error(format!(
            "cannot parse {} as an Int in base {radix}: {why}",
            quoted(source)
        ))
    };
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(fail("the text is empty"));
    }
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let prefix = match radix {
        16 => ["0x", "0X"],
        2 => ["0b", "0B"],
        8 => ["0o", "0O"],
        _ => ["", ""],
    };
    let digits = prefix
        .iter()
        .filter(|p| !p.is_empty())
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(rest);
    if digits.is_empty() {
        return Err(fail("there are no digits"));
    }
    if !separators_are_between_digits(digits, |c| c.is_digit(radix)) {
        return Err(fail("'_' is only allowed between two digits"));
    }
    let mut value: i128 = 0;
    for c in digits.chars().filter(|c| *c != '_') {
        let digit = c
            .to_digit(radix)
            .ok_or_else(|| fail(&format!("'{c}' is not a digit in base {radix}")))?;
        value = value
            .checked_mul(i128::from(radix))
            .and_then(|v| v.checked_add(i128::from(digit)))
            .filter(|v| *v <= 1 << 70)
            .ok_or_else(|| fail("the value does not fit in an Int"))?;
    }
    let value = if negative { -value } else { value };
    i64::try_from(value).map_err(|_| fail("the value does not fit in an Int"))
}

pub(crate) fn parse_float_text(source: &str) -> Result<f64> {
    let fail = |why: &str| {
        parse_error(format!("cannot parse {} as a Float: {why}", quoted(source)))
    };
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(fail("the text is empty"));
    }
    if !separators_are_between_digits(trimmed, |c| c.is_ascii_digit()) {
        return Err(fail("'_' is only allowed between two digits"));
    }
    let cleaned: String = trimmed.chars().filter(|c| *c != '_').collect();
    match cleaned.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        Ok(_) if cleaned.chars().any(|c| c.is_ascii_digit()) && !cleaned.contains(['n', 'N', 'i', 'I']) => {
            Err(fail("the value is out of range for a Float"))
        }
        Ok(_) => Err(fail("'inf' and 'nan' are not accepted")),
        Err(_) => Err(fail("it is not a decimal number")),
    }
}

pub(crate) fn parse_bool_text(source: &str) -> Result<bool> {
    match source.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(parse_error(format!(
            "cannot parse {} as a Bool: expected true, false, yes, no, on, off, 1 or 0",
            quoted(source)
        ))),
    }
}

pub(crate) fn parse_number_text(source: &str) -> Result<Value> {
    if let Ok(n) = parse_int_text(source, 10) {
        return Ok(Value::Int(n));
    }
    parse_float_text(source)
        .map(Value::Float)
        .map_err(|_| parse_error(format!("cannot parse {} as a number", quoted(source))))
}

fn long_conversion(kind: NumKind, value: &Value) -> Result<Value> {
    match value {
        Value::Int(n) => Ok(Value::num(Num::from_int(kind, *n))),
        Value::Float(f) => Num::from_float(kind, *f).map(Value::num),
        Value::Str(s) => Num::from_text(kind, s).map(Value::num),
        Value::Num(num) => Num::convert(kind, num).map(Value::num),
        other => Err(conversion_error(other, kind.name())),
    }
}

fn promote_value(value: &Value, target: crate::ast::Type) -> Result<Value> {
    let Some(kind) = NumKind::from_type(target) else {
        return Ok(value.clone());
    };
    match value {
        Value::Int(n) => Ok(Value::num(Num::from_int(kind, *n))),
        Value::Float(f) => Num::from_float(kind, *f).map(Value::num),
        Value::Num(num) => Num::convert(kind, num).map(Value::num),
        other => Ok(other.clone()),
    }
}

fn pick_long(want_min: bool, a: &Value, b: &Value, name: &str) -> Result<Value> {
    let operand = super::operations::operand;
    let (Some(x), Some(y)) = (operand(a), operand(b)) else {
        let (bad, position) = if operand(a).is_none() { (a, 1) } else { (b, 2) };
        return Err(wrong_type(&format!("argument {position} of '{name}'"), "a number", bad));
    };
    let target = numeric::promote_types(a.type_of(), b.type_of())
        .ok_or_else(|| numeric::mixing_error(name, a.type_of(), b.type_of()))?;
    let take_second = match numeric::compare(y, x) {
        Some(std::cmp::Ordering::Less) => want_min,
        Some(std::cmp::Ordering::Greater) => !want_min,
        _ => false,
    };
    promote_value(if take_second { b } else { a }, target)
}

fn power_long(base: &Value, exponent: &Value) -> Result<Value> {
    let Value::Num(num) = base else {
        return Err(wrong_type("argument 1 of 'pow'", "a number", base));
    };
    let exponent = match exponent {
        Value::Int(n) => *n,
        other => return Err(wrong_type("argument 2 of 'pow'", "an Int when the base is a long number", other)),
    };
    let too_large = || {
        ArgonError::new(ErrorKind::InvalidOperation, "the result of 'pow' is too large to compute")
    };
    let steps = exponent.unsigned_abs();
    match &**num {
        Num::LongInt(value) => {
            if exponent < 0 {
                return Err(ArgonError::new(
                    ErrorKind::InvalidOperation,
                    "a LongInt cannot be raised to a negative power: convert it to a Decimal or a LongFloat first",
                ));
            }
            if value.bit_length().saturating_mul(steps) > 50_000_000 {
                return Err(too_large());
            }
            Ok(Value::num(Num::LongInt(value.pow(steps))))
        }
        Num::LongFloat(value) => {
            let result = value.powi(exponent);
            if result.is_finite() {
                Ok(Value::num(Num::LongFloat(result)))
            } else {
                Err(ArgonError::new(ErrorKind::InvalidOperation, "the result of 'pow' is not a finite number"))
            }
        }
        exact => {
            if (exact.to_big_decimal().digit_count() as u64).saturating_mul(steps) > 5_000_000 {
                return Err(too_large());
            }
            let mut result = Num::from_int(exact.kind(), 1);
            let mut factor = exact.clone();
            let mut remaining = steps;
            while remaining > 0 {
                if remaining & 1 == 1 {
                    result = numeric::arithmetic(Arith::Mul, Operand::Num(&result), Operand::Num(&factor))?;
                }
                remaining >>= 1;
                if remaining > 0 {
                    factor = numeric::arithmetic(Arith::Mul, Operand::Num(&factor), Operand::Num(&factor))?;
                }
            }
            if exponent < 0 {
                result = numeric::arithmetic(Arith::Div, Operand::Int(1), Operand::Num(&result))?;
            }
            Ok(Value::num(result))
        }
    }
}

fn try_int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(n) => Some(*n),
        Value::Num(num) => num.to_i64_truncated(),
        Value::Float(f) => float_to_int(*f),
        Value::Str(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn try_float(value: &Value) -> Option<f64> {
    match value {
        Value::Num(num) => Some(num.to_f64()).filter(|f| f.is_finite()),
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        Value::Str(s) => parse_float(s),
        _ => None,
    }
}

fn number(value: &Value, what: &str) -> Result<f64> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        other => Err(wrong_type(what, "a number", other)),
    }
}

fn pick(want_min: bool, a: &Value, b: &Value, name: &str) -> Result<Value> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(Value::Int(if want_min {
            *x.min(y)
        } else {
            *x.max(y)
        })),
        (Value::Str(x), Value::Str(y)) => {
            let take_second = if want_min { y < x } else { y > x };
            Ok(if take_second { b.clone() } else { a.clone() })
        }
        (Value::Num(_), _) | (_, Value::Num(_)) => pick_long(want_min, a, b, name),
        _ => {
            let p = number(a, &format!("argument 1 of '{name}'"))?;
            let q = number(b, &format!("argument 2 of '{name}'"))?;
            let take_second = if want_min { q < p } else { q > p };
            Ok(Value::Float(if take_second { q } else { p }))
        }
    }
}

fn power(base: &Value, exponent: &Value) -> Result<Value> {
    if matches!(base, Value::Num(_)) {
        return power_long(base, exponent);
    }
    if let (Value::Int(a), Value::Int(b)) = (base, exponent) {
        if *b >= 0 {
            let result = match u32::try_from(*b) {
                Ok(e) => a.checked_pow(e),
                Err(_) => match *a {
                    0 => Some(0),
                    1 => Some(1),
                    -1 => Some(if b % 2 == 0 { 1 } else { -1 }),
                    _ => None,
                },
            };
            return result.map(Value::Int).ok_or_else(|| overflow("pow"));
        }
    }
    let x = number(base, "argument 1 of 'pow'")?;
    let y = number(exponent, "argument 2 of 'pow'")?;
    let result = x.powf(y);
    if result.is_finite() {
        Ok(Value::Float(result))
    } else {
        Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            "the result of 'pow' is not a finite number",
        ))
    }
}

fn rounding(name: &str, value: &Value, apply: fn(f64) -> f64, mode: Rounding) -> Result<Value> {
    match value {
        Value::Int(n) => Ok(Value::Int(*n)),
        Value::Num(num) => num.to_integer(mode).to_i64().map(Value::Int).ok_or_else(|| {
            ArgonError::new(
                ErrorKind::InvalidConversion,
                format!("'{name}' of {num} does not fit in an Int"),
            )
        }),
        Value::Float(f) => float_to_int(apply(*f)).map(Value::Int).ok_or_else(|| {
            ArgonError::new(
                ErrorKind::InvalidConversion,
                format!("'{name}' of {f:?} does not fit in an Int"),
            )
        }),
        other => Err(wrong_type(&format!("argument 1 of '{name}'"), "a number", other)),
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "Null",
        Value::Int(_) => "Int",
        Value::Float(_) => "Float",
        Value::Num(num) => num.kind().name(),
        Value::Bool(_) => "Bool",
        Value::Str(_) => "String",
        Value::Array(_) => "Array",
        Value::Map(_) => "Map",
        Value::Function(_) => "Fn",
        Value::Task(_) => "Task",
        Value::Error(_) => "Error",
        Value::Struct(_) => "Struct",
        Value::Enum(_) => "Enum",
        Value::Cell(_) => "Cell",
    }
}

pub fn no_member(value: &Value, name: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::UndefinedFunction,
        format!(
            "cannot call '{name}' on a value of type {}: it has no method or function field of that name",
            value.type_of()
        ),
    )
}

fn slice_syntax(args: &[Value]) -> Result<Value> {
    let target = args.first().ok_or_else(|| missing("slice"))?;
    let bound = |value: Option<&Value>| -> Result<Option<i64>> {
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Int(n)) => Ok(Some(*n)),
            Some(other) => Err(wrong_type("a slice bound", "an Int", other)),
        }
    };
    let start = bound(args.get(1))?;
    let end = bound(args.get(2))?;
    let inclusive = matches!(args.get(3), Some(Value::Bool(true)));
    let (len, what) = match target {
        Value::Str(text) => (text.chars().count(), "string"),
        Value::Array(_) => match arrays::length(target)? {
            Value::Int(n) => (usize::try_from(n).unwrap_or(0), "array"),
            _ => (0, "array"),
        },
        other => return Err(wrong_type("a slice", "a String or an array", other)),
    };
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let normalize = |n: i64| if n < 0 { n + len_i } else { n };
    let from = start.map_or(0, normalize);
    let to = end.map_or(len_i, |e| normalize(e).saturating_add(i64::from(inclusive)));
    if from < 0 || to < 0 || from > to || to > len_i {
        let noun = if what == "array" { "an array" } else { "a string" };
        let op = if inclusive { ".." } else { "..<" };
        return Err(ArgonError::new(
            ErrorKind::IndexOutOfBounds,
            format!(
                "slice {}{op}{} is out of bounds for {noun} of length {len}",
                start.map_or(String::new(), |n| n.to_string()),
                end.map_or(String::new(), |n| n.to_string()),
            ),
        ));
    }
    let (from, to) = (from as usize, to as usize);
    match target {
        Value::Str(text) => Ok(owned(text.chars().skip(from).take(to - from).collect())),
        _ => arrays::slice(target, from as i64, Some(to as i64)),
    }
}

pub fn call_builtin(builtin: Builtin, args: Vec<Value>) -> Result<Value> {
    if builtin == Builtin::Flush {
        return Ok(Value::Null);
    }
    let name = builtin.name();
    let first = args.first().ok_or_else(|| missing(name))?;
    match builtin {
        Builtin::Int => match first {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Num(num) => num
                .to_i64_truncated()
                .map(Value::Int)
                .ok_or_else(|| conversion_error(first, "Int")),
            Value::Float(f) => float_to_int(*f)
                .map(Value::Int)
                .ok_or_else(|| conversion_error(first, "Int")),
            Value::Str(s) => s
                .trim()
                .parse::<i64>()
                .map(Value::Int)
                .map_err(|_| conversion_error(first, "Int")),
            other => Err(conversion_error(other, "Int")),
        },
        Builtin::Float => match first {
            Value::Int(n) => Ok(Value::Float(*n as f64)),
            Value::Float(f) => Ok(Value::Float(*f)),
            Value::Num(num) => Some(num.to_f64())
                .filter(|f| f.is_finite())
                .map(Value::Float)
                .ok_or_else(|| conversion_error(first, "Float")),
            Value::Str(s) => parse_float(s)
                .map(Value::Float)
                .ok_or_else(|| conversion_error(first, "Float")),
            other => Err(conversion_error(other, "Float")),
        },
        Builtin::Str | Builtin::Show => Ok(owned(first.to_string())),
        Builtin::Slice => slice_syntax(&args),
        Builtin::ParseInt => {
            let radix = match args.get(1) {
                None => 10,
                Some(Value::Int(radix)) => *radix,
                Some(other) => return Err(wrong_type("argument 2 of 'parse_int'", "an Int", other)),
            };
            match first {
                Value::Str(source) => parse_int_text(source, radix).map(Value::Int),
                other => Err(wrong_type("argument 1 of 'parse_int'", "a String", other)),
            }
        }
        Builtin::ParseFloat => match first {
            Value::Str(source) => parse_float_text(source).map(Value::Float),
            other => Err(wrong_type("argument 1 of 'parse_float'", "a String", other)),
        },
        Builtin::ParseBool => match first {
            Value::Str(source) => parse_bool_text(source).map(Value::Bool),
            other => Err(wrong_type("argument 1 of 'parse_bool'", "a String", other)),
        },
        Builtin::ParseNumber => match first {
            Value::Str(source) => parse_number_text(source),
            other => Err(wrong_type("argument 1 of 'parse_number'", "a String", other)),
        },
        Builtin::TryInt => Ok(try_int(first).map_or(Value::Null, Value::Int)),
        Builtin::TryFloat => Ok(try_float(first).map_or(Value::Null, Value::Float)),
        Builtin::Len => arrays::length(first),
        Builtin::LongInt => long_conversion(NumKind::LongInt, first),
        Builtin::LongFloat => long_conversion(NumKind::LongFloat, first),
        Builtin::Decimal => long_conversion(NumKind::Decimal, first),
        Builtin::LongDecimal => long_conversion(NumKind::LongDecimal, first),
        Builtin::Abs => match first {
            Value::Num(num) => Ok(Value::num(num.abs())),
            Value::Int(n) => n.checked_abs().map(Value::Int).ok_or_else(|| overflow("abs")),
            Value::Float(f) => Ok(Value::Float(f.abs())),
            other => Err(wrong_type("argument 1 of 'abs'", "a number", other)),
        },
        Builtin::Min | Builtin::Max => {
            let second = args.get(1).ok_or_else(|| missing(name))?;
            pick(builtin == Builtin::Min, first, second, name)
        }
        Builtin::Pow => {
            let second = args.get(1).ok_or_else(|| missing(name))?;
            power(first, second)
        }
        Builtin::Sqrt => {
            let x = match first {
                Value::Num(num) => num.to_f64(),
                other => number(other, "argument 1 of 'sqrt'")?,
            };
            if x < 0.0 {
                Err(ArgonError::new(
                    ErrorKind::InvalidOperation,
                    "cannot take the square root of a negative number",
                ))
            } else {
                Ok(Value::Float(x.sqrt()))
            }
        }
        Builtin::Floor => rounding(name, first, f64::floor, Rounding::Floor),
        Builtin::Ceil => rounding(name, first, f64::ceil, Rounding::Ceiling),
        Builtin::Round => rounding(name, first, f64::round, Rounding::HalfUp),
        Builtin::TypeOf => Ok(text(type_name(first))),
        Builtin::Chr => match first {
            Value::Int(n) => u32::try_from(*n)
                .ok()
                .and_then(char::from_u32)
                .map(|c| owned(c.to_string()))
                .ok_or_else(|| {
                    ArgonError::new(
                        ErrorKind::InvalidArgument,
                        format!("{n} is not a valid character code"),
                    )
                }),
            other => Err(wrong_type("argument 1 of 'chr'", "an Int", other)),
        },
        Builtin::Ord => match first {
            Value::Str(s) => {
                let mut chars = s.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Ok(Value::Int(i64::from(u32::from(c)))),
                    _ => Err(ArgonError::new(
                        ErrorKind::InvalidArgument,
                        "'ord' needs a String of exactly one character",
                    )),
                }
            }
            other => Err(wrong_type("argument 1 of 'ord'", "a String", other)),
        },
        Builtin::Flush => Ok(Value::Null),
    }
}

fn expected_receiver(method: Method) -> &'static str {
    match method.receiver() {
        Receiver::String => "a String",
        Receiver::Array => "an array",
        Receiver::Both => "an array or a String",
        Receiver::Map => "a map",
    }
}

fn wrong_receiver(method: Method, receiver: &Value) -> ArgonError {
    ArgonError::new(
        ErrorKind::TypeMismatch,
        format!(
            "cannot call '{}' on a value of type {}: expected {}",
            method.name(),
            receiver.type_of(),
            expected_receiver(method)
        ),
    )
}

fn arg<'a>(method: Method, args: &'a [Value], index: usize) -> Result<&'a Value> {
    args.get(index).ok_or_else(|| missing(method.name()))
}

fn string_arg<'a>(method: Method, args: &'a [Value], index: usize) -> Result<&'a str> {
    match arg(method, args, index)? {
        Value::Str(s) => Ok(&**s),
        other => Err(wrong_type(
            &format!("argument {} of '{}'", index + 1, method.name()),
            "a String",
            other,
        )),
    }
}

fn int_arg(method: Method, args: &[Value], index: usize) -> Result<i64> {
    match arg(method, args, index)? {
        Value::Int(n) => Ok(*n),
        other => Err(wrong_type(
            &format!("argument {} of '{}'", index + 1, method.name()),
            "an Int",
            other,
        )),
    }
}

fn optional_int_arg(method: Method, args: &[Value], index: usize) -> Result<Option<i64>> {
    if args.len() > index {
        int_arg(method, args, index).map(Some)
    } else {
        Ok(None)
    }
}

fn string_array(items: Vec<Value>) -> Value {
    Value::Array(ArrayData::new_ref(Some(BaseType::String), items))
}

pub fn call_method(method: Method, receiver: &Value, args: Vec<Value>) -> Result<Value> {
    match receiver {
        Value::Str(s) => string_method(method, receiver, s, &args),
        Value::Array(_) => array_method(method, receiver, &args),
        Value::Map(map) => map_method(method, receiver, map, &args),
        other => Err(wrong_receiver(method, other)),
    }
}

fn string_method(method: Method, receiver: &Value, s: &Rc<str>, args: &[Value]) -> Result<Value> {
    let source: &str = s;
    match method {
        Method::Upper => Ok(owned(source.to_uppercase())),
        Method::Lower => Ok(owned(source.to_lowercase())),
        Method::Trim => Ok(text(source.trim())),
        Method::Reversed => Ok(owned(source.chars().rev().collect())),
        Method::Chars => Ok(string_array(
            source.chars().map(|c| owned(c.to_string())).collect(),
        )),
        Method::IsEmpty => Ok(Value::Bool(source.is_empty())),
        Method::StartsWith => Ok(Value::Bool(source.starts_with(string_arg(method, args, 0)?))),
        Method::EndsWith => Ok(Value::Bool(source.ends_with(string_arg(method, args, 0)?))),
        Method::Contains => Ok(Value::Bool(source.contains(string_arg(method, args, 0)?))),
        Method::IndexOf => {
            let needle = string_arg(method, args, 0)?;
            Ok(Value::Int(match source.find(needle) {
                Some(byte) => i64::try_from(source[..byte].chars().count()).unwrap_or(i64::MAX),
                None => -1,
            }))
        }
        Method::Substring => {
            let start = int_arg(method, args, 0)?;
            let end = optional_int_arg(method, args, 1)?;
            let len = source.chars().count();
            let (from, to) = arrays::resolve_range(start, end, len, "string")?;
            Ok(owned(source.chars().skip(from).take(to - from).collect()))
        }
        Method::Split => {
            let separator = string_arg(method, args, 0)?;
            let parts = if separator.is_empty() {
                source.chars().map(|c| owned(c.to_string())).collect()
            } else {
                source.split(separator).map(text).collect()
            };
            Ok(string_array(parts))
        }
        Method::Replace => {
            let from = string_arg(method, args, 0)?;
            let to = string_arg(method, args, 1)?;
            if from.is_empty() {
                return Err(ArgonError::new(
                    ErrorKind::InvalidArgument,
                    "cannot replace an empty String",
                ));
            }
            Ok(owned(source.replace(from, to)))
        }
        Method::Repeat => {
            let count = int_arg(method, args, 0)?;
            let count = usize::try_from(count).map_err(|_| {
                ArgonError::new(
                    ErrorKind::InvalidArgument,
                    format!("'repeat' needs a count of 0 or more, found {count}"),
                )
            })?;
            if source.len().saturating_mul(count) > MAX_REPEAT_BYTES {
                return Err(ArgonError::new(
                    ErrorKind::InvalidArgument,
                    "the repeated String would be too large",
                ));
            }
            Ok(owned(source.repeat(count)))
        }
        Method::Insert
        | Method::Reverse
        | Method::Sort
        | Method::Join
        | Method::Slice
        | Method::First
        | Method::Last
        | Method::Keys
        | Method::Values => Err(wrong_receiver(method, receiver)),
    }
}

fn map_method(method: Method, receiver: &Value, map: &maps::MapRef, args: &[Value]) -> Result<Value> {
    match method {
        Method::Contains => maps::contains(map, arg(method, args, 0)?).map(Value::Bool),
        Method::Keys => maps::keys(map),
        Method::Values => maps::values(map),
        _ => Err(wrong_receiver(method, receiver)),
    }
}

fn array_method(method: Method, receiver: &Value, args: &[Value]) -> Result<Value> {
    match method {
        Method::Contains => arrays::contains(receiver, arg(method, args, 0)?).map(Value::Bool),
        Method::IndexOf => arrays::index_of(receiver, arg(method, args, 0)?).map(Value::Int),
        Method::IsEmpty => arrays::is_empty(receiver).map(Value::Bool),
        Method::Insert => {
            arrays::insert(receiver, arg(method, args, 0)?, arg(method, args, 1)?.clone())
                .map(|()| Value::Null)
        }
        Method::Reverse => arrays::reverse(receiver).map(|()| Value::Null),
        Method::Sort => arrays::sort(receiver).map(|()| Value::Null),
        Method::Join => arrays::join(receiver, string_arg(method, args, 0)?),
        Method::Slice => {
            let start = int_arg(method, args, 0)?;
            let end = optional_int_arg(method, args, 1)?;
            arrays::slice(receiver, start, end)
        }
        Method::First => arrays::first(receiver),
        Method::Last => arrays::last(receiver),
        Method::Upper
        | Method::Lower
        | Method::Trim
        | Method::StartsWith
        | Method::EndsWith
        | Method::Substring
        | Method::Split
        | Method::Replace
        | Method::Repeat
        | Method::Reversed
        | Method::Chars
        | Method::Keys
        | Method::Values => Err(wrong_receiver(method, receiver)),
    }
}

use crate::builtins::ErrorField;
use crate::errors::ERROR_TYPES;

pub fn error_field(field: ErrorField, error: &crate::errors::ArgonError) -> Value {
    match field {
        ErrorField::Message => text(&error.message),
        ErrorField::Type => owned(error.type_name()),
        ErrorField::Code => owned(error.code()),
        ErrorField::Location => owned(error.location()),
        ErrorField::Line => Value::Int(error.line.map_or(0, |n| i64::try_from(n).unwrap_or(i64::MAX))),
        ErrorField::Column => {
            Value::Int(error.column.map_or(0, |n| i64::try_from(n).unwrap_or(i64::MAX)))
        }
        ErrorField::StackTrace => string_array(error.trace.iter().map(|line| text(line)).collect()),
        ErrorField::Secondary => match &error.cleanup {
            Some(cleanup) => Value::Error(Rc::new((**cleanup).clone())),
            None => Value::Null,
        },
    }
}

pub fn read_error_field(field: ErrorField, value: &Value) -> Result<Value> {
    match value {
        Value::Error(error) => Ok(error_field(field, error)),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot read '{}' of a value of type {}: expected an Error",
                field.name(),
                other.type_of()
            ),
        )),
    }
}

pub fn raise_value(value: &Value) -> ArgonError {
    match value {
        Value::Str(message) => ArgonError::raised(None, message.to_string()),
        Value::Error(error) => (**error).clone(),
        other => ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "'raise' needs a String or an Error, found {}",
                other.type_of()
            ),
        ),
    }
}

pub fn raise_typed(type_index: u32, message: &Value, code: &Value) -> ArgonError {
    let Some(type_name) = ERROR_TYPES.get(type_index as usize) else {
        return ArgonError::new(
            ErrorKind::InvalidBytecode,
            format!("RAISE_AS refers to unknown error type {type_index}"),
        );
    };
    let type_name: &str = type_name;
    let Value::Str(message) = message else {
        return ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("the message of '{type_name}' must be a String, found {}", message.type_of()),
        );
    };
    let code = match code {
        Value::Null => ArgonError::default_code(type_name),
        Value::Str(code) => code.to_string(),
        other => {
            return ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("the code of '{type_name}' must be a String, found {}", other.type_of()),
            )
        }
    };
    ArgonError::raised(Some((type_name, code)), message.to_string())
}

pub fn error_has_type(error: &crate::errors::ArgonError, type_index: u32) -> bool {
    ERROR_TYPES
        .get(type_index as usize)
        .map_or(false, |name| error.type_name() == *name)
}

use super::value::{EnumData, StructData};
use std::cell::RefCell;

pub fn read_property(value: &Value, name: &str) -> Result<Value> {
    match value {
        Value::Struct(data) => {
            let fields = data.fields.try_borrow().map_err(|_| {
                ArgonError::new(ErrorKind::InvalidOperation, "the struct is being modified")
            })?;
            match data.field_index(name).and_then(|index| fields.get(index)) {
                Some(field) => Ok(field.clone()),
                None => Err(ArgonError::new(
                    ErrorKind::InvalidOperation,
                    format!("struct {} has no field '{name}'", data.name),
                )),
            }
        }
        Value::Error(error) => match ErrorField::from_name(name) {
            Some(field) => Ok(error_field(field, error)),
            None => Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("an error has no field '{name}'"),
            )),
        },
        other if name == "length" => arrays::length(other),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot read '{name}' of a value of type {}",
                other.type_of()
            ),
        )),
    }
}

pub fn write_field(target: &Value, name: &str, value: Value) -> Result<()> {
    let Value::Struct(data) = target else {
        return Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "cannot assign '{name}' of a value of type {}: expected a struct",
                target.type_of()
            ),
        ));
    };
    let Some(index) = data.field_index(name) else {
        return Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            format!("struct {} has no field '{name}'", data.name),
        ));
    };
    let mut fields = data.fields.try_borrow_mut().map_err(|_| {
        ArgonError::new(ErrorKind::InvalidOperation, "the struct is being modified")
    })?;
    if let Some(slot) = fields.get_mut(index) {
        let old = std::mem::replace(slot, value);
        drop(fields);
        drop(old);
    }
    Ok(())
}

pub fn new_struct(def: u32, name: Rc<str>, names: Rc<Vec<String>>, fields: Vec<Value>) -> Value {
    let data = Rc::new(StructData {
        def,
        name,
        names,
        fields: RefCell::new(fields),
    });
    super::gc::track_struct(&data);
    Value::Struct(data)
}

pub fn new_variant(
    def: u32,
    variant: u32,
    name: Rc<str>,
    variant_name: Rc<str>,
    payload: Vec<Value>,
) -> Value {
    Value::Enum(Rc::new(EnumData {
        def,
        variant,
        name,
        variant_name,
        payload,
    }))
}

pub fn is_variant(value: &Value, def: u32, variant: u32) -> bool {
    matches!(value, Value::Enum(data) if data.def == def && data.variant == variant)
}

pub fn payload_of(value: &Value, index: usize) -> Result<Value> {
    match value {
        Value::Enum(data) => data.payload.get(index).cloned().ok_or_else(|| {
            ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("{}.{} has no payload value {index}", data.name, data.variant_name),
            )
        }),
        other => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("expected an enum value, found {}", other.type_of()),
        )),
    }
}
