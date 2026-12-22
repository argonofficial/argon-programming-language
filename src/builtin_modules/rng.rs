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

use super::{as_f64, as_i64, bytes_value, invalid_argument, param, text_value, ArgKind, Param};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::numeric::{BigInt, Num};
use crate::vm::{ArrayData, Value};
use rand::rngs::{OsRng, StdRng};
use rand::seq::SliceRandom;
use rand::{Rng, RngCore, SeedableRng};
use std::cell::RefCell;

pub(super) const INT_BOUNDS: &[Param] = &[param("min", ArgKind::Int), param("max", ArgKind::Int)];
pub(super) const FLOAT_BOUNDS: &[Param] = &[param("min", ArgKind::Number), param("max", ArgKind::Number)];
pub(super) const ARRAY: &[Param] = &[param("array", ArgKind::Array)];
pub(super) const ARRAY_COUNT: &[Param] = &[param("array", ArgKind::Array), param("count", ArgKind::Int)];
pub(super) const WEIGHTED: &[Param] = &[param("array", ArgKind::Array), param("weights", ArgKind::Array)];
pub(super) const GAUSS: &[Param] = &[param("mean", ArgKind::Number), param("deviation", ArgKind::Number)];
pub(super) const RATE: &[Param] = &[param("rate", ArgKind::Number)];
pub(super) const PROBABILITY: &[Param] = &[param("probability", ArgKind::Number)];
pub(super) const COUNT: &[Param] = &[param("count", ArgKind::Int)];
pub(super) const RANGE_STEP: &[Param] = &[
    param("start", ArgKind::Int),
    param("stop", ArgKind::Int),
    param("step", ArgKind::Int),
];
pub(super) const STRING: &[Param] = &[param("length", ArgKind::Int), param("alphabet", ArgKind::Text)];
pub(super) const LIMIT: &[Param] = &[param("limit", ArgKind::Integer)];
pub(super) const NONE: &[Param] = &[];

const MAX_ITEMS: i64 = 10_000_000;
const MAX_BYTES: i64 = 1 << 26;
const MAX_LONG_BITS: i64 = 1 << 20;
const DEFAULT_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

thread_local! {
    static GENERATOR: RefCell<StdRng> = RefCell::new(StdRng::from_entropy());
}

pub(super) fn with_generator(run: impl FnOnce(&mut dyn RngCore) -> Result<Value>) -> Result<Value> {
    GENERATOR.with(|generator| run(&mut *generator.borrow_mut()))
}

pub(super) fn seed_generator(seed: Option<u64>) {
    GENERATOR.with(|generator| {
        *generator.borrow_mut() = match seed {
            Some(seed) => StdRng::seed_from_u64(seed),
            None => StdRng::from_entropy(),
        };
    });
}

#[derive(Default)]
struct OsSource {
    failed: bool,
}

impl RngCore for OsSource {
    fn next_u32(&mut self) -> u32 {
        let mut bytes = [0u8; 4];
        self.fill_bytes(&mut bytes);
        u32::from_le_bytes(bytes)
    }

    fn next_u64(&mut self) -> u64 {
        let mut bytes = [0u8; 8];
        self.fill_bytes(&mut bytes);
        u64::from_le_bytes(bytes)
    }

    fn fill_bytes(&mut self, destination: &mut [u8]) {
        if self.try_fill_bytes(destination).is_err() {
            destination.fill(0);
        }
    }

    fn try_fill_bytes(&mut self, destination: &mut [u8]) -> std::result::Result<(), rand::Error> {
        let result = OsRng.try_fill_bytes(destination);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
}

pub(super) fn with_os_entropy(run: impl FnOnce(&mut dyn RngCore) -> Result<Value>) -> Result<Value> {
    let mut source = OsSource::default();
    let result = run(&mut source);
    if source.failed {
        return Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            "urandom: the operating system could not provide random bytes",
        ));
    }
    result
}

fn busy(module: &str, name: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidOperation,
        format!("{module}.{name}: the array is in use and cannot be accessed"),
    )
}

fn count_argument(module: &str, name: &str, value: &Value, limit: i64) -> Result<usize> {
    let count = as_i64(value);
    if (0..=limit).contains(&count) {
        Ok(count as usize)
    } else {
        Err(invalid_argument(format!(
            "{module}.{name} needs a count from 0 to {limit}, found {count}"
        )))
    }
}

