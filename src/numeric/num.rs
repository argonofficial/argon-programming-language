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

use super::bigint::BigInt;
use super::decimal::{BigDecimal, Rounding, DECIMAL_DIGITS, LONG_DIVISION_DIGITS};
use super::longfloat::{LongFloat, LONG_FLOAT_DIGITS};
use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result};
use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumKind {
    LongInt,
    Decimal,
    LongDecimal,
    LongFloat,
}

impl NumKind {
    pub const ALL: [NumKind; 4] = [NumKind::LongInt, NumKind::Decimal, NumKind::LongDecimal, NumKind::LongFloat];

    pub fn tag(self) -> u8 {
        match self {
            NumKind::LongInt => 0,
            NumKind::Decimal => 1,
            NumKind::LongDecimal => 2,
            NumKind::LongFloat => 3,
        }
    }

    pub fn from_tag(tag: u8) -> Option<NumKind> {
        NumKind::ALL.get(usize::from(tag)).copied()
    }

    pub fn suffix(self) -> &'static str {
        match self {
            NumKind::LongInt => "L",
            NumKind::Decimal => "D",
            NumKind::LongDecimal => "LD",
            NumKind::LongFloat => "LF",
        }
    }

    pub fn from_suffix(suffix: &str) -> Option<NumKind> {
        NumKind::ALL.into_iter().find(|kind| kind.suffix() == suffix)
    }

    pub fn to_type(self) -> Type {
        match self {
            NumKind::LongInt => Type::LongInt,
            NumKind::Decimal => Type::Decimal,
            NumKind::LongDecimal => Type::LongDecimal,
            NumKind::LongFloat => Type::LongFloat,
        }
    }

    pub fn from_type(ty: Type) -> Option<NumKind> {
        match ty {
            Type::LongInt => Some(NumKind::LongInt),
            Type::Decimal => Some(NumKind::Decimal),
            Type::LongDecimal => Some(NumKind::LongDecimal),
            Type::LongFloat => Some(NumKind::LongFloat),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        self.to_type().name()
    }
}

pub fn promote_types(left: Type, right: Type) -> Option<Type> {
    use Type::*;
    let known = |ty: Type| matches!(ty, Int | Float | LongInt | Decimal | LongDecimal | LongFloat);
    if !known(left) || !known(right) {
        return None;
    }
    if left == right {
        return Some(left);
    }
    match (left, right) {
        (Int, other) | (other, Int) => Some(other),
        (Float, LongFloat) | (LongFloat, Float) => Some(LongFloat),
        (LongInt, Decimal) | (Decimal, LongInt) => Some(LongDecimal),
        (LongInt, LongDecimal) | (LongDecimal, LongInt) => Some(LongDecimal),
        (Decimal, LongDecimal) | (LongDecimal, Decimal) => Some(LongDecimal),
        _ => None,
    }
}

pub fn is_long_number(ty: Type) -> bool {
    NumKind::from_type(ty).is_some()
}

#[derive(Clone, Debug)]
pub enum Num {
    LongInt(BigInt),
    Decimal(BigDecimal),
    LongDecimal(BigDecimal),
    LongFloat(LongFloat),
}

#[derive(Clone, Copy, Debug)]
pub enum Operand<'a> {
    Int(i64),
    Float(f64),
    Num(&'a Num),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Arith {
    pub fn symbol(self) -> &'static str {
        match self {
            Arith::Add => "+",
            Arith::Sub => "-",
            Arith::Mul => "*",
            Arith::Div => "/",
            Arith::Rem => "%",
        }
    }
}

impl Operand<'_> {
    pub fn to_type(&self) -> Type {
        match self {
            Operand::Int(_) => Type::Int,
            Operand::Float(_) => Type::Float,
            Operand::Num(num) => num.to_type(),
        }
    }

    fn exact_decimal(&self) -> Option<BigDecimal> {
        match self {
            Operand::Int(n) => Some(BigDecimal::from_i64(*n)),
            Operand::Float(f) => BigDecimal::from_f64_exact(*f),
            Operand::Num(num) => Some(num.to_big_decimal()),
        }
    }

    fn long_float(&self) -> Option<LongFloat> {
        match self {
            Operand::Int(n) => Some(LongFloat::from_i64(*n)),
            Operand::Float(f) => Some(LongFloat::from_f64(*f)),
            Operand::Num(Num::LongFloat(value)) => Some(*value),
            Operand::Num(_) => None,
        }
    }

    fn big_int(&self) -> Option<BigInt> {
        match self {
            Operand::Int(n) => Some(BigInt::from_i64(*n)),
            Operand::Num(Num::LongInt(value)) => Some(value.clone()),
            _ => None,
        }
    }

    fn decimal(&self) -> Option<BigDecimal> {
        match self {
            Operand::Int(n) => Some(BigDecimal::from_i64(*n)),
            Operand::Num(Num::LongInt(value)) => Some(BigDecimal::from_bigint(value.clone())),
            Operand::Num(Num::Decimal(value)) | Operand::Num(Num::LongDecimal(value)) => Some(value.clone()),
            _ => None,
        }
    }
}

