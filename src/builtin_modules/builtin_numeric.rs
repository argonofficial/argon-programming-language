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

use super::{
    invalid_argument, native, native_with_optional, param, ArgKind, BuiltinModule, NativeContext, Param, ResultType,
};
use crate::ast::Type;
use crate::errors::Result;
use crate::numeric::decimal::MAX_SCALE;
use crate::numeric::{BigDecimal, BigInt, LongFloat, Num, NumKind, Rounding};
use crate::vm::Value;

const NUMBER: &[Param] = &[param("x", ArgKind::AnyNumber)];
const ROUND: &[Param] = &[
    param("x", ArgKind::AnyNumber),
    param("places", ArgKind::Int),
    param("mode", ArgKind::Text),
];
const INTEGER: &[Param] = &[param("n", ArgKind::Integer)];
const INTEGER_PAIR: &[Param] = &[param("a", ArgKind::Integer), param("b", ArgKind::Integer)];
const POW_MOD: &[Param] = &[
    param("base", ArgKind::Integer),
    param("exponent", ArgKind::Integer),
    param("modulus", ArgKind::Integer),
];

const MAX_FACTORIAL: i64 = 100_000;

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "numeric",
    functions: &[
        native_with_optional("round", ROUND, 1, ResultType::SameAsFirst, round),
        native("scale", NUMBER, ResultType::Fixed(Type::Int), scale),
        native("sign", NUMBER, ResultType::Fixed(Type::Int), sign),
        native("sqrt", NUMBER, ResultType::Fixed(Type::LongFloat), sqrt),
        native("isqrt", INTEGER, ResultType::Fixed(Type::LongInt), isqrt),
        native("gcd", INTEGER_PAIR, ResultType::Fixed(Type::LongInt), gcd),
        native("pow_mod", POW_MOD, ResultType::Fixed(Type::LongInt), pow_mod),
        native("factorial", INTEGER, ResultType::Fixed(Type::LongInt), factorial),
        native("digits", INTEGER, ResultType::Fixed(Type::Int), digits),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn big_of(value: &Value) -> BigInt {
    match value {
        Value::Int(n) => BigInt::from_i64(*n),
        Value::Num(num) => match &**num {
            Num::LongInt(value) => value.clone(),
            _ => BigInt::zero(),
        },
        _ => BigInt::zero(),
    }
}

fn round(_: Ctx, args: &[Value]) -> Result<Value> {
    let places = match args.get(1) {
        None => 0,
        Some(Value::Int(n)) if (0..=i64::from(MAX_SCALE)).contains(n) => *n as u32,
        Some(Value::Int(n)) => {
            return Err(invalid_argument(format!(
                "numeric.round needs places from 0 to {MAX_SCALE}, found {n}"
            )))
        }
        Some(_) => 0,
    };
    let mode = match args.get(2) {
        None => Rounding::HalfUp,
        Some(Value::Str(name)) => Rounding::from_name(name).ok_or_else(|| {
            invalid_argument(format!(
                "numeric.round: '{name}' is not a rounding mode, expected {}",
                Rounding::NAMES
            ))
        })?,
        Some(_) => Rounding::HalfUp,
    };
    match &args[0] {
        Value::Int(n) => Ok(Value::Int(*n)),
        Value::Float(f) => {
            let decimal = BigDecimal::from_f64_shortest(*f)
                .ok_or_else(|| invalid_argument(format!("numeric.round cannot round {f}")))?;
            Ok(Value::Float(decimal.round_to_scale(places, mode).to_f64()))
        }
        Value::Num(num) => Ok(Value::num(num.round(places, mode))),
        other => Ok(other.clone()),
    }
}

fn scale(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(match &args[0] {
        Value::Num(num) => match &**num {
            Num::Decimal(value) | Num::LongDecimal(value) => i64::from(value.scale()),
            _ => 0,
        },
        _ => 0,
    }))
}

fn sign(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(match &args[0] {
        Value::Int(n) => i64::from(n.signum() as i32),
        Value::Float(f) if *f > 0.0 => 1,
        Value::Float(f) if *f < 0.0 => -1,
        Value::Num(num) => i64::from(num.signum()),
        _ => 0,
    }))
}

fn sqrt(_: Ctx, args: &[Value]) -> Result<Value> {
    let value = match &args[0] {
        Value::Int(n) => LongFloat::from_i64(*n),
        Value::Float(f) => LongFloat::from_f64(*f),
        Value::Num(num) => match Num::convert(NumKind::LongFloat, num)? {
            Num::LongFloat(value) => value,
            _ => LongFloat::ZERO,
        },
        _ => LongFloat::ZERO,
    };
    value
        .sqrt()
        .map(|root| Value::num(Num::LongFloat(root)))
        .ok_or_else(|| invalid_argument("numeric.sqrt needs a value that is not negative"))
}

fn isqrt(_: Ctx, args: &[Value]) -> Result<Value> {
    big_of(&args[0])
        .isqrt()
        .map(|root| Value::num(Num::LongInt(root)))
        .ok_or_else(|| invalid_argument("numeric.isqrt needs a value that is not negative"))
}

fn gcd(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::num(Num::LongInt(big_of(&args[0]).gcd(&big_of(&args[1])))))
}

fn pow_mod(_: Ctx, args: &[Value]) -> Result<Value> {
    let (base, exponent, modulus) = (big_of(&args[0]), big_of(&args[1]), big_of(&args[2]));
    if modulus.is_zero() {
        return Err(invalid_argument("numeric.pow_mod needs a modulus that is not zero"));
    }
    if exponent.is_negative() {
        return Err(invalid_argument("numeric.pow_mod needs an exponent that is not negative"));
    }
    base.pow_mod(&exponent, &modulus)
        .map(|result| Value::num(Num::LongInt(result)))
        .ok_or_else(|| invalid_argument("numeric.pow_mod could not compute the result"))
}

fn factorial(_: Ctx, args: &[Value]) -> Result<Value> {
    let n = match big_of(&args[0]).to_i64() {
        Some(n) if (0..=MAX_FACTORIAL).contains(&n) => n,
        _ => {
            return Err(invalid_argument(format!(
                "numeric.factorial needs a value from 0 to {MAX_FACTORIAL}"
            )))
        }
    };
    let mut result = BigInt::one();
    for factor in 2..=n as u64 {
        result = result.mul(&BigInt::from_u64(factor));
    }
    Ok(Value::num(Num::LongInt(result)))
}

fn digits(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(big_of(&args[0]).digit_count() as i64))
}
