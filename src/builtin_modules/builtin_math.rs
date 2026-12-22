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
    as_f64, as_i64, invalid_argument, param, ArgKind, BuiltinModule, NativeConst, NativeContext,
    NativeFn, NativeImpl, Param, ResultType,
};
use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::Value;

const NUMBER: &[Param] = &[param("x", ArgKind::Number)];
const NUMBER_PAIR: &[Param] = &[param("a", ArgKind::Number), param("b", ArgKind::Number)];
const POWER: &[Param] = &[param("x", ArgKind::Number), param("exponent", ArgKind::Number)];
const ATAN2: &[Param] = &[param("y", ArgKind::Number), param("x", ArgKind::Number)];
const INT: &[Param] = &[param("x", ArgKind::Int)];
const INT_PAIR: &[Param] = &[param("a", ArgKind::Int), param("b", ArgKind::Int)];

const fn function(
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

const FLOAT: ResultType = ResultType::Fixed(Type::Float);
const INTEGER: ResultType = ResultType::Fixed(Type::Int);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "math",
    functions: &[
        function("abs", NUMBER, ResultType::SameAsFirst, abs),
        function("sqrt", NUMBER, FLOAT, sqrt),
        function("pow", POWER, ResultType::Fixed(Type::Any), pow),
        function("floor", NUMBER, INTEGER, floor),
        function("ceil", NUMBER, INTEGER, ceil),
        function("round", NUMBER, INTEGER, round),
        function("trunc", NUMBER, INTEGER, trunc),
        function("sign", NUMBER, INTEGER, sign),
        function("sin", NUMBER, FLOAT, sin),
        function("cos", NUMBER, FLOAT, cos),
        function("tan", NUMBER, FLOAT, tan),
        function("asin", NUMBER, FLOAT, asin),
        function("acos", NUMBER, FLOAT, acos),
        function("atan", NUMBER, FLOAT, atan),
        function("atan2", ATAN2, FLOAT, atan2),
        function("sinh", NUMBER, FLOAT, sinh),
        function("cosh", NUMBER, FLOAT, cosh),
        function("tanh", NUMBER, FLOAT, tanh),
        function("log", NUMBER, FLOAT, log),
        function("log10", NUMBER, FLOAT, log10),
        function("log2", NUMBER, FLOAT, log2),
        function("exp", NUMBER, FLOAT, exp),
        function("factorial", INT, INTEGER, factorial),
        function("gcd", INT_PAIR, INTEGER, gcd),
        function("lcm", INT_PAIR, INTEGER, lcm),
        function("min", NUMBER_PAIR, ResultType::Numeric, min),
        function("max", NUMBER_PAIR, ResultType::Numeric, max),
    ],
    constants: &[
        NativeConst { name: "PI", value: std::f64::consts::PI },
        NativeConst { name: "E", value: std::f64::consts::E },
        NativeConst { name: "TAU", value: std::f64::consts::TAU },
        NativeConst { name: "INFINITY", value: f64::INFINITY },
        NativeConst { name: "NAN", value: f64::NAN },
    ],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn real(name: &str, inputs: &[f64], result: f64) -> Result<Value> {
    if result.is_finite() || inputs.iter().any(|input| !input.is_finite()) {
        return Ok(Value::Float(result));
    }
    if result.is_nan() {
        let shown: Vec<String> = inputs.iter().map(|v| format!("{v:?}")).collect();
        Err(invalid_argument(format!(
            "math.{name}({}) is not a real number",
            shown.join(", ")
        )))
    } else {
        Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            format!("the result of math.{name} is too large for a Float"),
        ))
    }
}

fn unary(name: &str, args: &[Value], apply: fn(f64) -> f64) -> Result<Value> {
    let x = as_f64(&args[0]);
    real(name, &[x], apply(x))
}

fn restricted(
    name: &str,
    args: &[Value],
    valid: fn(f64) -> bool,
    requirement: &str,
    apply: fn(f64) -> f64,
) -> Result<Value> {
    let x = as_f64(&args[0]);
    if !x.is_nan() && !valid(x) {
        return Err(invalid_argument(format!(
            "math.{name} needs {requirement}, found {x:?}"
        )));
    }
    real(name, &[x], apply(x))
}

fn abs(_: Ctx, args: &[Value]) -> Result<Value> {
    match &args[0] {
        Value::Int(n) => n.checked_abs().map(Value::Int).ok_or_else(|| {
            ArgonError::new(ErrorKind::IntegerOverflow, "integer overflow in 'math.abs'")
        }),
        other => Ok(Value::Float(as_f64(other).abs())),
    }
}

fn sqrt(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("sqrt", args, |x| x >= 0.0, "a number that is not negative", f64::sqrt)
}

fn pow(_: Ctx, args: &[Value]) -> Result<Value> {
    if let (Value::Int(base), Value::Int(exponent)) = (&args[0], &args[1]) {
        if *exponent >= 0 {
            let result = match u32::try_from(*exponent) {
                Ok(e) => base.checked_pow(e),
                Err(_) => match *base {
                    0 | 1 => Some(*base),
                    -1 => Some(if exponent % 2 == 0 { 1 } else { -1 }),
                    _ => None,
                },
            };
            return result.map(Value::Int).ok_or_else(|| {
                ArgonError::new(ErrorKind::IntegerOverflow, "integer overflow in 'math.pow'")
            });
        }
    }
    let (x, y) = (as_f64(&args[0]), as_f64(&args[1]));
    real("pow", &[x, y], x.powf(y))
}

