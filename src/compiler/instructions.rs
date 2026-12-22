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

use crate::ast::{BaseType, Type};
use crate::builtins::{Builtin, ErrorField, Method};
use crate::errors::ERROR_TYPES;
use crate::errors::{ArgonError, ErrorKind, Result};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instruction {
    Constant(u32),
    Null,
    LoadLocal(u32),
    StoreLocal(u32),
    Pop,
    Dup,

    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Negate,

    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,

    And,
    Or,
    Not,

    Jump(u32),
    JumpIfFalse(u32),
    Loop(u32),

    AssertType(Type),
    Print(u32),
    PrintLine(u32),
    ReadInput,
    Halt,

    BuildArray {
        count: u32,
        elem: Option<BaseType>,
    },
    GetIndex,
    SetIndex,
    ArrayPush,
    ArrayPop,
    ArrayLength,
    ArrayRemove,
    ArrayClear,
    ArrayContains,
    ArrayConcat,

    MakeFunction(u32),
    Call(u32),
    Return,

    CallBuiltin(u32),
    CallMethod(u32),
    ForInit(u32),
    ForTest(u32),
    ForNext(u32),
    MatchRange,
    MatchRangeExcl,
    MatchType(u32),
    TryEnter(u32),
    TryLeave,
    Raise,
    RaiseAs(u32),
    MatchError(u32),
    ErrorField(u32),
    AttachCleanup,
    NewStruct(u32),
    GetField(u32),
    SetField(u32),
    NewVariant(u32),
    MatchVariant(u32),
    GetPayload(u32),
    NewMap(u32),
    AssertMap(u32),
    IterInit(u32),
    IterTest(u32),
    IterEntry(u32),
    CallNative(u32),
    NewCell(u32),
    NewEmptyCell(u32),
    BoxLocal(u32),
    LoadCell(u32),
    StoreCell(u32),
    PushCell(u32),
    LoadCapture(u32),
    StoreCapture(u32),
    PushCapture(u32),
    MakeClosure(u32),
    CallMethodDyn(u32),
    Await,
    /// `op(local a, local b)`, packed with [`pack_fused`]. Emitted only by the optimizer.
    BinaryLocals(u32),
    /// `op(local a, constant b)`.
    BinaryLocalConst(u32),
    /// `op(top of stack, constant b)`.
    BinaryConst(u32),
}

/// The operators that have fused forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
}

impl BinaryOp {
    const ALL: [BinaryOp; 11] = [
        BinaryOp::Add,
        BinaryOp::Sub,
        BinaryOp::Mul,
        BinaryOp::Div,
        BinaryOp::Mod,
        BinaryOp::Equal,
        BinaryOp::NotEqual,
        BinaryOp::Greater,
        BinaryOp::Less,
        BinaryOp::GreaterEqual,
        BinaryOp::LessEqual,
    ];

    pub fn of(instruction: Instruction) -> Option<BinaryOp> {
        BinaryOp::ALL.into_iter().find(|op| op.plain() == instruction)
    }

    pub fn plain(self) -> Instruction {
        match self {
            BinaryOp::Add => Instruction::Add,
            BinaryOp::Sub => Instruction::Sub,
            BinaryOp::Mul => Instruction::Mul,
            BinaryOp::Div => Instruction::Div,
            BinaryOp::Mod => Instruction::Mod,
            BinaryOp::Equal => Instruction::Equal,
            BinaryOp::NotEqual => Instruction::NotEqual,
            BinaryOp::Greater => Instruction::Greater,
            BinaryOp::Less => Instruction::Less,
            BinaryOp::GreaterEqual => Instruction::GreaterEqual,
            BinaryOp::LessEqual => Instruction::LessEqual,
        }
    }
}

/// Slot and constant numbers inside a fused operand must be below this.
pub const FUSED_LIMIT: u32 = 1 << 14;

pub fn pack_fused(op: BinaryOp, a: u32, b: u32) -> u32 {
    ((op as u32) << 28) | (a << 14) | b
}

/// `None` if the operator number is not one that exists.
pub fn unpack_fused(operand: u32) -> Option<(BinaryOp, u32, u32)> {
    let op = *BinaryOp::ALL.get((operand >> 28) as usize)?;
    Some((op, (operand >> 14) & (FUSED_LIMIT - 1), operand & (FUSED_LIMIT - 1)))
}

