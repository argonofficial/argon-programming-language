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

use super::{BuiltinModule, NativeContext, NativeFn, NativeImpl, Param, ResultType};
use crate::ast::Type;
use crate::errors::Result;
use crate::vm::gc;
use crate::vm::Value;

const NONE: &[Param] = &[];

const fn function(name: &'static str, result: ResultType, run: NativeImpl) -> NativeFn {
    NativeFn {
        name,
        params: NONE,
        required: 0,
        result,
        run,
    }
}

const INT: ResultType = ResultType::Fixed(Type::Int);
const FLOAT: ResultType = ResultType::Fixed(Type::Float);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "gc",
    functions: &[
        function("collect", ResultType::Fixed(Type::Null), collect),
        function("enabled", ResultType::Fixed(Type::Bool), enabled),
        function("collections", INT, collections),
        function("freed", INT, freed),
        function("tracked", INT, tracked),
        function("live", INT, live),
        function("pause_total_ms", FLOAT, pause_total_ms),
        function("pause_max_ms", FLOAT, pause_max_ms),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn count(value: u64) -> Value {
    Value::Int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn collect(_: Ctx, _: &[Value]) -> Result<Value> {
    gc::request_collect();
    Ok(Value::Null)
}

fn enabled(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(Value::Bool(gc::is_active()))
}

fn collections(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(count(gc::snapshot().collections))
}

fn freed(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(count(gc::snapshot().freed_objects))
}

fn tracked(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(count(gc::snapshot().tracked))
}

fn live(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(count(gc::snapshot().live_after_last))
}

fn pause_total_ms(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(Value::Float(gc::snapshot().total_pause_ns as f64 / 1e6))
}

fn pause_max_ms(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(Value::Float(gc::snapshot().max_pause_ns as f64 / 1e6))
}
