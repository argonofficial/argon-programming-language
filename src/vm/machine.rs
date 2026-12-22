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

use super::arrays;
use super::builtins;
use super::calls;
use super::gc;
use super::io;
use super::maps;
use super::operations as ops;
use super::ranges;
use super::stack::Stack;
use super::value::{CellRef, Closure, FunctionRef, Value};
use crate::ast::Type;
use crate::builtin_modules::{self as native, NativeContext, NativeId};
use crate::builtins::{Builtin, ErrorField, Method};
use crate::compiler::instructions::{unpack_call, unpack_fused, BinaryOp};
use crate::compiler::{Chunk, Instruction};
use crate::errors::{trace_line, ArgonError, ErrorKind, Position, Result};
use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::rc::Rc;

mod tasks;

enum Flow {
    Continue,
    Halt,
}

fn bad(message: impl Into<String>) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidBytecode, message)
}

fn fused(operand: u32) -> Result<(BinaryOp, u32, u32)> {
    unpack_fused(operand).ok_or_else(|| bad("fused instruction has an invalid operator"))
}

fn apply(op: BinaryOp, left: &Value, right: &Value) -> Result<Value> {
    match op {
        BinaryOp::Add => ops::add(left, right),
        BinaryOp::Sub => ops::sub(left, right),
        BinaryOp::Mul => ops::mul(left, right),
        BinaryOp::Div => ops::div(left, right),
        BinaryOp::Mod => ops::rem(left, right),
        BinaryOp::Equal => Ok(ops::equal(left, right)),
        BinaryOp::NotEqual => Ok(ops::not_equal(left, right)),
        BinaryOp::Greater => ops::greater(left, right),
        BinaryOp::Less => ops::less(left, right),
        BinaryOp::GreaterEqual => ops::greater_equal(left, right),
        BinaryOp::LessEqual => ops::less_equal(left, right),
    }
}

struct Handler {
    frames: usize,
    stack: usize,
    target: usize,
}

fn new_cell(content: Option<Value>) -> CellRef {
    let cell = Rc::new(RefCell::new(content));
    gc::track_cell(&cell);
    cell
}

fn read_cell(cell: &CellRef) -> Result<Value> {
    cell.borrow().clone().ok_or_else(|| {
        ArgonError::new(
            ErrorKind::UndefinedVariable,
            "variable is used before it is initialized (a function that uses variables of its \
             surroundings can only be called after its declaration has run)",
        )
    })
}

struct Frame<'a> {
    code: &'a [Instruction],
    positions: &'a [Position],
    ip: usize,
    locals_base: usize,
    stack_base: usize,
    function: Option<usize>,
    captured: Option<FunctionRef>,
}

pub struct Vm<'a, W: Write, R: BufRead> {
    chunk: &'a Chunk,
    constants: Vec<Value>,
    /// One shared value per function: a function without captures never needs a new one.
    function_values: Vec<Value>,
    stack: Stack,
    locals: Vec<Option<Value>>,
    code: &'a [Instruction],
    positions: &'a [Position],
    ip: usize,
    locals_base: usize,
    stack_base: usize,
    current: Option<usize>,
    captured: Option<FunctionRef>,
    frames: Vec<Frame<'a>>,
    handlers: Vec<Handler>,
    structs: Vec<(Rc<str>, Rc<Vec<String>>)>,
    enums: Vec<(Rc<str>, Vec<(Rc<str>, usize)>)>,
    out: &'a mut W,
    input: &'a mut R,
    gc_on: bool,
    methods: std::collections::HashMap<String, usize>,
    task: Option<crate::tasks::TaskRef>,
    parked: std::collections::HashMap<u64, tasks::Exec<'a>>,
}

impl<'a, W: Write, R: BufRead> Vm<'a, W, R> {
    pub fn new(chunk: &'a Chunk, out: &'a mut W, input: &'a mut R) -> Result<Self> {
        chunk.validate()?;
        Ok(Vm {
            chunk,
            constants: chunk.constants.iter().map(Value::from).collect(),
            function_values: chunk
                .functions
                .iter()
                .enumerate()
                .map(|(id, f)| Value::Function(Closure::new_ref(id, f.name.as_deref())))
                .collect(),
            stack: Stack::new(),
            locals: vec![None; chunk.local_count as usize],
            code: &chunk.code,
            positions: &chunk.positions,
            ip: 0,
            locals_base: 0,
            stack_base: 0,
            current: None,
            captured: None,
            frames: Vec::new(),
            handlers: Vec::new(),
            structs: chunk
                .struct_defs
                .iter()
                .map(|def| (Rc::from(def.name.as_str()), Rc::new(def.fields.clone())))
                .collect(),
            enums: chunk
                .enum_defs
                .iter()
                .map(|def| {
                    (
                        Rc::from(def.name.as_str()),
                        def.variants
                            .iter()
                            .map(|v| (Rc::from(v.name.as_str()), v.arity as usize))
                            .collect(),
                    )
                })
                .collect(),
            out,
            input,
            gc_on: false,
            methods: chunk
                .functions
                .iter()
                .enumerate()
                .filter_map(|(index, function)| {
                    let name = function.name.as_ref()?;
                    name.contains('.').then(|| (name.clone(), index))
                })
                .collect(),
            task: None,
            parked: std::collections::HashMap::new(),
        })
    }