pub fn pack_call(id: u32, argc: u32) -> u32 {
    (id << 8) | (argc & 0xFF)
}

pub fn unpack_call(operand: u32) -> (u32, u32) {
    (operand >> 8, operand & 0xFF)
}

pub const MAX_ARRAY_LITERAL: u32 = u32::MAX >> 5;

fn pack_build_array(count: u32, elem: Option<BaseType>) -> u32 {
    match elem.map(BaseType::index) {
        None => count << 3,
        Some(index @ 0..=3) => (count << 3) | (index + 1),
        Some(index) => (count << 5) | ((index - 4) << 3) | 7,
    }
}

fn unpack_build_array(operand: u32) -> Result<Instruction> {
    let (count, elem) = match operand & 7 {
        0 => (operand >> 3, None),
        1 => (operand >> 3, Some(BaseType::Int)),
        2 => (operand >> 3, Some(BaseType::Float)),
        3 => (operand >> 3, Some(BaseType::String)),
        4 => (operand >> 3, Some(BaseType::Bool)),
        7 => (operand >> 5, BaseType::from_index(4 + ((operand >> 3) & 3))),
        other => {
            return Err(ArgonError::new(
                ErrorKind::InvalidBytecode,
                format!("BUILD_ARRAY has invalid element type tag {other}"),
            ))
        }
    };
    Ok(Instruction::BuildArray { count, elem })
}

impl Instruction {
    pub fn opcode(&self) -> u8 {
        match self {
            Instruction::Constant(_) => 0,
            Instruction::LoadLocal(_) => 1,
            Instruction::StoreLocal(_) => 2,
            Instruction::Pop => 3,
            Instruction::Dup => 4,
            Instruction::Add => 5,
            Instruction::Sub => 6,
            Instruction::Mul => 7,
            Instruction::Div => 8,
            Instruction::Mod => 9,
            Instruction::Negate => 10,
            Instruction::Equal => 11,
            Instruction::NotEqual => 12,
            Instruction::Greater => 13,
            Instruction::Less => 14,
            Instruction::GreaterEqual => 15,
            Instruction::LessEqual => 16,
            Instruction::And => 17,
            Instruction::Or => 18,
            Instruction::Not => 19,
            Instruction::Jump(_) => 20,
            Instruction::JumpIfFalse(_) => 21,
            Instruction::Loop(_) => 22,
            Instruction::AssertType(_) => 23,
            Instruction::Print(_) => 24,
            Instruction::Halt => 25,
            Instruction::PrintLine(_) => 26,
            Instruction::Null => 27,
            Instruction::ReadInput => 28,
            Instruction::BuildArray { .. } => 29,
            Instruction::GetIndex => 30,
            Instruction::SetIndex => 31,
            Instruction::ArrayPush => 32,
            Instruction::ArrayPop => 33,
            Instruction::ArrayLength => 34,
            Instruction::ArrayRemove => 35,
            Instruction::ArrayClear => 36,
            Instruction::ArrayContains => 37,
            Instruction::ArrayConcat => 38,
            Instruction::MakeFunction(_) => 39,
            Instruction::Call(_) => 40,
            Instruction::Return => 41,
            Instruction::CallBuiltin(_) => 42,
            Instruction::CallMethod(_) => 43,
            Instruction::ForInit(_) => 44,
            Instruction::ForTest(_) => 45,
            Instruction::ForNext(_) => 46,
            Instruction::MatchRange => 47,
            Instruction::MatchType(_) => 48,
            Instruction::TryEnter(_) => 49,
            Instruction::TryLeave => 50,
            Instruction::Raise => 51,
            Instruction::RaiseAs(_) => 52,
            Instruction::MatchError(_) => 53,
            Instruction::ErrorField(_) => 54,
            Instruction::AttachCleanup => 55,
            Instruction::NewStruct(_) => 56,
            Instruction::GetField(_) => 57,
            Instruction::SetField(_) => 58,
            Instruction::NewVariant(_) => 59,
            Instruction::MatchVariant(_) => 60,
            Instruction::GetPayload(_) => 61,
            Instruction::MatchRangeExcl => 62,
            Instruction::NewMap(_) => 63,
            Instruction::AssertMap(_) => 64,
            Instruction::IterInit(_) => 65,
            Instruction::IterTest(_) => 66,
            Instruction::IterEntry(_) => 67,
            Instruction::CallNative(_) => 68,
            Instruction::NewCell(_) => 69,
            Instruction::NewEmptyCell(_) => 70,
            Instruction::BoxLocal(_) => 71,
            Instruction::LoadCell(_) => 72,
            Instruction::StoreCell(_) => 73,
            Instruction::PushCell(_) => 74,
            Instruction::LoadCapture(_) => 75,
            Instruction::StoreCapture(_) => 76,
            Instruction::PushCapture(_) => 77,
            Instruction::MakeClosure(_) => 78,
            Instruction::CallMethodDyn(_) => 79,
            Instruction::Await => 80,
            Instruction::BinaryLocals(_) => 81,
            Instruction::BinaryLocalConst(_) => 82,
            Instruction::BinaryConst(_) => 83,
        }
    }