fn overflow(op: &str, kind: &str) -> ArgonError {
    ArgonError::new(ErrorKind::IntegerOverflow, format!("{kind} overflow in '{op}'"))
}

fn division_by_zero(op: Arith) -> ArgonError {
    let what = if op == Arith::Rem { "modulo" } else { "division" };
    ArgonError::new(ErrorKind::DivisionByZero, format!("{what} by zero"))
}

pub fn mixing_error(op: &str, left: Type, right: Type) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidOperation,
        format!(
            "cannot apply '{op}' to {left} and {right}: convert one side explicitly (for example with {}())",
            conversion_function(left, right)
        ),
    )
}

fn conversion_function(left: Type, right: Type) -> &'static str {
    let wants_float = |ty: Type| matches!(ty, Type::Float | Type::LongFloat);
    if wants_float(left) || wants_float(right) {
        "longfloat"
    } else {
        "longdecimal"
    }
}

pub fn arithmetic(op: Arith, left: Operand<'_>, right: Operand<'_>) -> Result<Num> {
    let target = promote_types(left.to_type(), right.to_type())
        .ok_or_else(|| mixing_error(op.symbol(), left.to_type(), right.to_type()))?;
    let symbol = op.symbol();
    match target {
        Type::LongInt => {
            let (a, b) = (left.big_int().unwrap_or_default(), right.big_int().unwrap_or_default());
            let result = match op {
                Arith::Add => a.add(&b),
                Arith::Sub => a.sub(&b),
                Arith::Mul => a.mul(&b),
                Arith::Div => a.divrem(&b).ok_or_else(|| division_by_zero(op))?.0,
                Arith::Rem => a.divrem(&b).ok_or_else(|| division_by_zero(op))?.1,
            };
            Ok(Num::LongInt(result))
        }
        Type::Decimal | Type::LongDecimal => {
            let (a, b) = (left.decimal().unwrap_or_else(BigDecimal::zero), right.decimal().unwrap_or_else(BigDecimal::zero));
            let digits = if target == Type::Decimal { DECIMAL_DIGITS } else { LONG_DIVISION_DIGITS };
            let result = match op {
                Arith::Add => a.add(&b),
                Arith::Sub => a.sub(&b),
                Arith::Mul => a.mul(&b),
                Arith::Div => a.div(&b, digits).ok_or_else(|| division_by_zero(op))?,
                Arith::Rem => a.rem(&b).ok_or_else(|| division_by_zero(op))?,
            };
            if target == Type::Decimal {
                Ok(Num::Decimal(result.round_significant(DECIMAL_DIGITS)))
            } else {
                Ok(Num::LongDecimal(result))
            }
        }
        _ => {
            let a = left.long_float().ok_or_else(|| mixing_error(symbol, left.to_type(), right.to_type()))?;
            let b = right.long_float().ok_or_else(|| mixing_error(symbol, left.to_type(), right.to_type()))?;
            let result = match op {
                Arith::Add => a.add(&b),
                Arith::Sub => a.sub(&b),
                Arith::Mul => a.mul(&b),
                Arith::Div => {
                    if b.is_zero() {
                        return Err(division_by_zero(op));
                    }
                    a.div(&b)
                }
                Arith::Rem => a.remainder(&b).ok_or_else(|| division_by_zero(op))?,
            };
            if !result.is_finite() {
                return Err(overflow(symbol, "LongFloat"));
            }
            Ok(Num::LongFloat(result))
        }
    }
}

