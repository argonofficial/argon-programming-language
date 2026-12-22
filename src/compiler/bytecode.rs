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

use super::constants::{Constant, ConstantPool};
use super::instructions::{unpack_fused, Instruction};
use crate::ast::{generic_types, Literal, Param, Type};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::numeric::{Num, NumKind};
use std::fmt::Write as _;

pub const MAGIC: [u8; 4] = *b"ARGC";
pub const FORMAT_VERSION: u16 = 14;
/// Written instead when the optimizer's fused instructions (`-3`, `-4`) are present: version 14
/// with an extension flag in the high byte. Files without them stay loadable by older VMs.
pub const FUSED_VERSION: u16 = 0x0100 | FORMAT_VERSION;
pub const MIN_FORMAT_VERSION: u16 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionProto {
    pub name: Option<String>,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub local_count: u32,
    pub code: Vec<Instruction>,
    pub positions: Vec<Position>,
    pub is_async: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chunk {
    pub code: Vec<Instruction>,
    pub positions: Vec<Position>,
    pub constants: ConstantPool,
    pub local_count: u32,
    pub functions: Vec<FunctionProto>,
    pub struct_defs: Vec<StructDef>,
    pub enum_defs: Vec<EnumDef>,
    pub map_types: Vec<Type>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<VariantDef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariantDef {
    pub name: String,
    pub arity: u32,
}

fn bad(message: impl Into<String>) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidBytecode, message)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeKind {
    Main,
    Function,
}

const MAX_LOCALS: u32 = 1 << 20;

impl Chunk {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn emit(&mut self, instruction: Instruction, pos: Position) -> usize {
        self.code.push(instruction);
        self.positions.push(pos);
        self.code.len() - 1
    }

    pub fn position_at(&self, index: usize) -> Position {
        self.positions
            .get(index)
            .copied()
            .unwrap_or(Position::UNKNOWN)
    }

    pub fn validate(&self) -> Result<()> {
        let locals = std::iter::once(self.local_count).chain(self.functions.iter().map(|f| f.local_count));
        if let Some(count) = locals.into_iter().find(|&count| count > MAX_LOCALS) {
            return Err(bad(format!(
                "too many local variables ({count}); the limit is {MAX_LOCALS}"
            )));
        }
        for ty in &self.map_types {
            let valid_key = ty.map_parts().map_or(false, |(key, _)| {
                matches!(
                    key,
                    Type::Int | Type::Float | Type::String | Type::Bool | Type::Any | Type::ERASED
                )
            });
            if !valid_key {
                return Err(bad(format!("invalid mapping type {ty} in the map type table")));
            }
        }
        self.validate_code(&self.code, &self.positions, self.local_count, CodeKind::Main)?;
        for function in &self.functions {
            let name = function.name.as_deref().unwrap_or("<anonymous>");
            if (function.params.len() as u64) > u64::from(function.local_count) {
                return Err(bad(format!(
                    "function '{name}' has more parameters than local slots"
                )));
            }
            self.validate_code(
                &function.code,
                &function.positions,
                function.local_count,
                CodeKind::Function,
            )
            .map_err(|e| ArgonError {
                message: format!("in function '{name}': {}", e.message),
                ..e
            })?;
        }
        Ok(())
    }

    fn validate_code(
        &self,
        code: &[Instruction],
        positions: &[Position],
        local_count: u32,
        kind: CodeKind,
    ) -> Result<()> {
        let len = code.len();
        if len == 0 {
            return Err(bad("bytecode is empty"));
        }
        if positions.len() != len {
            return Err(bad("position table does not match instruction count"));
        }
        let position_at = |index: usize| positions.get(index).copied().unwrap_or(Position::UNKNOWN);
        let terminator = if kind == CodeKind::Main {
            Instruction::Halt
        } else {
            Instruction::Return
        };
        if code[len - 1] != terminator {
            return Err(bad(format!("bytecode does not end with {terminator}")).at(position_at(len - 1)));
        }
        for (index, instruction) in code.iter().enumerate() {
            let fail = |message: String| bad(message).at(position_at(index));
            match *instruction {
                Instruction::Constant(c) if c as usize >= self.constants.len() => {
                    return Err(fail(format!(
                        "CONSTANT {c} is outside the constant pool (size {})",
                        self.constants.len()
                    )));
                }
                Instruction::LoadLocal(s)
                | Instruction::StoreLocal(s)
                | Instruction::NewCell(s)
                | Instruction::NewEmptyCell(s)
                | Instruction::BoxLocal(s)
                | Instruction::LoadCell(s)
                | Instruction::StoreCell(s)
                | Instruction::PushCell(s)
                    if s >= local_count =>
                {
                    return Err(fail(format!(
                        "{} {s} is outside the local slots (count {local_count})",
                        instruction.mnemonic()
                    )));
                }
                Instruction::BinaryLocals(o)
                | Instruction::BinaryLocalConst(o)
                | Instruction::BinaryConst(o) => {
                    let Some((_, a, b)) = unpack_fused(o) else {
                        return Err(fail(format!("fused instruction has an invalid operator ({o})")));
                    };
                    let valid = match instruction {
                        Instruction::BinaryLocals(_) => a < local_count && b < local_count,
                        Instruction::BinaryLocalConst(_) => {
                            a < local_count && (b as usize) < self.constants.len()
                        }
                        _ => (b as usize) < self.constants.len(),
                    };
                    if !valid {
                        return Err(fail(format!(
                            "{} refers to a missing local or constant",
                            instruction.mnemonic()
                        )));
                    }
                }
                Instruction::NewStruct(d) if d as usize >= self.struct_defs.len() => {
                    return Err(fail(format!("NEW_STRUCT {d} names a struct that is not defined")));
                }
                Instruction::GetField(c) | Instruction::SetField(c)
                    if !matches!(self.constants.get(c), Some(Constant::Str(_))) =>
                {
                    return Err(fail(format!("{} {c} needs a String constant", instruction.mnemonic())));
                }
                Instruction::NewVariant(pack) | Instruction::MatchVariant(pack)
                    if self
                        .enum_defs
                        .get((pack >> 16) as usize)
                        .map_or(true, |def| (pack & 0xFFFF) as usize >= def.variants.len()) =>
                {
                    return Err(fail(format!("{} {pack} names a variant that is not defined", instruction.mnemonic())));
                }
                Instruction::ForInit(s) | Instruction::ForNext(s)
                    if u64::from(s) + 2 >= u64::from(local_count) =>
                {
                    return Err(fail(format!(
                        "{} {s} needs three local slots (count {local_count})",
                        instruction.mnemonic()
                    )));
                }
                Instruction::ForTest(operand)
                    if u64::from(operand >> 1) + 2 >= u64::from(local_count) =>
                {
                    return Err(fail(format!(
                        "FOR_TEST {} needs three local slots (count {local_count})",
                        operand >> 1
                    )));
                }
                Instruction::NewMap(t) | Instruction::AssertMap(t)
                    if t as usize >= self.map_types.len() =>
                {
                    return Err(fail(format!(
                        "{} {t} names a mapping type that is not defined",
                        instruction.mnemonic()
                    )));
                }
                Instruction::IterInit(operand)
                    if u64::from(operand >> 1) + 2 >= u64::from(local_count) =>
                {
                    return Err(fail(format!(
                        "ITER_INIT {} needs three local slots (count {local_count})",
                        operand >> 1
                    )));
                }
                Instruction::IterTest(s) | Instruction::IterEntry(s)
                    if u64::from(s) + 2 >= u64::from(local_count) =>
                {
                    return Err(fail(format!(
                        "{} {s} needs three local slots (count {local_count})",
                        instruction.mnemonic()
                    )));
                }
                Instruction::Jump(offset)
                | Instruction::JumpIfFalse(offset)
                | Instruction::TryEnter(offset) => {
                    let target = (index + 1).checked_add(offset as usize);
                    if target.map_or(true, |t| t >= len) {
                        return Err(fail(format!(
                            "{} {offset} jumps past the end of the bytecode",
                            instruction.mnemonic()
                        )));
                    }
                }
                Instruction::Loop(offset) if offset as usize > index + 1 => {
                    return Err(fail(format!(
                        "LOOP {offset} jumps before the start of the bytecode"
                    )));
                }
                Instruction::AssertType(Type::Any | Type::Null) => {
                    return Err(fail("ASSERT_TYPE cannot assert type Any or Null".to_string()));
                }
                Instruction::MakeFunction(f) if f as usize >= self.functions.len() => {
                    return Err(fail(format!(
                        "MAKE_FUNCTION {f} refers to a missing function (count {})",
                        self.functions.len()
                    )));
                }
                Instruction::CallMethodDyn(operand)
                    if !matches!(self.constants.get(operand >> 8), Some(Constant::Str(_))) =>
                {
                    return Err(fail(format!(
                        "CALL_METHOD_DYN {} needs a String constant",
                        operand >> 8
                    )));
                }
                Instruction::MakeClosure(operand) if (operand >> 8) as usize >= self.functions.len() => {
                    return Err(fail(format!(
                        "MAKE_CLOSURE {} refers to a missing function (count {})",
                        operand >> 8,
                        self.functions.len()
                    )));
                }
                Instruction::LoadCapture(_) | Instruction::StoreCapture(_) | Instruction::PushCapture(_)
                    if kind == CodeKind::Main =>
                {
                    return Err(fail(format!(
                        "{} outside of a function: the main code captures nothing",
                        instruction.mnemonic()
                    )));
                }
                Instruction::Halt if kind == CodeKind::Function => {
                    return Err(fail("HALT inside a function".to_string()));
                }
                Instruction::Return if kind == CodeKind::Main => {
                    return Err(fail("RETURN outside of a function".to_string()));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        let fused = self
            .code
            .iter()
            .chain(self.functions.iter().flat_map(|f| f.code.iter()))
            .any(|i| (81..=83).contains(&i.opcode()));
        let version = if fused { FUSED_VERSION } else { FORMAT_VERSION };
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&self.local_count.to_le_bytes());
        out.extend_from_slice(&(self.constants.len() as u32).to_le_bytes());
        for constant in self.constants.iter() {
            match constant {
                Constant::Int(n) => {
                    out.push(0);
                    out.extend_from_slice(&n.to_le_bytes());
                }
                Constant::Float(n) => {
                    out.push(1);
                    out.extend_from_slice(&n.to_bits().to_le_bytes());
                }
                Constant::Bool(b) => {
                    out.push(2);
                    out.push(u8::from(*b));
                }
                Constant::Str(s) => {
                    out.push(3);
                    write_string(&mut out, s);
                }
                Constant::Num(kind, text) => {
                    out.push(4);
                    out.push(kind.tag());
                    write_string(&mut out, text);
                }
            }
        }
        write_code(&mut out, &self.code, &self.positions);
        out.extend_from_slice(&(self.functions.len() as u32).to_le_bytes());
        for function in &self.functions {
            match &function.name {
                Some(name) => {
                    out.push(1);
                    write_string(&mut out, name);
                }
                None => out.push(0),
            }
            out.extend_from_slice(&(function.params.len() as u32).to_le_bytes());
            for param in &function.params {
                write_string(&mut out, &param.name);
                write_type(&mut out, param.ty);
                write_default(&mut out, param.default.as_ref());
                out.extend_from_slice(&(param.pos.line as u32).to_le_bytes());
                out.extend_from_slice(&(param.pos.column as u32).to_le_bytes());
            }
            write_type(&mut out, function.return_type);
            out.extend_from_slice(&function.local_count.to_le_bytes());
            out.push(u8::from(function.is_async));
            write_code(&mut out, &function.code, &function.positions);
        }
        out.extend_from_slice(&(self.struct_defs.len() as u32).to_le_bytes());
        for def in &self.struct_defs {
            write_string(&mut out, &def.name);
            out.extend_from_slice(&(def.fields.len() as u32).to_le_bytes());
            for field in &def.fields {
                write_string(&mut out, field);
            }
        }
        out.extend_from_slice(&(self.enum_defs.len() as u32).to_le_bytes());
        for def in &self.enum_defs {
            write_string(&mut out, &def.name);
            out.extend_from_slice(&(def.variants.len() as u32).to_le_bytes());
            for variant in &def.variants {
                write_string(&mut out, &variant.name);
                out.extend_from_slice(&variant.arity.to_le_bytes());
            }
        }
        out.extend_from_slice(&(self.map_types.len() as u32).to_le_bytes());
        for ty in &self.map_types {
            write_map_type(&mut out, *ty);
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Chunk> {
        let mut reader = Reader { bytes, offset: 0 };
        if reader.take(4)? != MAGIC {
            return Err(bad("not an Argon bytecode file (bad magic number)"));
        }
        let version = reader.u16()?;
        if version != FUSED_VERSION && !(MIN_FORMAT_VERSION..=FORMAT_VERSION).contains(&version) {
            return Err(bad(format!(
                "unsupported bytecode version {version} (supported: {MIN_FORMAT_VERSION} to {FORMAT_VERSION}, or {FUSED_VERSION} for fused code)"
            )));
        }
        let local_count = reader.u32()?;
        let const_count = reader.u32()?;
        let mut constants = ConstantPool::new();
        for _ in 0..const_count {
            let constant = match reader.u8()? {
                0 => Constant::Int(reader.i64()?),
                1 => Constant::Float(f64::from_bits(reader.u64()?)),
                2 => match reader.u8()? {
                    0 => Constant::Bool(false),
                    1 => Constant::Bool(true),
                    other => return Err(bad(format!("invalid Bool constant byte {other}"))),
                },
                3 => Constant::Str(reader.string()?),
                4 if version >= 14 => {
                    let kind = reader.u8()?;
                    let kind = NumKind::from_tag(kind)
                        .ok_or_else(|| bad(format!("invalid number kind {kind}")))?;
                    let text = reader.string()?;
                    Num::parse(kind, &text).map_err(|_| bad(format!("invalid {} constant '{text}'", kind.name())))?;
                    Constant::Num(kind, text)
                }
                other => return Err(bad(format!("invalid constant tag {other}"))),
            };
            constants.add(constant)?;
        }
        if constants.len() != const_count as usize {
            return Err(bad("constant pool contains duplicate entries"));
        }
        let (code, positions) = read_code(&mut reader)?;
        let mut chunk = Chunk {
            code,
            positions,
            constants,
            local_count,
            functions: Vec::new(),
            struct_defs: Vec::new(),
            enum_defs: Vec::new(),
            map_types: Vec::new(),
        };
        if version >= 4 {
            let function_count = reader.u32()? as usize;
            for _ in 0..function_count {
                let name = match reader.u8()? {
                    0 => None,
                    1 => Some(reader.string()?),
                    other => return Err(bad(format!("invalid function name flag {other}"))),
                };
                let param_count = reader.u32()? as usize;
                let mut params = Vec::with_capacity(param_count.min(1 << 10));
                for _ in 0..param_count {
                    let name = reader.string()?;
                    let ty = read_type(&mut reader)?;
                    let default = read_default(&mut reader)?;
                    let line = reader.u32()? as usize;
                    let column = reader.u32()? as usize;
                    params.push(Param {
                        name,
                        ty,
                        default,
                        pos: Position::new(line, column),
                    });
                }
                let return_type = read_type(&mut reader)?;
                let local_count = reader.u32()?;
                let is_async = if version >= 13 { reader.u8()? != 0 } else { false };
                let (code, positions) = read_code(&mut reader)?;
                chunk.functions.push(FunctionProto {
                    name,
                    params,
                    return_type,
                    local_count,
                    code,
                    positions,
                    is_async,
                });
            }
        }
        if version >= 8 {
            let struct_count = reader.u32()? as usize;
            for _ in 0..struct_count {
                let name = reader.string()?;
                let field_count = reader.u32()? as usize;
                let mut fields = Vec::with_capacity(field_count.min(1 << 10));
                for _ in 0..field_count {
                    fields.push(reader.string()?);
                }
                chunk.struct_defs.push(StructDef { name, fields });
            }
            let enum_count = reader.u32()? as usize;
            for _ in 0..enum_count {
                let name = reader.string()?;
                let variant_count = reader.u32()? as usize;
                let mut variants = Vec::with_capacity(variant_count.min(1 << 10));
                for _ in 0..variant_count {
                    let variant_name = reader.string()?;
                    let arity = reader.u32()?;
                    variants.push(VariantDef {
                        name: variant_name,
                        arity,
                    });
                }
                chunk.enum_defs.push(EnumDef { name, variants });
            }
        }
        if version >= 10 {
            let map_count = reader.u32()? as usize;
            for _ in 0..map_count {
                chunk.map_types.push(read_map_type(&mut reader, 0)?);
            }
        }
        if reader.offset != bytes.len() {
            return Err(bad("trailing bytes after the end of the bytecode"));
        }
        chunk.validate()?;
        Ok(chunk)
    }

    pub fn disassemble(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "== chunk: {} instructions, {} constants, {} locals, {} functions ==",
            self.code.len(),
            self.constants.len(),
            self.local_count,
            self.functions.len()
        );
        self.disassemble_code(&mut out, &self.code, &self.positions);
        for (index, function) in self.functions.iter().enumerate() {
            let params: Vec<String> = function
                .params
                .iter()
                .map(|p| match p.ty {
                    Some(ty) => format!("{}: {ty}", p.name),
                    None => p.name.clone(),
                })
                .collect();
            let _ = writeln!(
                out,
                "== fn #{index} {}({}){} : {} locals ==",
                function.name.as_deref().unwrap_or("<anonymous>"),
                params.join(", "),
                function
                    .return_type
                    .map_or(String::new(), |ty| format!(" -> {ty}")),
                function.local_count
            );
            self.disassemble_code(&mut out, &function.code, &function.positions);
        }
        out
    }

    fn disassemble_code(&self, out: &mut String, code: &[Instruction], positions: &[Position]) {
        for (index, instruction) in code.iter().enumerate() {
            let pos = positions.get(index).copied().unwrap_or(Position::UNKNOWN);
            let location = if pos.is_known() {
                format!("{}:{}", pos.line, pos.column)
            } else {
                "-".to_string()
            };
            let _ = write!(out, "{index:04}  {location:<7}  {instruction:<18}");
            match instruction {
                Instruction::Constant(c) => {
                    if let Some(constant) = self.constants.get(*c) {
                        let _ = write!(out, " ; {constant:?}");
                    }
                }
                Instruction::Jump(o) | Instruction::JumpIfFalse(o) => {
                    let _ = write!(out, " ; -> {:04}", index + 1 + *o as usize);
                }
                Instruction::Loop(o) => {
                    let _ = write!(out, " ; -> {:04}", (index + 1).saturating_sub(*o as usize));
                }
                Instruction::NewMap(t) | Instruction::AssertMap(t) => {
                    if let Some(ty) = self.map_types.get(*t as usize) {
                        let _ = write!(out, " ; {ty}");
                    }
                }
                Instruction::MakeClosure(o) => {
                    if let Some(function) = self.functions.get((*o >> 8) as usize) {
                        let _ = write!(
                            out,
                            " ; {}",
                            function.name.as_deref().unwrap_or("<anonymous>")
                        );
                    }
                }
                Instruction::MakeFunction(f) => {
                    if let Some(function) = self.functions.get(*f as usize) {
                        let _ = write!(
                            out,
                            " ; {}",
                            function.name.as_deref().unwrap_or("<anonymous>")
                        );
                    }
                }
                _ => {}
            }
            out.push(char::from(10));
        }
    }
}

const NO_TYPE: u32 = u32::MAX;

fn write_string(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

fn write_type(out: &mut Vec<u8>, ty: Option<Type>) {
    out.extend_from_slice(&ty.map_or(NO_TYPE, Type::tag).to_le_bytes());
}

fn write_map_type(out: &mut Vec<u8>, ty: Type) {
    if let Some((key, value)) = ty.map_parts() {
        out.push(1);
        write_map_type(out, key);
        write_map_type(out, value);
        return;
    }
    match ty {
        Type::ERASED => out.push(3),
        Type::Named(index) => {
            out.push(2);
            let name = generic_types::lookup(index).map_or(String::new(), |entry| entry.name);
            write_string(out, &name);
        }
        plain => {
            out.push(0);
            out.extend_from_slice(&plain.tag().to_le_bytes());
        }
    }
}

const MAX_TYPE_DEPTH: usize = 200;

fn read_map_type(reader: &mut Reader<'_>, depth: usize) -> Result<Type> {
    if depth > MAX_TYPE_DEPTH {
        return Err(bad("mapping type is nested too deeply"));
    }
    Ok(match reader.u8()? {
        0 => {
            let tag = reader.u32()?;
            Type::from_tag(tag).ok_or_else(|| bad(format!("invalid type tag {tag}")))?
        }
        1 => {
            let key = read_map_type(reader, depth + 1)?;
            let value = read_map_type(reader, depth + 1)?;
            Type::map_of(key, value)
        }
        2 => generic_types::intern(&reader.string()?, &[]),
        3 => Type::ERASED,
        other => return Err(bad(format!("invalid mapping type kind {other}"))),
    })
}

fn write_default(out: &mut Vec<u8>, default: Option<&Literal>) {
    match default {
        None => out.push(0),
        Some(Literal::Null) => out.push(1),
        Some(Literal::Int(n)) => {
            out.push(2);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Some(Literal::Float(n)) => {
            out.push(3);
            out.extend_from_slice(&n.to_bits().to_le_bytes());
        }
        Some(Literal::Bool(b)) => {
            out.push(4);
            out.push(u8::from(*b));
        }
        Some(Literal::Str(s)) => {
            out.push(5);
            write_string(out, s);
        }
        Some(Literal::Num(kind, text)) => {
            out.push(6);
            out.push(kind.tag());
            write_string(out, text);
        }
    }
}

fn write_code(out: &mut Vec<u8>, code: &[Instruction], positions: &[Position]) {
    out.extend_from_slice(&(code.len() as u32).to_le_bytes());
    for (instruction, pos) in code.iter().zip(positions) {
        out.push(instruction.opcode());
        if let Some(operand) = instruction.operand() {
            out.extend_from_slice(&operand.to_le_bytes());
        }
        out.extend_from_slice(&(pos.line as u32).to_le_bytes());
        out.extend_from_slice(&(pos.column as u32).to_le_bytes());
    }
}

fn read_type(reader: &mut Reader<'_>) -> Result<Option<Type>> {
    match reader.u32()? {
        NO_TYPE => Ok(None),
        tag => Type::from_tag(tag)
            .map(Some)
            .ok_or_else(|| bad(format!("invalid type tag {tag}"))),
    }
}

fn read_default(reader: &mut Reader<'_>) -> Result<Option<Literal>> {
    Ok(match reader.u8()? {
        0 => None,
        1 => Some(Literal::Null),
        2 => Some(Literal::Int(reader.i64()?)),
        3 => Some(Literal::Float(f64::from_bits(reader.u64()?))),
        4 => match reader.u8()? {
            0 => Some(Literal::Bool(false)),
            1 => Some(Literal::Bool(true)),
            other => return Err(bad(format!("invalid Bool default byte {other}"))),
        },
        5 => Some(Literal::Str(reader.string()?)),
        6 => {
            let kind = reader.u8()?;
            let kind = NumKind::from_tag(kind).ok_or_else(|| bad(format!("invalid number kind {kind}")))?;
            let text = reader.string()?;
            Num::parse(kind, &text).map_err(|_| bad(format!("invalid {} default '{text}'", kind.name())))?;
            Some(Literal::Num(kind, text))
        }
        other => return Err(bad(format!("invalid default value kind {other}"))),
    })
}

fn read_code(reader: &mut Reader<'_>) -> Result<(Vec<Instruction>, Vec<Position>)> {
    let code_count = reader.u32()? as usize;
    let mut code = Vec::with_capacity(code_count.min(1 << 16));
    let mut positions = Vec::with_capacity(code_count.min(1 << 16));
    for _ in 0..code_count {
        let opcode = reader.u8()?;
        let operand = match Instruction::opcode_has_operand(opcode) {
            Some(true) => reader.u32()?,
            Some(false) => 0,
            None => return Err(bad(format!("invalid instruction opcode {opcode}"))),
        };
        let line = reader.u32()? as usize;
        let column = reader.u32()? as usize;
        code.push(Instruction::decode(opcode, operand)?);
        positions.push(Position::new(line, column));
    }
    Ok((code, positions))
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| bad("unexpected end of bytecode"))?;
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut buf = [0u8; N];
        buf.copy_from_slice(self.take(N)?);
        Ok(buf)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn string(&mut self) -> Result<String> {
        let len = self.u32()? as usize;
        let raw = self.take(len)?;
        std::str::from_utf8(raw)
            .map(str::to_string)
            .map_err(|_| bad("string is not valid UTF-8"))
    }
}