fn rounding(name: &str, args: &[Value], apply: fn(f64) -> f64) -> Result<Value> {
    match &args[0] {
        Value::Float(f) => {
            let rounded = apply(*f);
            if rounded.is_finite() && rounded >= -9_223_372_036_854_775_808.0 && rounded < 9_223_372_036_854_775_808.0 {
                Ok(Value::Int(rounded as i64))
            } else {
                Err(ArgonError::new(
                    ErrorKind::InvalidConversion,
                    format!("math.{name} of {f:?} does not fit in an Int"),
                ))
            }
        }
        other => Ok(other.clone()),
    }
}

fn floor(_: Ctx, args: &[Value]) -> Result<Value> {
    rounding("floor", args, f64::floor)
}

fn ceil(_: Ctx, args: &[Value]) -> Result<Value> {
    rounding("ceil", args, f64::ceil)
}

fn round(_: Ctx, args: &[Value]) -> Result<Value> {
    rounding("round", args, f64::round)
}

fn trunc(_: Ctx, args: &[Value]) -> Result<Value> {
    rounding("trunc", args, f64::trunc)
}

fn sign(_: Ctx, args: &[Value]) -> Result<Value> {
    match &args[0] {
        Value::Int(n) => Ok(Value::Int(n.signum())),
        other => {
            let x = as_f64(other);
            if x.is_nan() {
                Err(invalid_argument("math.sign of NaN is undefined"))
            } else if x == 0.0 {
                Ok(Value::Int(0))
            } else {
                Ok(Value::Int(if x > 0.0 { 1 } else { -1 }))
            }
        }
    }
}

fn sin(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("sin", args, f64::sin)
}

fn cos(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("cos", args, f64::cos)
}

fn tan(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("tan", args, f64::tan)
}

fn asin(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("asin", args, |x| (-1.0..=1.0).contains(&x), "a number from -1 to 1", f64::asin)
}

fn acos(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("acos", args, |x| (-1.0..=1.0).contains(&x), "a number from -1 to 1", f64::acos)
}

fn atan(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("atan", args, f64::atan)
}

fn atan2(_: Ctx, args: &[Value]) -> Result<Value> {
    let (y, x) = (as_f64(&args[0]), as_f64(&args[1]));
    real("atan2", &[y, x], y.atan2(x))
}

fn sinh(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("sinh", args, f64::sinh)
}

fn cosh(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("cosh", args, f64::cosh)
}

fn tanh(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("tanh", args, f64::tanh)
}

fn log(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("log", args, |x| x > 0.0, "a number greater than 0", f64::ln)
}

fn log10(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("log10", args, |x| x > 0.0, "a number greater than 0", f64::log10)
}

fn log2(_: Ctx, args: &[Value]) -> Result<Value> {
    restricted("log2", args, |x| x > 0.0, "a number greater than 0", f64::log2)
}

fn exp(_: Ctx, args: &[Value]) -> Result<Value> {
    unary("exp", args, f64::exp)
}

fn factorial(_: Ctx, args: &[Value]) -> Result<Value> {
    let n = as_i64(&args[0]);
    if n < 0 {
        return Err(invalid_argument(format!(
            "math.factorial needs an Int that is not negative, found {n}"
        )));
    }
    let mut result: i64 = 1;
    for factor in 2..=n {
        result = result.checked_mul(factor).ok_or_else(|| {
            ArgonError::new(
                ErrorKind::IntegerOverflow,
                format!("integer overflow in 'math.factorial': {n}! does not fit in an Int (the largest is 20!)"),
            )
        })?;
    }
    Ok(Value::Int(result))
}

fn gcd_of(a: u64, b: u64) -> u64 {
    let (mut a, mut b) = (a, b);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn int_result(name: &str, value: i128) -> Result<Value> {
    i64::try_from(value).map(Value::Int).map_err(|_| {
        ArgonError::new(
            ErrorKind::IntegerOverflow,
            format!("integer overflow in 'math.{name}'"),
        )
    })
}

fn gcd(_: Ctx, args: &[Value]) -> Result<Value> {
    let (a, b) = (as_i64(&args[0]), as_i64(&args[1]));
    int_result("gcd", i128::from(gcd_of(a.unsigned_abs(), b.unsigned_abs())))
}

fn lcm(_: Ctx, args: &[Value]) -> Result<Value> {
    let (a, b) = (as_i64(&args[0]), as_i64(&args[1]));
    let (x, y) = (a.unsigned_abs(), b.unsigned_abs());
    if x == 0 || y == 0 {
        return Ok(Value::Int(0));
    }
    int_result("lcm", i128::from(x / gcd_of(x, y)) * i128::from(y))
}

fn extreme(args: &[Value], want_min: bool) -> Result<Value> {
    if let (Value::Int(a), Value::Int(b)) = (&args[0], &args[1]) {
        return Ok(Value::Int(if want_min { *a.min(b) } else { *a.max(b) }));
    }
    let (a, b) = (as_f64(&args[0]), as_f64(&args[1]));
    let picked = if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if want_min {
        a.min(b)
    } else {
        a.max(b)
    };
    Ok(Value::Float(picked))
}

fn min(_: Ctx, args: &[Value]) -> Result<Value> {
    extreme(args, true)
}

fn max(_: Ctx, args: &[Value]) -> Result<Value> {
    extreme(args, false)
}
