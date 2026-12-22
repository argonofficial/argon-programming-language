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

use super::rng::{self, generator_functions, with_os_entropy};
use super::{native, native_with_optional, BuiltinModule, ResultType};
use crate::ast::{BaseType, Type};

const BYTE_ARRAY: Type = Type::ArrayOf(BaseType::Int);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "urandom",
    functions: &[
        native("bytes", rng::COUNT, ResultType::Fixed(BYTE_ARRAY), bytes),
        native("randint", rng::INT_BOUNDS, ResultType::Fixed(Type::Int), randint),
        native("range", rng::INT_BOUNDS, ResultType::Fixed(Type::Int), range),
        native("random", rng::NONE, ResultType::Fixed(Type::Float), random),
        native("uniform", rng::FLOAT_BOUNDS, ResultType::Fixed(Type::Float), uniform),
        native("choice", rng::ARRAY, ResultType::ElementOfFirst, choice),
        native("shuffle", rng::ARRAY, ResultType::FirstArg, shuffle),
        native("shuffled", rng::ARRAY, ResultType::FirstArg, shuffled),
        native("sample", rng::ARRAY_COUNT, ResultType::FirstArg, sample),
        native("choices", rng::ARRAY_COUNT, ResultType::FirstArg, choices),
        native("weighted", rng::WEIGHTED, ResultType::ElementOfFirst, weighted),
        native("gauss", rng::GAUSS, ResultType::Fixed(Type::Float), gauss),
        native("exponential", rng::RATE, ResultType::Fixed(Type::Float), exponential),
        native("chance", rng::PROBABILITY, ResultType::Fixed(Type::Bool), chance),
        native("bits", rng::COUNT, ResultType::Fixed(Type::Int), bits),
        native_with_optional("randrange", rng::RANGE_STEP, 2, ResultType::Fixed(Type::Int), randrange),
        native("permutation", rng::COUNT, ResultType::Fixed(BYTE_ARRAY), permutation),
        native_with_optional("string", rng::STRING, 1, ResultType::Fixed(Type::String), string),
        native("longint", rng::COUNT, ResultType::Fixed(Type::LongInt), longint),
        native("longint_below", rng::LIMIT, ResultType::Fixed(Type::LongInt), longint_below),
        native("hex", rng::COUNT, ResultType::Fixed(Type::String), hex),
        native("token", rng::COUNT, ResultType::Fixed(Type::String), token),
        native("uuid4", rng::NONE, ResultType::Fixed(Type::String), uuid4),
    ],
    constants: &[],
};

generator_functions!(
    "urandom", with_os_entropy;
    bytes, randint, range, random, uniform, choice, shuffle, shuffled, sample, choices, weighted, gauss,
    exponential, chance, bits, randrange, permutation, string, longint, longint_below, hex, token, uuid4,
);
