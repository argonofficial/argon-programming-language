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
    as_f64, as_i64, bytes_arg, bytes_value, invalid_argument, native, native_with_optional, param, text_value, ArgKind,
    BuiltinModule, NativeContext, Param, ResultType,
};
use crate::ast::{BaseType, Type};
use crate::errors::Result;
use crate::numeric::{BigInt, Num};
use crate::vm::Value;

const INT: &[Param] = &[param("n", ArgKind::Int)];
const INT_PAIR: &[Param] = &[param("a", ArgKind::Int), param("b", ArgKind::Int)];
const SHIFT: &[Param] = &[param("n", ArgKind::Int), param("count", ArgKind::Int)];
const ROTATE: &[Param] = &[
    param("n", ArgKind::Int),
    param("count", ArgKind::Int),
    param("bits", ArgKind::Int),
];
const BIT: &[Param] = &[param("n", ArgKind::Int), param("index", ArgKind::Int)];
const SET_BIT: &[Param] = &[
    param("n", ArgKind::Int),
    param("index", ArgKind::Int),
    param("on", ArgKind::Bool),
];
const MASK: &[Param] = &[param("bits", ArgKind::Int)];
const BSWAP: &[Param] = &[param("n", ArgKind::Int), param("size", ArgKind::Int)];
const TO_BYTES: &[Param] = &[
    param("n", ArgKind::Integer),
    param("size", ArgKind::Int),
    param("order", ArgKind::Text),
];
const FROM_BYTES: &[Param] = &[
    param("bytes", ArgKind::Array),
    param("signed", ArgKind::Bool),
    param("order", ArgKind::Text),
];
const FROM_FLOAT: &[Param] = &[
    param("x", ArgKind::Number),
    param("size", ArgKind::Int),
    param("order", ArgKind::Text),
];
const TO_FLOAT: &[Param] = &[param("bytes", ArgKind::Array), param("order", ArgKind::Text)];
const BYTES: &[Param] = &[param("bytes", ArgKind::Array)];
const BYTES_PAIR: &[Param] = &[param("a", ArgKind::Array), param("b", ArgKind::Array)];
const TO_BINARY: &[Param] = &[param("n", ArgKind::Int), param("width", ArgKind::Int)];
const FROM_BINARY: &[Param] = &[param("text", ArgKind::Text), param("signed", ArgKind::Bool)];

const BYTE_ARRAY: Type = Type::ArrayOf(BaseType::Int);
const MAX_BYTES: i64 = 65_536;

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "binary",
    functions: &[
        native("band", INT_PAIR, ResultType::Fixed(Type::Int), band),
        native("bor", INT_PAIR, ResultType::Fixed(Type::Int), bor),
        native("bxor", INT_PAIR, ResultType::Fixed(Type::Int), bxor),
        native("bnot", INT, ResultType::Fixed(Type::Int), bnot),
        native("shl", SHIFT, ResultType::Fixed(Type::Int), shl),
        native("shr", SHIFT, ResultType::Fixed(Type::Int), shr),
        native("ushr", SHIFT, ResultType::Fixed(Type::Int), ushr),
        native_with_optional("rotl", ROTATE, 2, ResultType::Fixed(Type::Int), rotl),
        native_with_optional("rotr", ROTATE, 2, ResultType::Fixed(Type::Int), rotr),
        native("popcount", INT, ResultType::Fixed(Type::Int), popcount),
        native("leading_zeros", INT, ResultType::Fixed(Type::Int), leading_zeros),
        native("trailing_zeros", INT, ResultType::Fixed(Type::Int), trailing_zeros),
        native("bit_length", INT, ResultType::Fixed(Type::Int), bit_length),
        native("get_bit", BIT, ResultType::Fixed(Type::Bool), get_bit),
        native_with_optional("set_bit", SET_BIT, 2, ResultType::Fixed(Type::Int), set_bit),
        native("mask", MASK, ResultType::Fixed(Type::Int), mask),
        native_with_optional("bswap", BSWAP, 1, ResultType::Fixed(Type::Int), bswap),
        native_with_optional("to_bytes", TO_BYTES, 2, ResultType::Fixed(BYTE_ARRAY), to_bytes),
        native_with_optional("from_bytes", FROM_BYTES, 1, ResultType::Fixed(Type::Int), from_bytes),
        native_with_optional("from_bytes_long", FROM_BYTES, 1, ResultType::Fixed(Type::LongInt), from_bytes_long),
        native_with_optional("from_float", FROM_FLOAT, 1, ResultType::Fixed(BYTE_ARRAY), from_float),
        native_with_optional("to_float", TO_FLOAT, 1, ResultType::Fixed(Type::Float), to_float),
        native("bytes_and", BYTES_PAIR, ResultType::Fixed(BYTE_ARRAY), bytes_and),
        native("bytes_or", BYTES_PAIR, ResultType::Fixed(BYTE_ARRAY), bytes_or),
        native("bytes_xor", BYTES_PAIR, ResultType::Fixed(BYTE_ARRAY), bytes_xor),
        native("bytes_not", BYTES, ResultType::Fixed(BYTE_ARRAY), bytes_not),
        native_with_optional("to_binary", TO_BINARY, 1, ResultType::Fixed(Type::String), to_binary),
        native_with_optional("from_binary", FROM_BINARY, 1, ResultType::Fixed(Type::Int), from_binary),
        native("crc32", BYTES, ResultType::Fixed(Type::Int), crc32),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn band(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(as_i64(&args[0]) & as_i64(&args[1])))
}