fn items_of(module: &str, name: &str, value: &Value) -> Result<(Option<crate::ast::BaseType>, Vec<Value>)> {
    let Value::Array(array) = value else {
        return Ok((None, Vec::new()));
    };
    let data = array.try_borrow().map_err(|_| busy(module, name))?;
    Ok((data.elem, data.items.clone()))
}

fn array_of(elem: Option<crate::ast::BaseType>, items: Vec<Value>) -> Value {
    Value::Array(ArrayData::new_ref(elem, items))
}

pub(super) fn randint(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (min, max) = (as_i64(&args[0]), as_i64(&args[1]));
    if min > max {
        return Err(invalid_argument(format!(
            "{module}.randint needs min <= max, found min {min} and max {max}"
        )));
    }
    Ok(Value::Int(rng.gen_range(min..=max)))
}

pub(super) fn range(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (min, max) = (as_i64(&args[0]), as_i64(&args[1]));
    if min >= max {
        return Err(invalid_argument(format!(
            "{module}.range needs min < max (the range min..<max must not be empty), found min {min} and max {max}"
        )));
    }
    Ok(Value::Int(rng.gen_range(min..max)))
}

pub(super) fn random(rng: &mut dyn RngCore, _: &str, _: &[Value]) -> Result<Value> {
    Ok(Value::Float(rng.gen::<f64>()))
}

pub(super) fn uniform(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (min, max) = (as_f64(&args[0]), as_f64(&args[1]));
    if !min.is_finite() || !max.is_finite() {
        return Err(invalid_argument(format!(
            "{module}.uniform needs finite bounds, found min {min:?} and max {max:?}"
        )));
    }
    if min > max {
        return Err(invalid_argument(format!(
            "{module}.uniform needs min <= max, found min {min:?} and max {max:?}"
        )));
    }
    if !(max - min).is_finite() {
        return Err(invalid_argument(format!(
            "{module}.uniform: the range from {min:?} to {max:?} is too wide for a Float"
        )));
    }
    Ok(Value::Float(rng.gen_range(min..=max)))
}

pub(super) fn choice(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let Value::Array(array) = &args[0] else {
        return Ok(Value::Null);
    };
    let data = array.try_borrow().map_err(|_| busy(module, "choice"))?;
    data.items
        .choose(rng)
        .cloned()
        .ok_or_else(|| invalid_argument(format!("{module}.choice needs a non-empty array, found an empty one")))
}

pub(super) fn shuffle(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let Value::Array(array) = &args[0] else {
        return Ok(Value::Null);
    };
    array
        .try_borrow_mut()
        .map_err(|_| busy(module, "shuffle"))?
        .items
        .shuffle(rng);
    Ok(args[0].clone())
}

pub(super) fn shuffled(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (elem, mut items) = items_of(module, "shuffled", &args[0])?;
    items.shuffle(rng);
    Ok(array_of(elem, items))
}

pub(super) fn sample(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (elem, items) = items_of(module, "sample", &args[0])?;
    let count = count_argument(module, "sample", &args[1], MAX_ITEMS)?;
    if count > items.len() {
        return Err(invalid_argument(format!(
            "{module}.sample cannot take {count} items from an array of {}",
            items.len()
        )));
    }
    let picked = rand::seq::index::sample(rng, items.len(), count)
        .into_iter()
        .map(|index| items[index].clone())
        .collect();
    Ok(array_of(elem, picked))
}

pub(super) fn choices(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (elem, items) = items_of(module, "choices", &args[0])?;
    let count = count_argument(module, "choices", &args[1], MAX_ITEMS)?;
    if items.is_empty() && count > 0 {
        return Err(invalid_argument(format!(
            "{module}.choices needs a non-empty array, found an empty one"
        )));
    }
    let picked = (0..count).map(|_| items[rng.gen_range(0..items.len())].clone()).collect();
    Ok(array_of(elem, picked))
}

fn weight_of(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        Value::Num(num) => Some(num.to_f64()),
        _ => None,
    }
}

