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

use crate::ast::{BaseType, Literal, Type};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MapKey {
    Int(i64),
    Float(u64),
    Str(Rc<str>),
    Bool(bool),
}

impl MapKey {
    pub fn from_float(value: f64) -> Option<MapKey> {
        if value.is_nan() {
            return None;
        }
        let whole = value.is_finite()
            && value.fract() == 0.0
            && value >= -9_223_372_036_854_775_808.0
            && value < 9_223_372_036_854_775_808.0;
        Some(if whole {
            MapKey::Int(value as i64)
        } else {
            MapKey::Float(value.to_bits())
        })
    }

    pub fn from_literal(literal: &Literal) -> Option<MapKey> {
        match literal {
            Literal::Int(n) => Some(MapKey::Int(*n)),
            Literal::Float(f) => MapKey::from_float(*f),
            Literal::Str(s) => Some(MapKey::Str(Rc::from(s.as_str()))),
            Literal::Bool(b) => Some(MapKey::Bool(*b)),
            Literal::Num(..) | Literal::Null => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Int,
    Float,
    Str,
    TryInt,
    TryFloat,
    Len,
    Abs,
    Min,
    Max,
    Pow,
    Sqrt,
    Floor,
    Ceil,
    Round,
    TypeOf,
    Chr,
    Ord,
    Flush,
    Show,
    Slice,
    ParseInt,
    ParseFloat,
    ParseBool,
    ParseNumber,
    LongInt,
    LongFloat,
    Decimal,
    LongDecimal,
}

impl Builtin {
    pub const ALL: [Builtin; 28] = [
        Builtin::Int,
        Builtin::Float,
        Builtin::Str,
        Builtin::TryInt,
        Builtin::TryFloat,
        Builtin::Len,
        Builtin::Abs,
        Builtin::Min,
        Builtin::Max,
        Builtin::Pow,
        Builtin::Sqrt,
        Builtin::Floor,
        Builtin::Ceil,
        Builtin::Round,
        Builtin::TypeOf,
        Builtin::Chr,
        Builtin::Ord,
        Builtin::Flush,
        Builtin::Show,
        Builtin::Slice,
        Builtin::ParseInt,
        Builtin::ParseFloat,
        Builtin::ParseBool,
        Builtin::ParseNumber,
        Builtin::LongInt,
        Builtin::LongFloat,
        Builtin::Decimal,
        Builtin::LongDecimal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Int => "int",
            Builtin::Float => "float",
            Builtin::Str => "str",
            Builtin::TryInt => "tryInt",
            Builtin::TryFloat => "tryFloat",
            Builtin::Len => "len",
            Builtin::Abs => "abs",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Pow => "pow",
            Builtin::Sqrt => "sqrt",
            Builtin::Floor => "floor",
            Builtin::Ceil => "ceil",
            Builtin::Round => "round",
            Builtin::TypeOf => "typeof",
            Builtin::Chr => "chr",
            Builtin::Ord => "ord",
            Builtin::Flush => "flush",
            Builtin::Show => "#str",
            Builtin::Slice => "#slice",
            Builtin::ParseInt => "parse_int",
            Builtin::ParseFloat => "parse_float",
            Builtin::ParseBool => "parse_bool",
            Builtin::ParseNumber => "parse_number",
            Builtin::LongInt => "longint",
            Builtin::LongFloat => "longfloat",
            Builtin::Decimal => "decimal",
            Builtin::LongDecimal => "longdecimal",
        }
    }

    pub fn from_name(name: &str) -> Option<Builtin> {
        match name {
            "double" => Some(Builtin::Float),
            "longdouble" => Some(Builtin::LongFloat),
            _ => Builtin::ALL.iter().copied().find(|b| b.name() == name),
        }
    }

    pub fn id(self) -> u32 {
        Builtin::ALL
            .iter()
            .position(|b| *b == self)
            .map_or(0, |index| index as u32)
    }

    pub fn from_id(id: u32) -> Option<Builtin> {
        Builtin::ALL.get(id as usize).copied()
    }

    pub fn arity(self) -> usize {
        self.arity_range().1
    }

    pub fn arity_range(self) -> (usize, usize) {
        match self {
            Builtin::Flush => (0, 0),
            Builtin::Slice => (4, 4),
            Builtin::Min | Builtin::Max | Builtin::Pow => (2, 2),
            Builtin::ParseInt => (1, 2),
            _ => (1, 1),
        }
    }

    pub fn result_type(self, args: &[Type]) -> Type {
        let arg = |index: usize| args.get(index).map_or(Type::Any, |ty| ty.strip_nullable());
        match self {
            Builtin::Int
            | Builtin::Len
            | Builtin::Floor
            | Builtin::Ceil
            | Builtin::Round
            | Builtin::Ord
            | Builtin::ParseInt => Type::Int,
            Builtin::Float | Builtin::Sqrt | Builtin::ParseFloat => Type::Float,
            Builtin::LongInt => Type::LongInt,
            Builtin::LongFloat => Type::LongFloat,
            Builtin::Decimal => Type::Decimal,
            Builtin::LongDecimal => Type::LongDecimal,
            Builtin::ParseBool => Type::Bool,
            Builtin::ParseNumber => Type::Any,
            Builtin::Str | Builtin::TypeOf | Builtin::Chr | Builtin::Show => Type::String,
            Builtin::Slice => match arg(0) {
                Type::String => Type::String,
                other if other.is_array() => other,
                _ => Type::Any,
            },
            Builtin::TryInt => Type::Nullable(BaseType::Int),
            Builtin::TryFloat => Type::Nullable(BaseType::Float),
            Builtin::Abs => {
                if arg(0).is_any_number() {
                    arg(0)
                } else {
                    Type::Any
                }
            }
            Builtin::Min | Builtin::Max => match (arg(0), arg(1)) {
                (Type::Int, Type::Int) => Type::Int,
                (a, b) if a.is_any_number() && b.is_any_number() && (a.is_long_number() || b.is_long_number()) => {
                    crate::numeric::promote_types(a, b).unwrap_or(Type::Any)
                }
                (a, b) if a.is_numeric() && b.is_numeric() => Type::Float,
                (Type::String, Type::String) => Type::String,
                _ => Type::Any,
            },
            Builtin::Pow => Type::Any,
            Builtin::Flush => Type::Null,
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Builtin::ParseInt | Builtin::ParseFloat | Builtin::ParseBool | Builtin::ParseNumber => "a String",
            Builtin::Int | Builtin::Float => "an Int, Float, String or long number",
            Builtin::LongInt | Builtin::LongFloat | Builtin::Decimal | Builtin::LongDecimal => {
                "an Int, Float, String or long number"
            }
            Builtin::Len => "a String or an array",
            Builtin::Min | Builtin::Max => "a number or a String",
            Builtin::Chr => "an Int",
            Builtin::Ord => "a String",
            Builtin::Str | Builtin::Show | Builtin::TryInt | Builtin::TryFloat | Builtin::TypeOf => "any value",
            Builtin::Slice => "a String or an array",
            _ => "a number",
        }
    }

    pub fn check_args(self, args: &[Type]) -> Result<(), (usize, String)> {
        for (index, ty) in args.iter().enumerate() {
            let base = ty.strip_nullable();
            let acceptable = match self {
                Builtin::ParseInt if index == 1 => matches!(base, Type::Int | Type::Any),
                Builtin::ParseInt | Builtin::ParseFloat | Builtin::ParseBool | Builtin::ParseNumber => {
                    matches!(base, Type::String | Type::Any)
                }
                Builtin::Int
                | Builtin::Float
                | Builtin::LongInt
                | Builtin::LongFloat
                | Builtin::Decimal
                | Builtin::LongDecimal => {
                    matches!(base, Type::Int | Type::Float | Type::String | Type::Any) || base.is_long_number()
                }
                Builtin::Str
                | Builtin::Show
                | Builtin::TryInt
                | Builtin::TryFloat
                | Builtin::TypeOf
                | Builtin::Flush => true,
                Builtin::Slice => match index {
                    0 => base == Type::String || base.is_array() || base == Type::Any,
                    1 | 2 => matches!(base, Type::Int | Type::Null | Type::Any),
                    _ => matches!(base, Type::Bool | Type::Any),
                },
                Builtin::Len => base == Type::String || base.is_array() || base.is_map() || base == Type::Any,
                Builtin::Min | Builtin::Max => {
                    base.is_any_number() || base == Type::String || base == Type::Any
                }
                Builtin::Chr => matches!(base, Type::Int | Type::Any),
                Builtin::Ord => matches!(base, Type::String | Type::Any),
                Builtin::Abs
                | Builtin::Pow
                | Builtin::Sqrt
                | Builtin::Floor
                | Builtin::Ceil
                | Builtin::Round => base.is_any_number() || base == Type::Any,
            };
            if !acceptable {
                let expected = if self == Builtin::ParseInt && index == 1 {
                    "an Int"
                } else {
                    self.expected()
                };
                return Err((
                    index,
                    format!(
                        "argument {} of '{}' must be {expected}, found {ty}",
                        index + 1,
                        self.name(),
                    ),
                ));
            }
        }
        if matches!(self, Builtin::Min | Builtin::Max) && args.len() == 2 {
            let (a, b) = (args[0].strip_nullable(), args[1].strip_nullable());
            if (a.is_any_number() && b == Type::String) || (a == Type::String && b.is_any_number()) {
                return Err((
                    1,
                    format!(
                        "the arguments of '{}' must both be numbers or both be Strings, found {} and {}",
                        self.name(),
                        args[0],
                        args[1]
                    ),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    String,
    Array,
    Both,
    Map,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Upper,
    Lower,
    Trim,
    StartsWith,
    EndsWith,
    Substring,
    Split,
    Replace,
    Repeat,
    Reversed,
    Chars,
    Contains,
    IndexOf,
    IsEmpty,
    Insert,
    Reverse,
    Sort,
    Join,
    Slice,
    First,
    Last,
    Keys,
    Values,
}

impl Method {
    pub const ALL: [Method; 23] = [
        Method::Upper,
        Method::Lower,
        Method::Trim,
        Method::StartsWith,
        Method::EndsWith,
        Method::Substring,
        Method::Split,
        Method::Replace,
        Method::Repeat,
        Method::Reversed,
        Method::Chars,
        Method::Contains,
        Method::IndexOf,
        Method::IsEmpty,
        Method::Insert,
        Method::Reverse,
        Method::Sort,
        Method::Join,
        Method::Slice,
        Method::First,
        Method::Last,
        Method::Keys,
        Method::Values,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Method::Upper => "upper",
            Method::Lower => "lower",
            Method::Trim => "trim",
            Method::StartsWith => "startsWith",
            Method::EndsWith => "endsWith",
            Method::Substring => "substring",
            Method::Split => "split",
            Method::Replace => "replace",
            Method::Repeat => "repeat",
            Method::Reversed => "reversed",
            Method::Chars => "chars",
            Method::Contains => "contains",
            Method::IndexOf => "indexOf",
            Method::IsEmpty => "isEmpty",
            Method::Insert => "insert",
            Method::Reverse => "reverse",
            Method::Sort => "sort",
            Method::Join => "join",
            Method::Slice => "slice",
            Method::First => "first",
            Method::Last => "last",
            Method::Keys => "keys",
            Method::Values => "values",
        }
    }

    pub fn from_name(name: &str) -> Option<Method> {
        Method::ALL.iter().copied().find(|m| m.name() == name)
    }

    pub fn id(self) -> u32 {
        Method::ALL
            .iter()
            .position(|m| *m == self)
            .map_or(0, |index| index as u32)
    }

    pub fn from_id(id: u32) -> Option<Method> {
        Method::ALL.get(id as usize).copied()
    }

    pub fn receiver(self) -> Receiver {
        match self {
            Method::Upper
            | Method::Lower
            | Method::Trim
            | Method::StartsWith
            | Method::EndsWith
            | Method::Substring
            | Method::Split
            | Method::Replace
            | Method::Repeat
            | Method::Reversed
            | Method::Chars => Receiver::String,
            Method::Contains | Method::IndexOf | Method::IsEmpty => Receiver::Both,
            Method::Insert
            | Method::Reverse
            | Method::Sort
            | Method::Join
            | Method::Slice
            | Method::First
            | Method::Last => Receiver::Array,
            Method::Keys | Method::Values => Receiver::Map,
        }
    }

    pub fn arity(self) -> (usize, usize) {
        match self {
            Method::Upper
            | Method::Lower
            | Method::Trim
            | Method::Reversed
            | Method::Chars
            | Method::IsEmpty
            | Method::Reverse
            | Method::Sort
            | Method::First
            | Method::Last
            | Method::Keys
            | Method::Values => (0, 0),
            Method::StartsWith
            | Method::EndsWith
            | Method::Split
            | Method::Repeat
            | Method::Contains
            | Method::IndexOf
            | Method::Join => (1, 1),
            Method::Replace | Method::Insert => (2, 2),
            Method::Substring | Method::Slice => (1, 2),
        }
    }

    pub fn names_for(receiver: Receiver) -> Vec<&'static str> {
        Method::ALL
            .iter()
            .filter(|m| m.receiver() == receiver || m.receiver() == Receiver::Both)
            .map(|m| m.name())
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorField {
    Message,
    Type,
    Code,
    Location,
    Line,
    Column,
    StackTrace,
    Secondary,
}

impl ErrorField {
    pub const ALL: [ErrorField; 8] = [
        ErrorField::Message,
        ErrorField::Type,
        ErrorField::Code,
        ErrorField::Location,
        ErrorField::Line,
        ErrorField::Column,
        ErrorField::StackTrace,
        ErrorField::Secondary,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ErrorField::Message => "message",
            ErrorField::Type => "type",
            ErrorField::Code => "code",
            ErrorField::Location => "location",
            ErrorField::Line => "line",
            ErrorField::Column => "column",
            ErrorField::StackTrace => "stack_trace",
            ErrorField::Secondary => "secondary",
        }
    }

    pub fn from_name(name: &str) -> Option<ErrorField> {
        ErrorField::ALL.iter().copied().find(|f| f.name() == name)
    }

    pub fn id(self) -> u32 {
        ErrorField::ALL
            .iter()
            .position(|f| *f == self)
            .map_or(0, |index| index as u32)
    }

    pub fn from_id(id: u32) -> Option<ErrorField> {
        ErrorField::ALL.get(id as usize).copied()
    }

    pub fn static_type(self) -> Type {
        match self {
            ErrorField::Message | ErrorField::Type | ErrorField::Code | ErrorField::Location => {
                Type::String
            }
            ErrorField::Line | ErrorField::Column => Type::Int,
            ErrorField::StackTrace => Type::ArrayOf(BaseType::String),
            ErrorField::Secondary => Type::Any,
        }
    }
}