fn bor(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(as_i64(&args[0]) | as_i64(&args[1])))
}

fn bxor(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(as_i64(&args[0]) ^ as_i64(&args[1])))
}

fn bnot(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(!as_i64(&args[0])))
}

fn shift_count(name: &str, value: &Value) -> Result<u32> {
    let count = as_i64(value);
    u32::try_from(count)
        .ok()
        .filter(|count| *count < 64)
        .ok_or_else(|| invalid_argument(format!("binary.{name} needs a count from 0 to 63, found {count}")))
}

fn shl(_: Ctx, args: &[Value]) -> Result<Value> {
    let count = shift_count("shl", &args[1])?;
    Ok(Value::Int(((as_i64(&args[0]) as u64) << count) as i64))
}

fn shr(_: Ctx, args: &[Value]) -> Result<Value> {
    let count = shift_count("shr", &args[1])?;
    Ok(Value::Int(as_i64(&args[0]) >> count))
}

fn ushr(_: Ctx, args: &[Value]) -> Result<Value> {
    let count = shift_count("ushr", &args[1])?;
    Ok(Value::Int(((as_i64(&args[0]) as u64) >> count) as i64))
}

fn width_mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

fn rotation_width(name: &str, args: &[Value]) -> Result<u32> {
    match args.get(2) {
        None => Ok(64),
        Some(value) => {
            let bits = as_i64(value);
            u32::try_from(bits)
                .ok()
                .filter(|bits| (1..=64).contains(bits))
                .ok_or_else(|| invalid_argument(format!("binary.{name} needs bits from 1 to 64, found {bits}")))
        }
    }
}

fn rotate(name: &str, args: &[Value], left: bool) -> Result<Value> {
    let bits = rotation_width(name, args)?;
    let mask = width_mask(bits);
    let value = as_i64(&args[0]) as u64 & mask;
    let count = as_i64(&args[1]).rem_euclid(i64::from(bits)) as u32;
    let count = if left { count } else { (bits - count) % bits };
    let rotated = if count == 0 {
        value
    } else {
        ((value << count) | (value >> (bits - count))) & mask
    };
    Ok(Value::Int(rotated as i64))
}

fn rotl(_: Ctx, args: &[Value]) -> Result<Value> {
    rotate("rotl", args, true)
}

fn rotr(_: Ctx, args: &[Value]) -> Result<Value> {
    rotate("rotr", args, false)
}

fn popcount(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(i64::from((as_i64(&args[0]) as u64).count_ones())))
}

fn leading_zeros(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(i64::from((as_i64(&args[0]) as u64).leading_zeros())))
}

fn trailing_zeros(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(i64::from((as_i64(&args[0]) as u64).trailing_zeros())))
}

fn bit_length(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Int(i64::from(64 - as_i64(&args[0]).unsigned_abs().leading_zeros())))
}

fn get_bit(_: Ctx, args: &[Value]) -> Result<Value> {
    let index = shift_count("get_bit", &args[1])?;
    Ok(Value::Bool((as_i64(&args[0]) as u64) >> index & 1 == 1))
}

fn set_bit(_: Ctx, args: &[Value]) -> Result<Value> {
    let index = shift_count("set_bit", &args[1])?;
    let on = !matches!(args.get(2), Some(Value::Bool(false)));
    let value = as_i64(&args[0]) as u64;
    let bit = 1u64 << index;
    Ok(Value::Int(if on { value | bit } else { value & !bit } as i64))
}

fn mask(_: Ctx, args: &[Value]) -> Result<Value> {
    let bits = as_i64(&args[0]);
    match u32::try_from(bits) {
        Ok(bits) if bits <= 64 => Ok(Value::Int(width_mask(bits) as i64)),
        _ => Err(invalid_argument(format!("binary.mask needs bits from 0 to 64, found {bits}"))),
    }
}