    pub fn operand(&self) -> Option<u32> {
        match self {
            Instruction::Constant(n)
            | Instruction::LoadLocal(n)
            | Instruction::StoreLocal(n)
            | Instruction::Jump(n)
            | Instruction::JumpIfFalse(n)
            | Instruction::Loop(n)
            | Instruction::Print(n)
            | Instruction::PrintLine(n)
            | Instruction::MakeFunction(n)
            | Instruction::Call(n)
            | Instruction::CallBuiltin(n)
            | Instruction::CallMethod(n)
            | Instruction::ForInit(n)
            | Instruction::ForTest(n)
            | Instruction::ForNext(n)
            | Instruction::MatchType(n)
            | Instruction::TryEnter(n)
            | Instruction::RaiseAs(n)
            | Instruction::MatchError(n)
            | Instruction::ErrorField(n)
            | Instruction::NewStruct(n)
            | Instruction::GetField(n)
            | Instruction::SetField(n)
            | Instruction::NewVariant(n)
            | Instruction::MatchVariant(n)
            | Instruction::GetPayload(n)
            | Instruction::NewMap(n)
            | Instruction::AssertMap(n)
            | Instruction::IterInit(n)
            | Instruction::IterTest(n)
            | Instruction::IterEntry(n)
            | Instruction::CallNative(n)
            | Instruction::NewCell(n)
            | Instruction::NewEmptyCell(n)
            | Instruction::BoxLocal(n)
            | Instruction::LoadCell(n)
            | Instruction::StoreCell(n)
            | Instruction::PushCell(n)
            | Instruction::LoadCapture(n)
            | Instruction::StoreCapture(n)
            | Instruction::PushCapture(n)
            | Instruction::MakeClosure(n)
            | Instruction::CallMethodDyn(n)
            | Instruction::BinaryLocals(n)
            | Instruction::BinaryLocalConst(n)
            | Instruction::BinaryConst(n) => Some(*n),
            Instruction::AssertType(ty) => Some(ty.tag()),
            Instruction::BuildArray { count, elem } => Some(pack_build_array(*count, *elem)),
            _ => None,
        }
    }

    pub fn opcode_has_operand(opcode: u8) -> Option<bool> {
        match opcode {
            0 | 1 | 2 | 20 | 21 | 22 | 23 | 24 | 26 | 29 | 39 | 40 | 42..=46 | 48 | 49 | 52 | 53 | 54 | 56..=61 | 63..=79 | 81..=83 => Some(true),
            3..=19 | 25 | 27 | 28 | 30..=38 | 41 | 47 | 50 | 51 | 55 | 62 | 80 => Some(false),
            _ => None,
        }
    }

