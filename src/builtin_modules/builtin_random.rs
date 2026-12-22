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

use super::rng::{self, generator_functions, with_generator};
use super::{as_i64, native, native_with_optional, ArgKind, BuiltinModule, NativeContext, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::Result;
use crate::vm::Value;

const SEED: &[super::Param] = &[super::param("seed", ArgKind::Int)];

const BYTE_ARRAY: Type = Type::ArrayOf(BaseType::Int);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "random",
    functions: &[
        native("randint", rng::INT_BOUNDS, ResultType::Fixed(Type::Int), randint),
        native("random", rng::NONE, ResultType::Fixed(Type::Float), random),
        native("uniform", rng::FLOAT_BOUNDS, ResultType::Fixed(Type::Float), uniform),
        native("choice", rng::ARRAY, ResultType::ElementOfFirst, choice),
        native("shuffle", rng::ARRAY, ResultType::FirstArg, shuffle),
        native("range", rng::INT_BOUNDS, ResultType::Fixed(Type::Int), range),
        native("seed", SEED, ResultType::Fixed(Type::Null), seed),
        native("reseed", rng::NONE, ResultType::Fixed(Type::Null), reseed),
        native("shuffled", rng::ARRAY, ResultType::FirstArg, shuffled),
        native("sample", rng::ARRAY_COUNT, ResultType::FirstArg, sample),
        native("choices", rng::ARRAY_COUNT, ResultType::FirstArg, choices),
        native("weighted", rng::WEIGHTED, ResultType::ElementOfFirst, weighted),
        native("gauss", rng::GAUSS, ResultType::Fixed(Type::Float), gauss),
        native("exponential", rng::RATE, ResultType::Fixed(Type::Float), exponential),
        native("chance", rng::PROBABILITY, ResultType::Fixed(Type::Bool), chance),
        native("bytes", rng::COUNT, ResultType::Fixed(BYTE_ARRAY), bytes),
        native("bits", rng::COUNT, ResultType::Fixed(Type::Int), bits),
        native_with_optional("randrange", rng::RANGE_STEP, 2, ResultType::Fixed(Type::Int), randrange),
        native("permutation", rng::COUNT, ResultType::Fixed(BYTE_ARRAY), permutation),
        native_with_optional("string", rng::STRING, 1, ResultType::Fixed(Type::String), string),
        native("longint", rng::COUNT, ResultType::Fixed(Type::LongInt), longint),
        native("longint_below", rng::LIMIT, ResultType::Fixed(Type::LongInt), longint_below),
    ],
    constants: &[],
};

generator_functions!(
    "random", with_generator;
    randint, random, uniform, choice, shuffle, range, shuffled, sample, choices, weighted, gauss,
    exponential, chance, bytes, bits, randrange, permutation, string, longint, longint_below,
);

fn seed(_: &mut NativeContext<'_>, args: &[Value]) -> Result<Value> {
    rng::seed_generator(Some(as_i64(&args[0]) as u64));
    Ok(Value::Null)
}

fn reseed(_: &mut NativeContext<'_>, _: &[Value]) -> Result<Value> {
    rng::seed_generator(None);
    Ok(Value::Null)
}
