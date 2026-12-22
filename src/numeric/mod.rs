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

pub mod bigint;
pub mod decimal;
pub mod longfloat;
pub mod num;

pub use bigint::BigInt;
pub use decimal::{BigDecimal, Rounding, DECIMAL_DIGITS, LONG_DIVISION_DIGITS};
pub use longfloat::LongFloat;
pub use num::{arithmetic, compare, conversion_error, is_long_number, mixing_error, promote_types, Arith, Num, NumKind, Operand};