pub fn compare(left: Operand<'_>, right: Operand<'_>) -> Option<Ordering> {
    let plain = |operand: &Operand<'_>| {
        matches!(operand, Operand::Int(_) | Operand::Float(_) | Operand::Num(Num::LongFloat(_)))
    };
    if plain(&left) && plain(&right) {
        return left.long_float()?.partial_cmp(&right.long_float()?);
    }
    let infinite = |operand: &Operand<'_>| match operand {
        Operand::Float(f) if f.is_infinite() => Some(*f > 0.0),
        _ => None,
    };
    if let Some(positive) = infinite(&left) {
        return Some(if positive { Ordering::Greater } else { Ordering::Less });
    }
    if let Some(positive) = infinite(&right) {
        return Some(if positive { Ordering::Less } else { Ordering::Greater });
    }
    Some(left.exact_decimal()?.cmp(&right.exact_decimal()?))
}

impl Num {
    pub fn kind(&self) -> NumKind {
        match self {
            Num::LongInt(_) => NumKind::LongInt,
            Num::Decimal(_) => NumKind::Decimal,
            Num::LongDecimal(_) => NumKind::LongDecimal,
            Num::LongFloat(_) => NumKind::LongFloat,
        }
    }

    pub fn to_type(&self) -> Type {
        self.kind().to_type()
    }

    pub fn to_big_decimal(&self) -> BigDecimal {
        match self {
            Num::LongInt(value) => BigDecimal::from_bigint(value.clone()),
            Num::Decimal(value) | Num::LongDecimal(value) => value.clone(),
            Num::LongFloat(value) => value.to_decimal(),
        }
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Num::LongInt(value) => value.is_zero(),
            Num::Decimal(value) | Num::LongDecimal(value) => value.is_zero(),
            Num::LongFloat(value) => value.is_zero(),
        }
    }

    pub fn signum(&self) -> i32 {
        match self {
            Num::LongInt(value) => value.signum(),
            Num::Decimal(value) | Num::LongDecimal(value) => value.signum(),
            Num::LongFloat(value) => value.signum(),
        }
    }

    pub fn negated(&self) -> Num {
        match self {
            Num::LongInt(value) => Num::LongInt(value.negated()),
            Num::Decimal(value) => Num::Decimal(value.negated()),
            Num::LongDecimal(value) => Num::LongDecimal(value.negated()),
            Num::LongFloat(value) => Num::LongFloat(value.negated()),
        }
    }

    pub fn abs(&self) -> Num {
        if self.signum() < 0 {
            self.negated()
        } else {
            self.clone()
        }
    }

    pub fn to_f64(&self) -> f64 {
        match self {
            Num::LongInt(value) => value.to_f64(),
            Num::Decimal(value) | Num::LongDecimal(value) => value.to_f64(),
            Num::LongFloat(value) => value.hi() + value.lo(),
        }
    }

    pub fn to_i64_truncated(&self) -> Option<i64> {
        match self {
            Num::LongInt(value) => value.to_i64(),
            Num::Decimal(value) | Num::LongDecimal(value) => value.to_integer(Rounding::Down).to_i64(),
            Num::LongFloat(value) => value.to_integer(Rounding::Down).to_i64(),
        }
    }

    pub fn to_integer(&self, mode: Rounding) -> BigInt {
        match self {
            Num::LongInt(value) => value.clone(),
            Num::Decimal(value) | Num::LongDecimal(value) => value.to_integer(mode),
            Num::LongFloat(value) => value.to_integer(mode),
        }
    }

    pub fn canonical_key(&self) -> String {
        self.to_big_decimal().normalized().to_string()
    }

    pub fn from_decimal_kind(kind: NumKind, value: BigDecimal) -> Option<Num> {
        match kind {
            NumKind::LongInt => Some(Num::LongInt(value.to_integer(Rounding::Down))),
            NumKind::Decimal => Some(Num::Decimal(value.round_significant(DECIMAL_DIGITS))),
            NumKind::LongDecimal => Some(Num::LongDecimal(value)),
            NumKind::LongFloat => LongFloat::from_decimal(&value).map(Num::LongFloat),
        }
    }

    pub fn parse(kind: NumKind, text: &str) -> std::result::Result<Num, &'static str> {
        let text = text.trim();
        if kind == NumKind::LongInt {
            return BigInt::parse(text).map(Num::LongInt).ok_or("it is not a whole number");
        }
        let value = BigDecimal::parse(text)?;
        Num::from_decimal_kind(kind, value).ok_or("it is out of range")
    }

    pub fn from_float(kind: NumKind, value: f64) -> Result<Num> {
        if !value.is_finite() {
            return Err(conversion_error(&value.to_string(), kind));
        }
        match kind {
            NumKind::LongInt => Ok(Num::LongInt(BigInt::from_f64_truncated(value).unwrap_or_default())),
            NumKind::LongFloat => Ok(Num::LongFloat(LongFloat::from_f64(value))),
            _ => {
                let decimal = BigDecimal::from_f64_shortest(value).ok_or_else(|| conversion_error(&value.to_string(), kind))?;
                Ok(Num::from_decimal_kind(kind, decimal).unwrap_or(Num::LongDecimal(BigDecimal::zero())))
            }
        }
    }

    pub fn from_int(kind: NumKind, value: i64) -> Num {
        match kind {
            NumKind::LongInt => Num::LongInt(BigInt::from_i64(value)),
            NumKind::Decimal => Num::Decimal(BigDecimal::from_i64(value).round_significant(DECIMAL_DIGITS)),
            NumKind::LongDecimal => Num::LongDecimal(BigDecimal::from_i64(value)),
            NumKind::LongFloat => Num::LongFloat(LongFloat::from_i64(value)),
        }
    }

    pub fn convert(kind: NumKind, source: &Num) -> Result<Num> {
        if source.kind() == kind {
            return Ok(source.clone());
        }
        let exact = match source {
            Num::LongFloat(value) => value.to_decimal().round_significant(LONG_FLOAT_DIGITS).normalized(),
            other => other.to_big_decimal(),
        };
        Num::from_decimal_kind(kind, exact).ok_or_else(|| conversion_error(&source.to_string(), kind))
    }

    pub fn from_text(kind: NumKind, text: &str) -> Result<Num> {
        Num::parse(kind, text).map_err(|_| conversion_error(text, kind))
    }

    pub fn round(&self, places: u32, mode: Rounding) -> Num {
        match self {
            Num::LongInt(value) => Num::LongInt(value.clone()),
            Num::Decimal(value) => Num::Decimal(value.round_to_scale(places, mode).round_significant(DECIMAL_DIGITS)),
            Num::LongDecimal(value) => Num::LongDecimal(value.round_to_scale(places, mode)),
            Num::LongFloat(value) => {
                let decimal = value.to_decimal().round_significant(LONG_FLOAT_DIGITS).round_to_scale(places, mode);
                LongFloat::from_decimal(&decimal).map_or(Num::LongFloat(*value), Num::LongFloat)
            }
        }
    }
}