fn bswap(_: Ctx, args: &[Value]) -> Result<Value> {
    let size = match args.get(1) {
        None => 8,
        Some(value) => as_i64(value),
    };
    if !(1..=8).contains(&size) {
        return Err(invalid_argument(format!("binary.bswap needs a size from 1 to 8 bytes, found {size}")));
    }
    let bytes = (as_i64(&args[0]) as u64).to_be_bytes();
    let mut low: Vec<u8> = bytes[8 - size as usize..].to_vec();
    low.reverse();
    let mut padded = [0u8; 8];
    padded[8 - size as usize..].copy_from_slice(&low);
    Ok(Value::Int(u64::from_be_bytes(padded) as i64))
}

fn little_endian(name: &str, value: Option<&Value>) -> Result<bool> {
    match value {
        None => Ok(false),
        Some(Value::Str(order)) => match &**order {
            "big" => Ok(false),
            "little" => Ok(true),
            other => Err(invalid_argument(format!(
                "binary.{name}: the byte order must be \"big\" or \"little\", found \"{other}\""
            ))),
        },
        Some(_) => Ok(false),
    }
}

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

fn to_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let size = as_i64(&args[1]);
    if !(1..=MAX_BYTES).contains(&size) {
        return Err(invalid_argument(format!(
            "binary.to_bytes needs a size from 1 to {MAX_BYTES} bytes, found {size}"
        )));
    }
    let little = little_endian("to_bytes", args.get(2))?;
    let value = big_of(&args[0]);
    let bits = size as u64 * 8;
    let modulus = BigInt::one().shift_left(bits);
    let upper = modulus.sub(&BigInt::one());
    let lower = BigInt::one().shift_left(bits - 1).negated();
    if value > upper || value < lower {
        return Err(invalid_argument(format!(
            "binary.to_bytes: {value} does not fit in {size} byte{}",
            if size == 1 { "" } else { "s" }
        )));
    }
    let encoded = if value.is_negative() { modulus.add(&value) } else { value };
    let magnitude = encoded.to_bytes_be();
    let mut bytes = vec![0u8; size as usize - magnitude.len()];
    bytes.extend_from_slice(&magnitude);
    if little {
        bytes.reverse();
    }
    Ok(bytes_value(&bytes))
}

fn decode_bytes(name: &str, args: &[Value]) -> Result<(Vec<u8>, bool)> {
    let mut bytes = bytes_arg(&args[0], &format!("binary.{name}"))?;
    let signed = matches!(args.get(1), Some(Value::Bool(true)));
    if little_endian(name, args.get(2))? {
        bytes.reverse();
    }
    Ok((bytes, signed))
}

fn from_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let (bytes, signed) = decode_bytes("from_bytes", args)?;
    if bytes.len() > 8 {
        return Err(invalid_argument(format!(
            "binary.from_bytes reads at most 8 bytes, found {}: use binary.from_bytes_long",
            bytes.len()
        )));
    }
    let value = bytes.iter().fold(0u64, |total, &byte| (total << 8) | u64::from(byte));
    if signed && !bytes.is_empty() && bytes[0] & 0x80 != 0 {
        let signed_value = if bytes.len() == 8 {
            value as i64
        } else {
            value as i64 - (1i64 << (bytes.len() * 8))
        };
        return Ok(Value::Int(signed_value));
    }
    i64::try_from(value)
        .map(Value::Int)
        .map_err(|_| invalid_argument("binary.from_bytes: the value does not fit in an Int; use signed true or binary.from_bytes_long"))
}

fn from_bytes_long(_: Ctx, args: &[Value]) -> Result<Value> {
    let (bytes, signed) = decode_bytes("from_bytes_long", args)?;
    let value = BigInt::from_bytes_be(&bytes, false);
    let value = if signed && !bytes.is_empty() && bytes[0] & 0x80 != 0 {
        value.sub(&BigInt::one().shift_left(bytes.len() as u64 * 8))
    } else {
        value
    };
    Ok(Value::num(Num::LongInt(value)))
}

fn from_float(_: Ctx, args: &[Value]) -> Result<Value> {
    let value = as_f64(&args[0]);
    let size = args.get(1).map_or(8, as_i64);
    let little = little_endian("from_float", args.get(2))?;
    let mut bytes = match size {
        8 => value.to_be_bytes().to_vec(),
        4 => {
            let narrowed = value as f32;
            if !narrowed.is_finite() {
                return Err(invalid_argument(format!("binary.from_float: {value:?} is too large for 4 bytes")));
            }
            narrowed.to_be_bytes().to_vec()
        }
        other => {
            return Err(invalid_argument(format!("binary.from_float needs a size of 4 or 8 bytes, found {other}")))
        }
    };
    if little {
        bytes.reverse();
    }
    Ok(bytes_value(&bytes))
}