pub(super) fn weighted(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (_, items) = items_of(module, "weighted", &args[0])?;
    let (_, raw_weights) = items_of(module, "weighted", &args[1])?;
    if items.is_empty() {
        return Err(invalid_argument(format!(
            "{module}.weighted needs a non-empty array, found an empty one"
        )));
    }
    if items.len() != raw_weights.len() {
        return Err(invalid_argument(format!(
            "{module}.weighted needs one weight per item, found {} items and {} weights",
            items.len(),
            raw_weights.len()
        )));
    }
    let mut weights = Vec::with_capacity(raw_weights.len());
    for weight in &raw_weights {
        match weight_of(weight) {
            Some(w) if w.is_finite() && w >= 0.0 => weights.push(w),
            _ => {
                return Err(invalid_argument(format!(
                    "{module}.weighted needs weights that are finite numbers of at least 0, found {weight}"
                )))
            }
        }
    }
    let total: f64 = weights.iter().sum();
    if total.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !total.is_finite() {
        return Err(invalid_argument(format!(
            "{module}.weighted needs weights with a positive, finite sum"
        )));
    }
    let mut target = rng.gen_range(0.0..total);
    let mut last_positive = 0;
    for (index, weight) in weights.iter().enumerate() {
        if *weight > 0.0 {
            last_positive = index;
            if target < *weight {
                return Ok(items[index].clone());
            }
            target -= weight;
        }
    }
    Ok(items[last_positive].clone())
}

pub(super) fn gauss(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (mean, deviation) = (as_f64(&args[0]), as_f64(&args[1]));
    if !mean.is_finite() || !deviation.is_finite() || deviation < 0.0 {
        return Err(invalid_argument(format!(
            "{module}.gauss needs a finite mean and a finite deviation of at least 0, found {mean:?} and {deviation:?}"
        )));
    }
    let first = 1.0 - rng.gen::<f64>();
    let second = rng.gen::<f64>();
    let standard = (-2.0 * first.ln()).sqrt() * (std::f64::consts::TAU * second).cos();
    Ok(Value::Float(mean + deviation * standard))
}

pub(super) fn exponential(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let rate = as_f64(&args[0]);
    if !rate.is_finite() || rate <= 0.0 {
        return Err(invalid_argument(format!(
            "{module}.exponential needs a finite rate above 0, found {rate:?}"
        )));
    }
    Ok(Value::Float(-(1.0 - rng.gen::<f64>()).ln() / rate))
}

pub(super) fn chance(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let probability = as_f64(&args[0]);
    if !(0.0..=1.0).contains(&probability) {
        return Err(invalid_argument(format!(
            "{module}.chance needs a probability from 0 to 1, found {probability:?}"
        )));
    }
    Ok(Value::Bool(rng.gen::<f64>() < probability))
}

pub(super) fn bytes(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let count = count_argument(module, "bytes", &args[0], MAX_BYTES)?;
    let mut buffer = vec![0u8; count];
    rng.fill_bytes(&mut buffer);
    Ok(bytes_value(&buffer))
}

pub(super) fn bits(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let count = as_i64(&args[0]);
    if !(0..=63).contains(&count) {
        return Err(invalid_argument(format!(
            "{module}.bits needs a count from 0 to 63, found {count}"
        )));
    }
    let value = if count == 0 { 0 } else { rng.next_u64() >> (64 - count) };
    Ok(Value::Int(value as i64))
}

pub(super) fn randrange(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let (start, stop) = (as_i64(&args[0]), as_i64(&args[1]));
    let step = args.get(2).map_or(1, as_i64);
    if step == 0 {
        return Err(invalid_argument(format!("{module}.randrange needs a step that is not 0")));
    }
    let span = i128::from(stop) - i128::from(start);
    let count = if step > 0 {
        (span + i128::from(step) - 1) / i128::from(step)
    } else {
        (span + i128::from(step) + 1) / i128::from(step)
    };
    if count <= 0 {
        return Err(invalid_argument(format!(
            "{module}.randrange: the range from {start} to {stop} by {step} is empty"
        )));
    }
    let index = rng.gen_range(0..count);
    Ok(Value::Int((i128::from(start) + index * i128::from(step)) as i64))
}

