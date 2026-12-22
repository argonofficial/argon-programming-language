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

use super::{as_f64, param, ArgKind, BuiltinModule, NativeContext, NativeFn, NativeImpl, Param, ResultType};
use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::Value;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const AMOUNT: &[Param] = &[param("n", ArgKind::Number)];
const DURATION: &[Param] = &[param("duration", ArgKind::Number)];
const START: &[Param] = &[param("start", ArgKind::Number)];
const NONE: &[Param] = &[];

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

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "timer",
    functions: &[
        function("seconds", AMOUNT, ResultType::Fixed(Type::Null), seconds),
        function("milliseconds", AMOUNT, ResultType::Fixed(Type::Null), milliseconds),
        function("microseconds", AMOUNT, ResultType::Fixed(Type::Null), microseconds),
        function("sleep", DURATION, ResultType::Fixed(Type::Null), sleep),
        function("now", NONE, ResultType::Fixed(Type::Float), now),
        function("elapsed", START, ResultType::Fixed(Type::Float), elapsed),
        function("timestamp", NONE, ResultType::Fixed(Type::Float), timestamp),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

fn monotonic_seconds() -> f64 {
    epoch().elapsed().as_secs_f64()
}

fn duration(function: &str, amount: &Value, unit_seconds: f64) -> Result<Duration> {
    let amount = as_f64(amount);
    if !amount.is_finite() || amount < 0.0 {
        return Err(super::invalid_argument(format!(
            "timer.{function} needs a finite number that is not negative, found {amount:?}"
        )));
    }
    Duration::try_from_secs_f64(amount * unit_seconds).map_err(|_| {
        super::invalid_argument(format!("timer.{function}: {amount:?} is too long a time"))
    })
}

fn wait(context: Ctx, time: Duration) -> Result<Value> {
    context.out.flush()?;
    let deadline = Instant::now().checked_add(time).ok_or_else(|| {
        super::invalid_argument("timer: the time to wait is too long")
    })?;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(Value::Null);
        }
        std::thread::sleep(remaining);
    }
}

fn seconds(context: Ctx, args: &[Value]) -> Result<Value> {
    let time = duration("seconds", &args[0], 1.0)?;
    wait(context, time)
}

fn milliseconds(context: Ctx, args: &[Value]) -> Result<Value> {
    let time = duration("milliseconds", &args[0], 1e-3)?;
    wait(context, time)
}

fn microseconds(context: Ctx, args: &[Value]) -> Result<Value> {
    let time = duration("microseconds", &args[0], 1e-6)?;
    wait(context, time)
}

fn sleep(context: Ctx, args: &[Value]) -> Result<Value> {
    let time = duration("sleep", &args[0], 1.0)?;
    wait(context, time)
}

fn now(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(Value::Float(monotonic_seconds()))
}

fn elapsed(_: Ctx, args: &[Value]) -> Result<Value> {
    let start = as_f64(&args[0]);
    let current = monotonic_seconds();
    if !start.is_finite() || start < 0.0 || start > current {
        return Err(super::invalid_argument(format!(
            "timer.elapsed needs a value returned by timer.now(), found {start:?}"
        )));
    }
    Ok(Value::Float(current - start))
}

fn timestamp(_: Ctx, _: &[Value]) -> Result<Value> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| Value::Float(since.as_secs_f64()))
        .map_err(|error| {
            ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("timer.timestamp: the system clock is set before 1970 ({error})"),
            )
        })
}