fn to_float(_: Ctx, args: &[Value]) -> Result<Value> {
    let mut bytes = bytes_arg(&args[0], "binary.to_float")?;
    if little_endian("to_float", args.get(1))? {
        bytes.reverse();
    }
    let value = match bytes.len() {
        8 => f64::from_be_bytes(bytes.as_slice().try_into().unwrap_or([0; 8])),
        4 => f64::from(f32::from_be_bytes(bytes.as_slice().try_into().unwrap_or([0; 4]))),
        other => {
            return Err(invalid_argument(format!(
                "binary.to_float needs 4 or 8 bytes, found {other}"
            )))
        }
    };
    if value.is_finite() {
        Ok(Value::Float(value))
    } else {
        Err(invalid_argument("binary.to_float: the bytes encode a NaN or an infinity"))
    }
}

fn combine(name: &str, args: &[Value], apply: fn(u8, u8) -> u8) -> Result<Value> {
    let function = format!("binary.{name}");
    let (a, b) = (bytes_arg(&args[0], &function)?, bytes_arg(&args[1], &function)?);
    if a.len() != b.len() {
        return Err(invalid_argument(format!(
            "{function} needs two arrays of the same length, found {} and {}",
            a.len(),
            b.len()
        )));
    }
    let result: Vec<u8> = a.iter().zip(&b).map(|(&x, &y)| apply(x, y)).collect();
    Ok(bytes_value(&result))
}

fn bytes_and(_: Ctx, args: &[Value]) -> Result<Value> {
    combine("bytes_and", args, |x, y| x & y)
}

fn bytes_or(_: Ctx, args: &[Value]) -> Result<Value> {
    combine("bytes_or", args, |x, y| x | y)
}

fn bytes_xor(_: Ctx, args: &[Value]) -> Result<Value> {
    combine("bytes_xor", args, |x, y| x ^ y)
}

fn bytes_not(_: Ctx, args: &[Value]) -> Result<Value> {
    let bytes = bytes_arg(&args[0], "binary.bytes_not")?;
    let result: Vec<u8> = bytes.iter().map(|byte| !byte).collect();
    Ok(bytes_value(&result))
}

fn to_binary(_: Ctx, args: &[Value]) -> Result<Value> {
    let value = as_i64(&args[0]);
    let width = args.get(1).map_or(0, as_i64);
    if !(0..=64).contains(&width) {
        return Err(invalid_argument(format!("binary.to_binary needs a width from 0 to 64, found {width}")));
    }
    let width = width as u32;
    let pattern = value as u64;
    if width == 0 {
        let digits = if value < 0 { format!("{pattern:b}") } else { format!("{value:b}") };
        return Ok(text_value(digits));
    }
    let signed_fits = width == 64 || (value >= -(1i64 << (width - 1)) && value < (1i64 << (width - 1)));
    let unsigned_fits = value >= 0 && (width == 64 || pattern < (1u64 << width));
    if !signed_fits && !unsigned_fits {
        return Err(invalid_argument(format!(
            "binary.to_binary: {value} does not fit in {width} bits"
        )));
    }
    let digits = format!("{:b}", pattern & width_mask(width));
    Ok(text_value(format!("{digits:0>width$}", width = width as usize)))
}

fn from_binary(_: Ctx, args: &[Value]) -> Result<Value> {
    let Value::Str(source) = &args[0] else {
        return Ok(Value::Null);
    };
    let signed = matches!(args.get(1), Some(Value::Bool(true)));
    let trimmed = source.trim();
    let digits = trimmed.strip_prefix("0b").or_else(|| trimmed.strip_prefix("0B")).unwrap_or(trimmed);
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    if digits.is_empty() || !digits.chars().all(|c| c == '0' || c == '1') {
        return Err(invalid_argument(format!(
            "binary.from_binary cannot read \"{source}\": expected only the digits 0 and 1"
        )));
    }
    if digits.len() > 64 {
        return Err(invalid_argument("binary.from_binary reads at most 64 bits"));
    }
    let pattern = u64::from_str_radix(&digits, 2).unwrap_or(0);
    if signed {
        let width = digits.len() as u32;
        let negative = digits.starts_with('1');
        let value = if negative && width < 64 { pattern | (u64::MAX << width) } else { pattern };
        return Ok(Value::Int(value as i64));
    }
    i64::try_from(pattern)
        .map(Value::Int)
        .map_err(|_| invalid_argument("binary.from_binary: the value does not fit in an Int; pass signed true to read a 64-bit pattern"))
}

fn crc32(_: Ctx, args: &[Value]) -> Result<Value> {
    let bytes = bytes_arg(&args[0], "binary.crc32")?;
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    Ok(Value::Int(i64::from(!crc)))
}