pub(super) fn permutation(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let count = count_argument(module, "permutation", &args[0], MAX_ITEMS)?;
    let mut items: Vec<Value> = (0..count as i64).map(Value::Int).collect();
    items.shuffle(rng);
    Ok(array_of(Some(crate::ast::BaseType::Int), items))
}

pub(super) fn string(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let length = count_argument(module, "string", &args[0], MAX_BYTES)?;
    let alphabet: Vec<char> = match args.get(1) {
        Some(Value::Str(text)) => text.chars().collect(),
        _ => DEFAULT_ALPHABET.chars().collect(),
    };
    if alphabet.is_empty() {
        return Err(invalid_argument(format!("{module}.string needs an alphabet that is not empty")));
    }
    let text: String = (0..length).map(|_| alphabet[rng.gen_range(0..alphabet.len())]).collect();
    Ok(text_value(text))
}

fn random_bits(rng: &mut dyn RngCore, bits: u64) -> BigInt {
    if bits == 0 {
        return BigInt::zero();
    }
    let mut buffer = vec![0u8; ((bits + 7) / 8) as usize];
    rng.fill_bytes(&mut buffer);
    let excess = buffer.len() as u64 * 8 - bits;
    buffer[0] &= 0xFFu8 >> excess;
    BigInt::from_bytes_be(&buffer, false)
}

pub(super) fn longint(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let bits = as_i64(&args[0]);
    if !(0..=MAX_LONG_BITS).contains(&bits) {
        return Err(invalid_argument(format!(
            "{module}.longint needs bits from 0 to {MAX_LONG_BITS}, found {bits}"
        )));
    }
    Ok(Value::num(Num::LongInt(random_bits(rng, bits as u64))))
}

pub(super) fn longint_below(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let limit = match &args[0] {
        Value::Int(n) => BigInt::from_i64(*n),
        Value::Num(num) => match &**num {
            Num::LongInt(value) => value.clone(),
            _ => BigInt::zero(),
        },
        _ => BigInt::zero(),
    };
    if limit.signum() <= 0 {
        return Err(invalid_argument(format!(
            "{module}.longint_below needs a limit above 0, found {limit}"
        )));
    }
    if limit.bit_length() > MAX_LONG_BITS as u64 {
        return Err(invalid_argument(format!(
            "{module}.longint_below needs a limit of at most {MAX_LONG_BITS} bits"
        )));
    }
    loop {
        let candidate = random_bits(rng, limit.bit_length());
        if candidate < limit {
            return Ok(Value::num(Num::LongInt(candidate)));
        }
    }
}

fn hex_digits(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(DIGITS[usize::from(byte >> 4)] as char);
        text.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    text
}

pub(super) fn hex(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let count = count_argument(module, "hex", &args[0], MAX_BYTES)?;
    let mut buffer = vec![0u8; count];
    rng.fill_bytes(&mut buffer);
    Ok(text_value(hex_digits(&buffer)))
}

pub(super) fn token(rng: &mut dyn RngCore, module: &str, args: &[Value]) -> Result<Value> {
    let count = count_argument(module, "token", &args[0], MAX_BYTES)?;
    let mut buffer = vec![0u8; count];
    rng.fill_bytes(&mut buffer);
    let encoded = super::builtin_encoding::base64_encode_bytes(&buffer);
    let url_safe: String = encoded
        .chars()
        .filter(|c| *c != '=')
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    Ok(text_value(url_safe))
}

pub(super) fn uuid4(rng: &mut dyn RngCore, _: &str, _: &[Value]) -> Result<Value> {
    let mut buffer = [0u8; 16];
    rng.fill_bytes(&mut buffer);
    buffer[6] = (buffer[6] & 0x0F) | 0x40;
    buffer[8] = (buffer[8] & 0x3F) | 0x80;
    let hex = hex_digits(&buffer);
    Ok(text_value(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )))
}

macro_rules! generator_functions {
    ($module:literal, $with:path; $($name:ident),* $(,)?) => {
        $(
            fn $name(_: &mut super::NativeContext<'_>, args: &[crate::vm::Value]) -> crate::errors::Result<crate::vm::Value> {
                $with(|rng| super::rng::$name(rng, $module, args))
            }
        )*
    };
}

pub(super) use generator_functions;