    pub fn decode(opcode: u8, operand: u32) -> Result<Instruction> {
        let inst = match opcode {
            0 => Instruction::Constant(operand),
            1 => Instruction::LoadLocal(operand),
            2 => Instruction::StoreLocal(operand),
            3 => Instruction::Pop,
            4 => Instruction::Dup,
            5 => Instruction::Add,
            6 => Instruction::Sub,
            7 => Instruction::Mul,
            8 => Instruction::Div,
            9 => Instruction::Mod,
            10 => Instruction::Negate,
            11 => Instruction::Equal,
            12 => Instruction::NotEqual,
            13 => Instruction::Greater,
            14 => Instruction::Less,
            15 => Instruction::GreaterEqual,
            16 => Instruction::LessEqual,
            17 => Instruction::And,
            18 => Instruction::Or,
            19 => Instruction::Not,
            20 => Instruction::Jump(operand),
            21 => Instruction::JumpIfFalse(operand),
            22 => Instruction::Loop(operand),
            23 => match Type::from_tag(operand) {
                Some(ty) if !matches!(ty, Type::Any | Type::Null) => Instruction::AssertType(ty),
                _ => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidBytecode,
                        format!("ASSERT_TYPE has invalid type tag {operand}"),
                    ))
                }
            },
            24 => Instruction::Print(operand),
            25 => Instruction::Halt,
            26 => Instruction::PrintLine(operand),
            27 => Instruction::Null,
            28 => Instruction::ReadInput,
            29 => return unpack_build_array(operand),
            30 => Instruction::GetIndex,
            31 => Instruction::SetIndex,
            32 => Instruction::ArrayPush,
            33 => Instruction::ArrayPop,
            34 => Instruction::ArrayLength,
            35 => Instruction::ArrayRemove,
            36 => Instruction::ArrayClear,
            37 => Instruction::ArrayContains,
            38 => Instruction::ArrayConcat,
            39 => Instruction::MakeFunction(operand),
            40 => Instruction::Call(operand),
            41 => Instruction::Return,
            42 => {
                let (id, argc) = unpack_call(operand);
                match Builtin::from_id(id) {
                    Some(builtin) if {
                        let (least, most) = builtin.arity_range();
                        (least..=most).contains(&(argc as usize))
                    } =>
                    {
                        Instruction::CallBuiltin(operand)
                    }
                    _ => {
                        return Err(ArgonError::new(
                            ErrorKind::InvalidBytecode,
                            format!("CALL_BUILTIN has an invalid built-in id or argument count ({operand})"),
                        ))
                    }
                }
            }
            43 => {
                let (id, argc) = unpack_call(operand);
                match Method::from_id(id) {
                    Some(method) if {
                        let (least, most) = method.arity();
                        (least..=most).contains(&(argc as usize))
                    } =>
                    {
                        Instruction::CallMethod(operand)
                    }
                    _ => {
                        return Err(ArgonError::new(
                            ErrorKind::InvalidBytecode,
                            format!("CALL_METHOD has an invalid method id or argument count ({operand})"),
                        ))
                    }
                }
            }
            44 => Instruction::ForInit(operand),
            45 => Instruction::ForTest(operand),
            46 => Instruction::ForNext(operand),
            47 => Instruction::MatchRange,
            62 => Instruction::MatchRangeExcl,
            49 => Instruction::TryEnter(operand),
            50 => Instruction::TryLeave,
            51 => Instruction::Raise,
            52 | 53 if operand as usize >= ERROR_TYPES.len() => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    format!("error type {operand} does not exist"),
                ))
            }
            52 => Instruction::RaiseAs(operand),
            53 => Instruction::MatchError(operand),
            54 if ErrorField::from_id(operand).is_none() => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    format!("error field {operand} does not exist"),
                ))
            }
            54 => Instruction::ErrorField(operand),
            55 => Instruction::AttachCleanup,
            56 => Instruction::NewStruct(operand),
            57 => Instruction::GetField(operand),
            58 => Instruction::SetField(operand),
            59 => Instruction::NewVariant(operand),
            60 => Instruction::MatchVariant(operand),
            61 => Instruction::GetPayload(operand),
            63 => Instruction::NewMap(operand),
            64 => Instruction::AssertMap(operand),
            65 => Instruction::IterInit(operand),
            66 => Instruction::IterTest(operand),
            67 => Instruction::IterEntry(operand),
            69 => Instruction::NewCell(operand),
            70 => Instruction::NewEmptyCell(operand),
            71 => Instruction::BoxLocal(operand),
            72 => Instruction::LoadCell(operand),
            73 => Instruction::StoreCell(operand),
            74 => Instruction::PushCell(operand),
            75 => Instruction::LoadCapture(operand),
            76 => Instruction::StoreCapture(operand),
            77 => Instruction::PushCapture(operand),
            78 => Instruction::MakeClosure(operand),
            79 => Instruction::CallMethodDyn(operand),
            80 => Instruction::Await,
            81..=83 if unpack_fused(operand).is_none() => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    format!("fused instruction has an invalid operator ({operand})"),
                ))
            }
            81 => Instruction::BinaryLocals(operand),
            82 => Instruction::BinaryLocalConst(operand),
            83 => Instruction::BinaryConst(operand),
            68 => {
                let (id, argc) = unpack_call(operand);
                let valid = crate::builtin_modules::registry()
                    .function(crate::builtin_modules::NativeId(id))
                    .is_some_and(|native| {
                        (native.function.required..=native.function.params.len())
                            .contains(&(argc as usize))
                    });
                if !valid {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidBytecode,
                        format!("CALL_NATIVE has an invalid native function id or argument count ({operand})"),
                    ));
                }
                Instruction::CallNative(operand)
            }
            48 => match Type::from_tag(operand) {
                Some(
                    Type::Int
                    | Type::Float
                    | Type::String
                    | Type::Bool
                    | Type::Array
                    | Type::ArrayOf(_)
                    | Type::Function
                    | Type::Task
                    | Type::Error,
                ) => Instruction::MatchType(operand),
                _ => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidBytecode,
                        format!("MATCH_TYPE has an invalid type tag ({operand})"),
                    ))
                }
            },
            other => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    format!("invalid instruction opcode {other}"),
                ))
            }
        };
        Ok(inst)
    }

    pub fn mnemonic(&self) -> &'static str {
        match self {
            Instruction::Constant(_) => "CONSTANT",
            Instruction::LoadLocal(_) => "LOAD_LOCAL",
            Instruction::StoreLocal(_) => "STORE_LOCAL",
            Instruction::Pop => "POP",
            Instruction::Dup => "DUP",
            Instruction::Add => "ADD",
            Instruction::Sub => "SUB",
            Instruction::Mul => "MUL",
            Instruction::Div => "DIV",
            Instruction::Mod => "MOD",
            Instruction::Negate => "NEGATE",
            Instruction::Equal => "EQUAL",
            Instruction::NotEqual => "NOT_EQUAL",
            Instruction::Greater => "GREATER",
            Instruction::Less => "LESS",
            Instruction::GreaterEqual => "GREATER_EQUAL",
            Instruction::LessEqual => "LESS_EQUAL",
            Instruction::And => "AND",
            Instruction::Or => "OR",
            Instruction::Not => "NOT",
            Instruction::Jump(_) => "JUMP",
            Instruction::JumpIfFalse(_) => "JUMP_IF_FALSE",
            Instruction::Loop(_) => "LOOP",
            Instruction::AssertType(_) => "ASSERT_TYPE",
            Instruction::Print(_) => "PRINT",
            Instruction::PrintLine(_) => "PRINT_LINE",
            Instruction::Null => "NULL",
            Instruction::ReadInput => "READ_INPUT",
            Instruction::BuildArray { .. } => "BUILD_ARRAY",
            Instruction::GetIndex => "GET_INDEX",
            Instruction::SetIndex => "SET_INDEX",
            Instruction::ArrayPush => "ARRAY_PUSH",
            Instruction::ArrayPop => "ARRAY_POP",
            Instruction::ArrayLength => "ARRAY_LENGTH",
            Instruction::ArrayRemove => "ARRAY_REMOVE",
            Instruction::ArrayClear => "ARRAY_CLEAR",
            Instruction::ArrayContains => "ARRAY_CONTAINS",
            Instruction::ArrayConcat => "ARRAY_CONCAT",
            Instruction::MakeFunction(_) => "MAKE_FUNCTION",
            Instruction::Call(_) => "CALL",
            Instruction::Return => "RETURN",
            Instruction::Halt => "HALT",
            Instruction::CallBuiltin(_) => "CALL_BUILTIN",
            Instruction::CallMethod(_) => "CALL_METHOD",
            Instruction::ForInit(_) => "FOR_INIT",
            Instruction::ForTest(_) => "FOR_TEST",
            Instruction::ForNext(_) => "FOR_NEXT",
            Instruction::MatchRange => "MATCH_RANGE",
            Instruction::MatchRangeExcl => "MATCH_RANGE_EXCL",
            Instruction::MatchType(_) => "MATCH_TYPE",
            Instruction::TryEnter(_) => "TRY_ENTER",
            Instruction::TryLeave => "TRY_LEAVE",
            Instruction::Raise => "RAISE",
            Instruction::RaiseAs(_) => "RAISE_AS",
            Instruction::MatchError(_) => "MATCH_ERROR",
            Instruction::ErrorField(_) => "ERROR_FIELD",
            Instruction::AttachCleanup => "ATTACH_CLEANUP",
            Instruction::NewStruct(_) => "NEW_STRUCT",
            Instruction::GetField(_) => "GET_FIELD",
            Instruction::SetField(_) => "SET_FIELD",
            Instruction::NewVariant(_) => "NEW_VARIANT",
            Instruction::MatchVariant(_) => "MATCH_VARIANT",
            Instruction::GetPayload(_) => "GET_PAYLOAD",
            Instruction::NewMap(_) => "NEW_MAP",
            Instruction::AssertMap(_) => "ASSERT_MAP",
            Instruction::IterInit(_) => "ITER_INIT",
            Instruction::IterTest(_) => "ITER_TEST",
            Instruction::IterEntry(_) => "ITER_ENTRY",
            Instruction::CallNative(_) => "CALL_NATIVE",
            Instruction::NewCell(_) => "NEW_CELL",
            Instruction::NewEmptyCell(_) => "NEW_EMPTY_CELL",
            Instruction::BoxLocal(_) => "BOX_LOCAL",
            Instruction::LoadCell(_) => "LOAD_CELL",
            Instruction::StoreCell(_) => "STORE_CELL",
            Instruction::PushCell(_) => "PUSH_CELL",
            Instruction::LoadCapture(_) => "LOAD_CAPTURE",
            Instruction::StoreCapture(_) => "STORE_CAPTURE",
            Instruction::PushCapture(_) => "PUSH_CAPTURE",
            Instruction::MakeClosure(_) => "MAKE_CLOSURE",
            Instruction::CallMethodDyn(_) => "CALL_METHOD_DYN",
            Instruction::Await => "AWAIT",
            Instruction::BinaryLocals(_) => "BINARY_LOCALS",
            Instruction::BinaryLocalConst(_) => "BINARY_LOCAL_CONST",
            Instruction::BinaryConst(_) => "BINARY_CONST",
        }
    }
}