pub fn conversion_error(text: &str, kind: NumKind) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidConversion,
        format!("cannot convert '{text}' to {}", kind.name()),
    )
}

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Num::LongInt(value) => write!(f, "{value}"),
            Num::Decimal(value) | Num::LongDecimal(value) => write!(f, "{value}"),
            Num::LongFloat(value) => write!(f, "{value}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(kind: NumKind, text: &str) -> Num {
        Num::parse(kind, text).unwrap()
    }

    fn calc(op: Arith, a: &Num, b: &Num) -> String {
        arithmetic(op, Operand::Num(a), Operand::Num(b)).unwrap().to_string()
    }

    #[test]
    fn promotion_table() {
        use Type::*;
        assert_eq!(promote_types(Int, LongInt), Some(LongInt));
        assert_eq!(promote_types(Float, LongFloat), Some(LongFloat));
        assert_eq!(promote_types(LongInt, Decimal), Some(LongDecimal));
        assert_eq!(promote_types(Decimal, LongDecimal), Some(LongDecimal));
        assert_eq!(promote_types(Int, Decimal), Some(Decimal));
        assert_eq!(promote_types(Float, Decimal), None);
        assert_eq!(promote_types(LongInt, LongFloat), None);
        assert_eq!(promote_types(String, LongInt), None);
    }

    #[test]
    fn long_int_arithmetic_is_unbounded() {
        let a = num(NumKind::LongInt, "99999999999999999999999999");
        let b = num(NumKind::LongInt, "2");
        assert_eq!(calc(Arith::Mul, &a, &b), "199999999999999999999999998");
        assert_eq!(calc(Arith::Div, &a, &b), "49999999999999999999999999");
        assert_eq!(calc(Arith::Rem, &a, &b), "1");
        let negative = num(NumKind::LongInt, "-7");
        assert_eq!(calc(Arith::Div, &negative, &b), "-3");
        assert_eq!(calc(Arith::Rem, &negative, &b), "-1");
        let zero = num(NumKind::LongInt, "0");
        assert!(arithmetic(Arith::Div, Operand::Num(&a), Operand::Num(&zero)).is_err());
    }

    #[test]
    fn decimal_is_exact_and_limited_to_thirty_four_digits() {
        let a = num(NumKind::Decimal, "0.1");
        let b = num(NumKind::Decimal, "0.2");
        assert_eq!(calc(Arith::Add, &a, &b), "0.3");
        let one = num(NumKind::Decimal, "1");
        let three = num(NumKind::Decimal, "3");
        assert_eq!(calc(Arith::Div, &one, &three), format!("0.{}", "3".repeat(34)));
        let long = num(NumKind::LongDecimal, "1");
        let long_three = num(NumKind::LongDecimal, "3");
        assert_eq!(calc(Arith::Div, &long, &long_three), format!("0.{}", "3".repeat(100)));
    }

    #[test]
    fn mixed_exact_and_inexact_operands_are_rejected() {
        let a = num(NumKind::Decimal, "1.5");
        let error = arithmetic(Arith::Add, Operand::Num(&a), Operand::Float(1.0)).unwrap_err();
        assert!(error.message.contains("convert one side explicitly"));
        let result = arithmetic(Arith::Add, Operand::Num(&a), Operand::Int(2)).unwrap();
        assert_eq!(result.to_string(), "3.5");
        assert_eq!(result.kind(), NumKind::Decimal);
    }

    #[test]
    fn comparison_is_exact_across_families() {
        let tenth = num(NumKind::Decimal, "0.1");
        assert_ne!(compare(Operand::Num(&tenth), Operand::Float(0.1)), Some(Ordering::Equal));
        let half = num(NumKind::Decimal, "0.5");
        assert_eq!(compare(Operand::Num(&half), Operand::Float(0.5)), Some(Ordering::Equal));
        let big = num(NumKind::LongInt, "100000000000000000000");
        assert_eq!(compare(Operand::Num(&big), Operand::Int(i64::MAX)), Some(Ordering::Greater));
        assert_eq!(compare(Operand::Num(&big), Operand::Float(f64::INFINITY)), Some(Ordering::Less));
        let five = num(NumKind::LongInt, "5");
        assert_eq!(compare(Operand::Int(5), Operand::Num(&five)), Some(Ordering::Equal));
    }

    #[test]
    fn conversions_between_kinds() {
        let value = num(NumKind::LongDecimal, "12.75");
        assert_eq!(Num::convert(NumKind::LongInt, &value).unwrap().to_string(), "12");
        assert_eq!(Num::convert(NumKind::Decimal, &value).unwrap().to_string(), "12.75");
        assert_eq!(Num::convert(NumKind::LongFloat, &value).unwrap().to_string(), "12.75");
        assert_eq!(Num::from_float(NumKind::Decimal, 0.1).unwrap().to_string(), "0.1");
        assert_eq!(Num::from_float(NumKind::LongInt, -3.9).unwrap().to_string(), "-3");
        assert!(Num::from_float(NumKind::LongInt, f64::NAN).is_err());
        assert!(Num::from_text(NumKind::LongInt, "12.5").is_err());
        assert_eq!(Num::from_text(NumKind::Decimal, " 2.50 ").unwrap().to_string(), "2.50");
        let wide = Num::from_text(NumKind::Decimal, "1.23456789012345678901234567890123456789").unwrap();
        assert_eq!(wide.to_string(), "1.234567890123456789012345678901235");
    }

    #[test]
    fn rounding_to_places() {
        let value = num(NumKind::Decimal, "2.345");
        assert_eq!(value.round(2, Rounding::HalfUp).to_string(), "2.35");
        assert_eq!(value.round(2, Rounding::HalfEven).to_string(), "2.34");
        assert_eq!(num(NumKind::LongFloat, "2.345").round(2, Rounding::HalfUp).to_string(), "2.35");
    }

    #[test]
    fn long_float_overflow_is_an_error() {
        let big = num(NumKind::LongFloat, "1e300");
        assert!(arithmetic(Arith::Mul, Operand::Num(&big), Operand::Num(&big)).is_err());
    }
}