    pub fn run(&mut self) -> Result<()> {
        let session = gc::Session::begin();
        self.gc_on = session.is_some();
        crate::tasks::reset();
        let result = self.dispatch_loop();
        self.drop_tasks();
        self.gc_on = false;
        drop(session);
        let flushed = self.out.flush().map_err(ArgonError::from);
        result.and(flushed)
    }

    #[inline]
    fn gc_safe_point(&mut self) {
        if self.gc_on && gc::due() {
            if gc::full_due() {
                self.collect_garbage();
            } else {
                gc::collect_young();
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn collect_garbage(&mut self) {
        let running: Vec<Value> = self
            .captured
            .iter()
            .chain(self.frames.iter().filter_map(|frame| frame.captured.as_ref()))
            .map(|closure| Value::Function(Rc::clone(closure)))
            .collect();
        let task_roots = self.task_roots();
        let roots = self
            .constants
            .iter()
            .chain(self.stack.iter())
            .chain(self.locals.iter().flatten())
            .chain(running.iter())
            .chain(task_roots.iter());
        gc::collect(roots);
    }

    fn dispatch_loop(&mut self) -> Result<()> {
        loop {
            let Some(&instruction) = self.code.get(self.ip) else {
                return Err(bad("instruction pointer ran past the end of the bytecode"));
            };
            let at = self.ip;
            self.ip += 1;
            if self.fast_step(instruction) {
                continue;
            }
            match self.execute(instruction) {
                Ok(Flow::Continue) => {}
                Ok(Flow::Halt) => return Ok(()),
                Err(error) => {
                    let mut error =
                        error.at(self.positions.get(at).copied().unwrap_or(Position::UNKNOWN));
                    loop {
                        let Err(unhandled) = self.unwind(error) else { break };
                        match self.unhandled(unhandled)? {
                            Some(next) => error = next,
                            None => break,
                        }
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn fast_step(&mut self, instruction: Instruction) -> bool {
        match instruction {
            Instruction::Constant(index) => match self.constants.get(index as usize) {
                Some(value) => {
                    let value = value.clone();
                    self.stack.push(value);
                    true
                }
                None => false,
            },
            Instruction::LoadLocal(slot) => {
                match self.locals.get(self.locals_base.saturating_add(slot as usize)) {
                    Some(Some(value)) => {
                        let value = value.clone();
                        self.stack.push(value);
                        true
                    }
                    _ => false,
                }
            }
            Instruction::StoreLocal(slot) => {
                let index = self.locals_base.saturating_add(slot as usize);
                if index >= self.locals.len() {
                    return false;
                }
                match self.stack.pop_opt() {
                    Some(value) => {
                        self.locals[index] = Some(value);
                        true
                    }
                    None => false,
                }
            }
            Instruction::BinaryLocals(operand) => {
                let Some((op, a, b)) = unpack_fused(operand) else { return false };
                match (self.int_local(a), self.int_local(b)) {
                    (Some(a), Some(b)) => self.push_int_result(op, a, b),
                    _ => false,
                }
            }
            Instruction::BinaryLocalConst(operand) => {
                let Some((op, a, b)) = unpack_fused(operand) else { return false };
                match (self.int_local(a), self.constants.get(b as usize)) {
                    (Some(a), Some(&Value::Int(b))) => self.push_int_result(op, a, b),
                    _ => false,
                }
            }
            Instruction::Add => self.stack.int_binary(i64::checked_add),
            Instruction::Sub => self.stack.int_binary(i64::checked_sub),
            Instruction::Mul => self.stack.int_binary(i64::checked_mul),
            Instruction::Div => self.stack.int_binary(i64::checked_div),
            Instruction::Mod => self.stack.int_binary(i64::checked_rem),
            Instruction::Equal => self.stack.int_compare(|a, b| a == b),
            Instruction::NotEqual => self.stack.int_compare(|a, b| a != b),
            Instruction::Greater => self.stack.int_compare(|a, b| a > b),
            Instruction::Less => self.stack.int_compare(|a, b| a < b),
            Instruction::GreaterEqual => self.stack.int_compare(|a, b| a >= b),
            Instruction::LessEqual => self.stack.int_compare(|a, b| a <= b),
            Instruction::Jump(offset) => match self.ip.checked_add(offset as usize) {
                Some(target) => {
                    self.ip = target;
                    true
                }
                None => false,
            },
            Instruction::Loop(offset) => match self.ip.checked_sub(offset as usize) {
                Some(target) => {
                    self.ip = target;
                    true
                }
                None => false,
            },
            Instruction::JumpIfFalse(offset) => {
                let Some(target) = self.ip.checked_add(offset as usize) else {
                    return false;
                };
                match self.stack.pop_bool() {
                    Some(holds) => {
                        if !holds {
                            self.ip = target;
                        }
                        true
                    }
                    None => false,
                }
            }
            Instruction::ForTest(operand) => {
                let slot = operand >> 1;
                let (Some(counter), Some(end), Some(step)) =
                    (self.int_local(slot), self.int_local(slot + 1), self.int_local(slot + 2))
                else {
                    return false;
                };
                self.stack
                    .push(Value::Bool(ranges::in_range(counter, end, step, operand & 1 == 1)));
                true
            }
            Instruction::ForNext(slot) => {
                let (Some(counter), Some(step)) = (self.int_local(slot), self.int_local(slot + 2))
                else {
                    return false;
                };
                match ranges::next_counter(counter, step) {
                    Some(next) => {
                        let index = self.locals_base.saturating_add(slot as usize);
                        self.locals[index] = Some(Value::Int(next));
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }

    fn constant(&self, index: u32) -> Result<&Value> {
        self.constants
            .get(index as usize)
            .ok_or_else(|| bad(format!("constant index {index} out of range")))
    }

    /// Fast path of a fused operator; `false` leaves overflow and errors to the slow path.
    #[inline(always)]
    fn push_int_result(&mut self, op: BinaryOp, a: i64, b: i64) -> bool {
        let value = match op {
            BinaryOp::Add => a.checked_add(b).map(Value::Int),
            BinaryOp::Sub => a.checked_sub(b).map(Value::Int),
            BinaryOp::Mul => a.checked_mul(b).map(Value::Int),
            BinaryOp::Div => a.checked_div(b).map(Value::Int),
            BinaryOp::Mod => a.checked_rem(b).map(Value::Int),
            BinaryOp::Equal => Some(Value::Bool(a == b)),
            BinaryOp::NotEqual => Some(Value::Bool(a != b)),
            BinaryOp::Greater => Some(Value::Bool(a > b)),
            BinaryOp::Less => Some(Value::Bool(a < b)),
            BinaryOp::GreaterEqual => Some(Value::Bool(a >= b)),
            BinaryOp::LessEqual => Some(Value::Bool(a <= b)),
        };
        value.map(|value| self.stack.push(value)).is_some()
    }

    #[inline(always)]
    fn int_local(&self, slot: u32) -> Option<i64> {
        match self.locals.get(self.locals_base.saturating_add(slot as usize)) {
            Some(Some(Value::Int(n))) => Some(*n),
            _ => None,
        }
    }

    fn unwind(&mut self, mut error: ArgonError) -> Result<()> {
        if !error.kind.is_catchable() {
            return Err(error);
        }
        let Some(handler) = self.handlers.pop() else {
            return Err(error);
        };
        if error.trace.is_empty() {
            error.trace = self.stack_trace(&error);
        }
        while self.frames.len() > handler.frames {
            self.stack.truncate(self.stack_base);
            self.locals.truncate(self.locals_base);
            let Some(frame) = self.frames.pop() else {
                break;
            };
            self.code = frame.code;
            self.positions = frame.positions;
            self.ip = frame.ip;
            self.locals_base = frame.locals_base;
            self.stack_base = frame.stack_base;
            self.current = frame.function;
            self.captured = frame.captured;
        }
        self.stack.truncate(handler.stack);
        self.ip = handler.target;
        self.stack.push(Value::Error(Rc::new(error)));
        Ok(())
    }

    fn stack_trace(&self, error: &ArgonError) -> Vec<String> {
        let name_of = |function: Option<usize>| match function {
            None => "<main>".to_string(),
            Some(id) => self
                .chunk
                .functions
                .get(id)
                .and_then(|proto| proto.name.clone())
                .unwrap_or_else(|| "<anonymous>".to_string()),
        };
        let mut lines = vec![trace_line(&name_of(self.current), error.line, error.column)];
        for frame in self.frames.iter().rev() {
            let call = frame
                .positions
                .get(frame.ip.saturating_sub(1))
                .copied()
                .unwrap_or(Position::UNKNOWN);
            let (line, column) = if call.is_known() {
                (Some(call.line), Some(call.column))
            } else {
                (None, None)
            };
            lines.push(trace_line(&name_of(frame.function), line, column));
        }
        lines
    }

    fn binary(&mut self, op: fn(&Value, &Value) -> Result<Value>) -> Result<()> {
        let right = self.stack.pop()?;
        let left = self.stack.pop()?;
        self.stack.push(op(&left, &right)?);
        Ok(())
    }

    fn jump_forward(&mut self, offset: u32) -> Result<()> {
        self.ip = self
            .ip
            .checked_add(offset as usize)
            .ok_or_else(|| bad("jump target overflow"))?;
        Ok(())
    }

    fn local_index(&self, slot: u32) -> usize {
        self.locals_base.saturating_add(slot as usize)
    }

    fn member_callee(&self, receiver: &Value, name: &str) -> Result<(Value, bool)> {
        let owner = match receiver {
            Value::Struct(data) => {
                if let Some(index) = data.field_index(name) {
                    let field = data.fields.borrow()[index].clone();
                    return Ok((field, false));
                }
                Rc::clone(&data.name)
            }
            Value::Enum(data) => Rc::clone(&data.name),
            other => return builtins::read_property(other, name).map(|value| (value, false)),
        };
        let key = format!("{owner}.{name}");
        match self.methods.get(&key) {
            Some(&index) => Ok((Value::Function(Closure::new_ref(index, Some(&key))), true)),
            None => Err(builtins::no_member(receiver, name)),
        }
    }

    fn field_name(&self, index: u32) -> Result<Rc<str>> {
        match self.constants.get(index as usize) {
            Some(Value::Str(name)) => Ok(Rc::clone(name)),
            _ => Err(bad(format!("constant {index} is not a field name"))),
        }
    }

    fn local_value(&self, slot: u32) -> Result<&Value> {
        match self.locals.get(self.local_index(slot)) {
            Some(Some(value)) => Ok(value),
            Some(None) => Err(bad(format!("local slot {slot} is read before it is set"))),
            None => Err(bad(format!("local slot {slot} out of range"))),
        }
    }

    fn cell_at(&self, slot: u32) -> Result<CellRef> {
        match self.locals.get(self.local_index(slot)) {
            Some(Some(Value::Cell(cell))) => Ok(Rc::clone(cell)),
            Some(_) => Err(bad(format!("local slot {slot} does not hold a cell"))),
            None => Err(bad(format!("local slot {slot} out of range"))),
        }
    }

    fn captured_cell(&self, index: u32) -> Result<CellRef> {
        match self.captured.as_ref().and_then(|closure| closure.captured.get(index as usize)) {
            Some(Value::Cell(cell)) => Ok(Rc::clone(cell)),
            _ => Err(bad(format!("captured variable {index} does not exist"))),
        }
    }

    fn map_type(&self, index: u32) -> Result<Type> {
        self.chunk
            .map_types
            .get(index as usize)
            .copied()
            .ok_or_else(|| bad(format!("mapping type {index} is not defined")))
    }

    fn local_int(&self, slot: u32) -> Result<i64> {
        match self.locals.get(self.local_index(slot)) {
            Some(Some(Value::Int(n))) => Ok(*n),
            Some(_) => Err(bad(format!("local slot {slot} does not hold a loop counter"))),
            None => Err(bad(format!("local slot {slot} out of range"))),
        }
    }

    fn set_local(&mut self, slot: u32, value: Value) -> Result<()> {
        let index = self.local_index(slot);
        match self.locals.get_mut(index) {
            Some(cell) => {
                *cell = Some(value);
                Ok(())
            }
            None => Err(bad(format!("local slot {slot} out of range"))),
        }
    }

    fn pop_int(&mut self, what: &str) -> Result<i64> {
        match self.stack.pop()? {
            Value::Int(n) => Ok(n),
            other => Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("{what} must be an Int, found {}", other.type_of()),
            )),
        }
    }

    fn call(&mut self, argc: u32) -> Result<()> {
        self.call_with(argc, true)
    }

    fn call_with(&mut self, argc: u32, spawn: bool) -> Result<()> {
        let args = self.stack.pop_many(argc as usize)?;
        let callee = self.stack.pop()?;
        let Value::Function(closure) = &callee else {
            return Err(calls::not_callable(&callee));
        };
        let id = closure.id;
        let chunk: &'a Chunk = self.chunk;
        let proto = chunk
            .functions
            .get(id)
            .ok_or_else(|| bad(format!("call of missing function {id}")))?;
        let limit = calls::depth_limit(!self.on_root());
        if self.frames.len() >= limit {
            return Err(calls::call_depth_exceeded(limit));
        }
        let bound = calls::bind_arguments(proto.name.as_deref(), &proto.params, args)?;
        if spawn && proto.is_async {
            return self.spawn_async(callee.clone(), bound, proto.name.as_deref());
        }

        let captured = if closure.captured.is_empty() {
            None
        } else {
            Some(Rc::clone(closure))
        };
        self.frames.push(Frame {
            code: self.code,
            positions: self.positions,
            ip: self.ip,
            locals_base: self.locals_base,
            stack_base: self.stack_base,
            function: self.current,
            captured: std::mem::replace(&mut self.captured, captured),
        });
        self.code = &proto.code;
        self.positions = &proto.positions;
        self.ip = 0;
        self.locals_base = self.locals.len();
        self.locals.extend(bound.into_iter().map(Some));
        self.locals
            .resize(self.locals_base + proto.local_count as usize, None);
        self.stack_base = self.stack.len();
        self.current = Some(id);
        Ok(())
    }

    fn return_from_call(&mut self) -> Result<()> {
        let value = self.stack.pop()?;
        let id = self
            .current
            .ok_or_else(|| bad("RETURN outside of a function"))?;
        let chunk: &'a Chunk = self.chunk;
        let proto = chunk
            .functions
            .get(id)
            .ok_or_else(|| bad(format!("return from missing function {id}")))?;
        calls::check_return(proto.name.as_deref(), proto.return_type, &value)?;

        while self
            .handlers
            .last()
            .map_or(false, |handler| handler.frames >= self.frames.len())
        {
            self.handlers.pop();
        }

        self.stack.truncate(self.stack_base);
        self.locals.truncate(self.locals_base);
        let frame = self
            .frames
            .pop()
            .ok_or_else(|| bad("RETURN with no caller"))?;
        self.code = frame.code;
        self.positions = frame.positions;
        self.ip = frame.ip;
        self.locals_base = frame.locals_base;
        self.stack_base = frame.stack_base;
        self.current = frame.function;
        self.captured = frame.captured;
        self.stack.push(value);
        Ok(())
    }

    fn execute(&mut self, instruction: Instruction) -> Result<Flow> {
        match instruction {
            Instruction::Constant(index) => {
                let value = self
                    .constants
                    .get(index as usize)
                    .ok_or_else(|| bad(format!("constant index {index} out of range")))?
                    .clone();
                self.stack.push(value);
            }
            Instruction::Null => self.stack.push(Value::Null),
            Instruction::LoadLocal(slot) => match self.locals.get(self.local_index(slot)) {
                Some(Some(value)) => {
                    let value = value.clone();
                    self.stack.push(value);
                }
                Some(None) => return Err(bad(format!("read of uninitialized local slot {slot}"))),
                None => return Err(bad(format!("local slot {slot} out of range"))),
            },
            Instruction::StoreLocal(slot) => {
                let value = self.stack.pop()?;
                let index = self.local_index(slot);
                match self.locals.get_mut(index) {
                    Some(cell) => *cell = Some(value),
                    None => return Err(bad(format!("local slot {slot} out of range"))),
                }
            }
            Instruction::Pop => {
                self.stack.pop()?;
            }
            Instruction::Dup => {
                let value = self.stack.peek()?.clone();
                self.stack.push(value);
            }

            Instruction::Add => {
                if !self.stack.int_binary(i64::checked_add) {
                    self.binary(ops::add)?
                }
            }
            Instruction::Sub => {
                if !self.stack.int_binary(i64::checked_sub) {
                    self.binary(ops::sub)?
                }
            }
            Instruction::Mul => {
                if !self.stack.int_binary(i64::checked_mul) {
                    self.binary(ops::mul)?
                }
            }
            Instruction::Div => {
                if !self.stack.int_binary(i64::checked_div) {
                    self.binary(ops::div)?
                }
            }
            Instruction::Mod => {
                if !self.stack.int_binary(i64::checked_rem) {
                    self.binary(ops::rem)?
                }
            }
            Instruction::Negate => {
                let value = self.stack.pop()?;
                self.stack.push(ops::negate(&value)?);
            }

            Instruction::Equal => {
                if !self.stack.int_compare(|a, b| a == b) {
                    self.binary(|l, r| Ok(ops::equal(l, r)))?
                }
            }
            Instruction::NotEqual => {
                if !self.stack.int_compare(|a, b| a != b) {
                    self.binary(|l, r| Ok(ops::not_equal(l, r)))?
                }
            }
            Instruction::Greater => {
                if !self.stack.int_compare(|a, b| a > b) {
                    self.binary(ops::greater)?
                }
            }
            Instruction::Less => {
                if !self.stack.int_compare(|a, b| a < b) {
                    self.binary(ops::less)?
                }
            }
            Instruction::GreaterEqual => {
                if !self.stack.int_compare(|a, b| a >= b) {
                    self.binary(ops::greater_equal)?
                }
            }
            Instruction::LessEqual => {
                if !self.stack.int_compare(|a, b| a <= b) {
                    self.binary(ops::less_equal)?
                }
            }

            Instruction::And => self.binary(ops::and)?,
            Instruction::Or => self.binary(ops::or)?,
            Instruction::Not => {
                let value = self.stack.pop()?;
                self.stack.push(ops::not(&value)?);
            }

            Instruction::Jump(offset) => self.jump_forward(offset)?,
            Instruction::JumpIfFalse(offset) => {
                let holds = match self.stack.pop_bool() {
                    Some(holds) => holds,
                    None => {
                        let condition = self.stack.pop()?;
                        ops::expect_bool(&condition, "condition")?
                    }
                };
                if !holds {
                    self.jump_forward(offset)?;
                }
            }
            Instruction::Loop(offset) => {
                self.ip = self
                    .ip
                    .checked_sub(offset as usize)
                    .ok_or_else(|| bad("loop target before start of bytecode"))?;
            }

            Instruction::AssertType(expected) => {
                ops::type_assertion(self.stack.peek()?, expected)?;
            }
            Instruction::NewMap(index) => {
                self.gc_safe_point();
                let ty = self.map_type(index)?;
                self.stack.push(maps::new(ty));
            }
            Instruction::AssertMap(index) => {
                let ty = self.map_type(index)?;
                maps::assert_type(self.stack.peek()?, ty)?;
            }
            Instruction::IterInit(operand) => {
                let slot = operand >> 1;
                let iterable = self.stack.pop()?;
                let stamp = maps::iteration_start(&iterable, operand & 1 == 1)?;
                self.set_local(slot, iterable)?;
                self.set_local(slot + 1, Value::Int(0))?;
                self.set_local(slot + 2, stamp)?;
            }
            Instruction::IterTest(slot) => {
                let position = self.local_int(slot + 1)?;
                let more = maps::iteration_has_next(
                    self.local_value(slot)?,
                    position,
                    self.local_value(slot + 2)?,
                )?;
                self.stack.push(Value::Bool(more));
            }
            Instruction::IterEntry(slot) => {
                let position = self.local_int(slot + 1)?;
                let (key, value) = maps::iteration_entry(self.local_value(slot)?, position)?;
                self.stack.push(key);
                self.stack.push(value);
            }
            Instruction::Print(count) => {
                let values = self.stack.pop_many(count as usize)?;
                io::write_output(self.out, &values, false)?;
            }
            Instruction::PrintLine(count) => {
                let values = self.stack.pop_many(count as usize)?;
                io::write_output(self.out, &values, true)?;
            }
            Instruction::ReadInput => {
                let line = io::read_line(self.out, self.input)?;
                self.stack.push(line);
            }
            Instruction::BuildArray { count, elem } => {
                self.gc_safe_point();
                let items = self.stack.pop_many(count as usize)?;
                self.stack.push(arrays::build(items, elem)?);
            }
            Instruction::GetIndex => {
                let index = self.stack.pop()?;
                let array = self.stack.pop()?;
                self.stack.push(arrays::get(&array, &index)?);
            }
            Instruction::SetIndex => {
                let value = self.stack.pop()?;
                let index = self.stack.pop()?;
                let array = self.stack.pop()?;
                arrays::set(&array, &index, value)?;
            }
            Instruction::ArrayPush => {
                let value = self.stack.pop()?;
                let array = self.stack.pop()?;
                arrays::push(&array, value)?;
                self.stack.push(Value::Null);
            }
            Instruction::ArrayPop => {
                let array = self.stack.pop()?;
                self.stack.push(arrays::pop(&array)?);
            }
            Instruction::ArrayLength => {
                let array = self.stack.pop()?;
                self.stack.push(arrays::length(&array)?);
            }
            Instruction::ArrayRemove => {
                let index = self.stack.pop()?;
                let array = self.stack.pop()?;
                self.stack.push(arrays::remove(&array, &index)?);
            }
            Instruction::ArrayClear => {
                let array = self.stack.pop()?;
                arrays::clear(&array)?;
                self.stack.push(Value::Null);
            }
            Instruction::ArrayContains => {
                let value = self.stack.pop()?;
                let array = self.stack.pop()?;
                self.stack.push(Value::Bool(arrays::contains(&array, &value)?));
            }
            Instruction::ArrayConcat => {
                self.gc_safe_point();
                self.binary(arrays::concat)?
            }
            Instruction::MakeFunction(id) => {
                let function = self
                    .function_values
                    .get(id as usize)
                    .ok_or_else(|| bad(format!("MAKE_FUNCTION {id} refers to a missing function")))?
                    .clone();
                self.stack.push(function);
            }
            Instruction::BinaryLocals(operand) => {
                let (op, a, b) = fused(operand)?;
                let value = apply(op, self.local_value(a)?, self.local_value(b)?)?;
                self.stack.push(value);
            }
            Instruction::BinaryLocalConst(operand) => {
                let (op, a, b) = fused(operand)?;
                let right = self.constant(b)?;
                let value = apply(op, self.local_value(a)?, right)?;
                self.stack.push(value);
            }
            Instruction::BinaryConst(operand) => {
                let (op, _, b) = fused(operand)?;
                let left = self.stack.pop()?;
                let value = apply(op, &left, self.constant(b)?)?;
                self.stack.push(value);
            }
            Instruction::NewCell(slot) => {
                self.gc_safe_point();
                let value = self.stack.pop()?;
                let cell = new_cell(Some(value));
                self.set_local(slot, Value::Cell(cell))?;
            }
            Instruction::NewEmptyCell(slot) => {
                self.gc_safe_point();
                let cell = new_cell(None);
                self.set_local(slot, Value::Cell(cell))?;
            }
            Instruction::BoxLocal(slot) => {
                let index = self.local_index(slot);
                match self.locals.get_mut(index) {
                    Some(entry) => {
                        let cell = new_cell(entry.take());
                        *entry = Some(Value::Cell(cell));
                    }
                    None => return Err(bad(format!("local slot {slot} out of range"))),
                }
            }
            Instruction::LoadCell(slot) => {
                let cell = self.cell_at(slot)?;
                let value = read_cell(&cell)?;
                self.stack.push(value);
            }
            Instruction::StoreCell(slot) => {
                let value = self.stack.pop()?;
                let cell = self.cell_at(slot)?;
                *cell.borrow_mut() = Some(value);
            }
            Instruction::PushCell(slot) => {
                let cell = self.cell_at(slot)?;
                self.stack.push(Value::Cell(cell));
            }
            Instruction::LoadCapture(index) => {
                let cell = self.captured_cell(index)?;
                let value = read_cell(&cell)?;
                self.stack.push(value);
            }
            Instruction::StoreCapture(index) => {
                let value = self.stack.pop()?;
                let cell = self.captured_cell(index)?;
                *cell.borrow_mut() = Some(value);
            }
            Instruction::PushCapture(index) => {
                let cell = self.captured_cell(index)?;
                self.stack.push(Value::Cell(cell));
            }
            Instruction::MakeClosure(operand) => {
                self.gc_safe_point();
                let (id, count) = (operand >> 8, (operand & 0xFF) as usize);
                let proto = self
                    .chunk
                    .functions
                    .get(id as usize)
                    .ok_or_else(|| bad(format!("MAKE_CLOSURE {id} refers to a missing function")))?;
                let cells = self.stack.pop_many(count)?;
                if cells.iter().any(|cell| !matches!(cell, Value::Cell(_))) {
                    return Err(bad("MAKE_CLOSURE needs captured cells on the stack"));
                }
                self.stack.push(Value::Function(Closure::with_captured(
                    id as usize,
                    proto.name.as_deref(),
                    cells,
                )));
            }
            Instruction::CallMethodDyn(operand) => {
                self.gc_safe_point();
                let (index, argc) = (operand >> 8, (operand & 0xFF) as usize);
                let name = self.field_name(index)?;
                let args = self.stack.pop_many(argc)?;
                let receiver = self.stack.pop()?;
                let (callee, bind_receiver) = self.member_callee(&receiver, &name)?;
                self.stack.push(callee);
                if bind_receiver {
                    self.stack.push(receiver);
                }
                for arg in args {
                    self.stack.push(arg);
                }
                self.call((argc + usize::from(bind_receiver)) as u32)?;
            }
            Instruction::Call(argc) => self.call(argc)?,
            Instruction::Return => self.return_from_call()?,
            Instruction::Await => self.await_value()?,
            Instruction::CallBuiltin(operand) => {
                self.gc_safe_point();
                let (id, argc) = unpack_call(operand);
                let builtin = Builtin::from_id(id)
                    .ok_or_else(|| bad(format!("CALL_BUILTIN refers to unknown built-in {id}")))?;
                let args = self.stack.pop_many(argc as usize)?;
                if builtin == Builtin::Flush {
                    self.out.flush()?;
                }
                self.stack.push(builtins::call_builtin(builtin, args)?);
            }
            Instruction::CallNative(operand) => {
                self.gc_safe_point();
                let (id, argc) = unpack_call(operand);
                let args = self.stack.pop_many(argc as usize)?;
                let mut context = NativeContext { out: &mut *self.out };
                let result = native::call(NativeId(id), &args, &mut context)?;
                self.stack.push(result);
                if self.gc_on && gc::take_request() {
                    self.collect_garbage();
                }
            }
            Instruction::CallMethod(operand) => {
                self.gc_safe_point();
                let (id, argc) = unpack_call(operand);
                let method = Method::from_id(id)
                    .ok_or_else(|| bad(format!("CALL_METHOD refers to unknown method {id}")))?;
                let args = self.stack.pop_many(argc as usize)?;
                let receiver = self.stack.pop()?;
                if matches!(receiver, Value::Struct(_) | Value::Enum(_)) {
                    let (callee, bind_receiver) = self.member_callee(&receiver, method.name())?;
                    let count = args.len() + usize::from(bind_receiver);
                    self.stack.push(callee);
                    if bind_receiver {
                        self.stack.push(receiver);
                    }
                    for arg in args {
                        self.stack.push(arg);
                    }
                    self.call(count as u32)?;
                } else {
                    self.stack.push(builtins::call_method(method, &receiver, args)?);
                }
            }
            Instruction::ForInit(slot) => {
                let step = self.pop_int("the step of a range")?;
                let end = self.pop_int("the end of a range")?;
                let start = self.pop_int("the start of a range")?;
                ranges::check_step(step)?;
                self.set_local(slot, Value::Int(start))?;
                self.set_local(slot + 1, Value::Int(end))?;
                self.set_local(slot + 2, Value::Int(step))?;
            }
            Instruction::ForTest(operand) => {
                let slot = operand >> 1;
                let inclusive = operand & 1 == 1;
                let counter = self.local_int(slot)?;
                let end = self.local_int(slot + 1)?;
                let step = self.local_int(slot + 2)?;
                self.stack
                    .push(Value::Bool(ranges::in_range(counter, end, step, inclusive)));
            }
            Instruction::ForNext(slot) => {
                let counter = self.local_int(slot)?;
                let step = self.local_int(slot + 2)?;
                match ranges::next_counter(counter, step) {
                    Some(next) => self.set_local(slot, Value::Int(next))?,
                    None => self.set_local(slot + 2, Value::Int(0))?,
                }
            }
            Instruction::MatchRange | Instruction::MatchRangeExcl => {
                let inclusive = matches!(instruction, Instruction::MatchRange);
                let end = self.stack.pop()?;
                let start = self.stack.pop()?;
                let value = self.stack.pop()?;
                self.stack
                    .push(Value::Bool(ops::in_range(&value, &start, &end, inclusive)?));
            }
            Instruction::MatchType(tag) => {
                let value = self.stack.pop()?;
                let ty = Type::from_tag(tag)
                    .ok_or_else(|| bad(format!("MATCH_TYPE has an invalid type tag ({tag})")))?;
                self.stack.push(Value::Bool(ops::conforms(&value, ty)));
            }
            Instruction::TryEnter(offset) => self.handlers.push(Handler {
                frames: self.frames.len(),
                stack: self.stack.len(),
                target: self.ip + offset as usize,
            }),
            Instruction::TryLeave => match self.handlers.pop() {
                Some(handler) if handler.frames == self.frames.len() => {}
                _ => return Err(bad("TRY_LEAVE without a matching TRY_ENTER")),
            },
            Instruction::Raise => {
                let value = self.stack.pop()?;
                return Err(builtins::raise_value(&value));
            }
            Instruction::RaiseAs(type_index) => {
                let code = self.stack.pop()?;
                let message = self.stack.pop()?;
                return Err(builtins::raise_typed(type_index, &message, &code));
            }
            Instruction::MatchError(type_index) => match self.stack.pop()? {
                Value::Error(error) => self
                    .stack
                    .push(Value::Bool(builtins::error_has_type(&error, type_index))),
                other => {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!("expected an Error, found {}", other.type_of()),
                    ))
                }
            },
            Instruction::ErrorField(id) => {
                let field = ErrorField::from_id(id)
                    .ok_or_else(|| bad(format!("ERROR_FIELD refers to unknown field {id}")))?;
                let value = self.stack.pop()?;
                self.stack.push(builtins::read_error_field(field, &value)?);
            }
            Instruction::AttachCleanup => {
                let cleanup = self.stack.pop()?;
                let error = self.stack.pop()?;
                match (error, cleanup) {
                    (Value::Error(error), Value::Error(cleanup)) => {
                        let combined = (*error).clone().with_cleanup((*cleanup).clone());
                        self.stack.push(Value::Error(Rc::new(combined)));
                    }
                    _ => return Err(bad("ATTACH_CLEANUP needs two Error values")),
                }
            }
            Instruction::NewStruct(def) => {
                self.gc_safe_point();
                let (name, names) = self
                    .structs
                    .get(def as usize)
                    .cloned()
                    .ok_or_else(|| bad(format!("NEW_STRUCT {def} is not defined")))?;
                let fields = self.stack.pop_many(names.len())?;
                self.stack.push(builtins::new_struct(def, name, names, fields));
            }
            Instruction::GetField(index) => {
                let name = self.field_name(index)?;
                let value = self.stack.pop()?;
                self.stack.push(builtins::read_property(&value, &name)?);
            }
            Instruction::SetField(index) => {
                let name = self.field_name(index)?;
                let value = self.stack.pop()?;
                let target = self.stack.pop()?;
                builtins::write_field(&target, &name, value)?;
            }
            Instruction::NewVariant(pack) => {
                self.gc_safe_point();
                let (def, variant) = ((pack >> 16) as usize, (pack & 0xFFFF) as usize);
                let (enum_name, variants) = self
                    .enums
                    .get(def)
                    .ok_or_else(|| bad(format!("NEW_VARIANT {pack} is not defined")))?;
                let (variant_name, arity) = variants
                    .get(variant)
                    .ok_or_else(|| bad(format!("NEW_VARIANT {pack} is not defined")))?;
                let (enum_name, variant_name, arity) =
                    (Rc::clone(enum_name), Rc::clone(variant_name), *arity);
                let payload = self.stack.pop_many(arity)?;
                self.stack.push(builtins::new_variant(
                    def as u32,
                    variant as u32,
                    enum_name,
                    variant_name,
                    payload,
                ));
            }
            Instruction::MatchVariant(pack) => {
                let value = self.stack.pop()?;
                self.stack.push(Value::Bool(builtins::is_variant(
                    &value,
                    pack >> 16,
                    pack & 0xFFFF,
                )));
            }
            Instruction::GetPayload(index) => {
                let value = self.stack.pop()?;
                self.stack.push(builtins::payload_of(&value, index as usize)?);
            }
            Instruction::Halt => return self.halt(),
        }
        Ok(Flow::Continue)
    }
}