impl fmt::Display for Instruction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Instruction::AssertType(ty) => write!(f, "{} {ty}", self.mnemonic()),
            Instruction::BuildArray {
                count,
                elem: Some(base),
            } => write!(f, "{} {count} {}", self.mnemonic(), base.to_type()),
            Instruction::BuildArray { count, elem: None } => {
                write!(f, "{} {count}", self.mnemonic())
            }
            Instruction::BinaryLocals(o) | Instruction::BinaryLocalConst(o) | Instruction::BinaryConst(o) => {
                match unpack_fused(*o) {
                    Some((op, a, b)) => {
                        write!(f, "{} {} {a} {b}", self.mnemonic(), op.plain().mnemonic())
                    }
                    None => write!(f, "{} {o}", self.mnemonic()),
                }
            }
            Instruction::CallBuiltin(operand) => {
                let (id, argc) = unpack_call(*operand);
                match Builtin::from_id(id) {
                    Some(builtin) => write!(f, "{} {}/{argc}", self.mnemonic(), builtin.name()),
                    None => write!(f, "{} {operand}", self.mnemonic()),
                }
            }
            Instruction::CallMethod(operand) => {
                let (id, argc) = unpack_call(*operand);
                match Method::from_id(id) {
                    Some(method) => write!(f, "{} {}/{argc}", self.mnemonic(), method.name()),
                    None => write!(f, "{} {operand}", self.mnemonic()),
                }
            }
            Instruction::CallNative(operand) => {
                let (id, argc) = unpack_call(*operand);
                match crate::builtin_modules::registry().function(crate::builtin_modules::NativeId(id)) {
                    Some(native) => write!(f, "{} {}/{argc}", self.mnemonic(), native.display_name()),
                    None => write!(f, "{} {operand}", self.mnemonic()),
                }
            }
            Instruction::MakeClosure(operand) | Instruction::CallMethodDyn(operand) => {
                write!(f, "{} {}/{}", self.mnemonic(), operand >> 8, operand & 0xFF)
            }
            other => match other.operand() {
                Some(n) => write!(f, "{} {n}", self.mnemonic()),
                None => f.write_str(self.mnemonic()),
            },
        }
    }
}
