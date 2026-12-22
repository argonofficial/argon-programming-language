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

use super::{bad, Flow, Frame, Handler, Vm};
use crate::compiler::Instruction;
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::tasks::{self, Next, TaskRef};
use crate::vm::stack::Stack;
use crate::vm::value::{FunctionRef, Value};
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::time::Instant;

static TRAMPOLINE: [Instruction; 1] = [Instruction::Halt];
static TRAMPOLINE_POSITIONS: [Position; 1] = [Position::UNKNOWN];

pub(super) struct Exec<'a> {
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
}

impl<'a> Exec<'a> {
    pub(super) fn values(&self) -> Vec<Value> {
        let mut values: Vec<Value> = self.stack.iter().cloned().collect();
        values.extend(self.locals.iter().flatten().cloned());
        values.extend(
            self.captured
                .iter()
                .chain(self.frames.iter().filter_map(|frame| frame.captured.as_ref()))
                .map(|closure| Value::Function(Rc::clone(closure))),
        );
        values
    }
}

impl<'a, W: Write, R: BufRead> Vm<'a, W, R> {
    fn running_task(&self) -> TaskRef {
        self.task.clone().unwrap_or_else(tasks::root)
    }

    pub(super) fn on_root(&self) -> bool {
        self.task.is_none()
    }

    fn take_exec(&mut self) -> Exec<'a> {
        Exec {
            stack: std::mem::replace(&mut self.stack, Stack::new()),
            locals: std::mem::take(&mut self.locals),
            code: std::mem::replace(&mut self.code, &TRAMPOLINE),
            positions: std::mem::replace(&mut self.positions, &TRAMPOLINE_POSITIONS),
            ip: self.ip,
            locals_base: self.locals_base,
            stack_base: self.stack_base,
            current: self.current,
            captured: self.captured.take(),
            frames: std::mem::take(&mut self.frames),
            handlers: std::mem::take(&mut self.handlers),
        }
    }

    fn put_exec(&mut self, exec: Exec<'a>) {
        self.stack = exec.stack;
        self.locals = exec.locals;
        self.code = exec.code;
        self.positions = exec.positions;
        self.ip = exec.ip;
        self.locals_base = exec.locals_base;
        self.stack_base = exec.stack_base;
        self.current = exec.current;
        self.captured = exec.captured;
        self.frames = exec.frames;
        self.handlers = exec.handlers;
    }

    fn fresh_exec(&self) -> Exec<'a> {
        Exec {
            stack: Stack::new(),
            locals: Vec::new(),
            code: &TRAMPOLINE,
            positions: &TRAMPOLINE_POSITIONS,
            ip: 0,
            locals_base: 0,
            stack_base: 0,
            current: None,
            captured: None,
            frames: Vec::new(),
            handlers: Vec::new(),
        }
    }

    pub(super) fn task_roots(&self) -> Vec<Value> {
        let mut roots = tasks::live_values();
        for exec in self.parked.values() {
            roots.extend(exec.values());
        }
        roots
    }

    pub(super) fn spawn_async(&mut self, callee: Value, args: Vec<Value>, label: Option<&str>) -> Result<()> {
        let task = tasks::spawn_call(callee, args, label.unwrap_or("<anonymous>"))?;
        self.stack.push(Value::Task(task));
        Ok(())
    }

    pub(super) fn await_value(&mut self) -> Result<()> {
        let value = self.stack.pop()?;
        let Value::Task(target) = value else {
            self.stack.push(value);
            return Ok(());
        };
        if let Some(outcome) = target.outcome() {
            self.stack.push(outcome?);
            return Ok(());
        }
        let me = self.running_task();
        if me.cancel_requested() {
            return Err(ArgonError::new(ErrorKind::Cancelled, "the task was cancelled"));
        }
        if Rc::ptr_eq(&me, &target) {
            return Err(tasks::task_error("a task cannot await itself"));
        }
        tasks::block_on(&me, &target);
        let exec = self.take_exec();
        self.parked.insert(me.id, exec);
        self.run_next()
    }

    fn run_next(&mut self) -> Result<()> {
        loop {
            match tasks::next() {
                Next::Run(task) => {
                    if task.cancel_requested() {
                        self.parked.remove(&task.id);
                        tasks::finish(&task, Err(ArgonError::new(ErrorKind::Cancelled, "the task was cancelled")));
                        continue;
                    }
                    return self.switch_to(task);
                }
                Next::Sleep(until) => {
                    self.out.flush()?;
                    let now = Instant::now();
                    if until > now {
                        std::thread::sleep(until - now);
                    }
                }
                Next::Idle => return self.deadlock(),
            }
        }
    }

    fn deadlock(&mut self) -> Result<()> {
        let root = tasks::root();
        let exec = self
            .parked
            .remove(&root.id)
            .ok_or_else(|| bad("a deadlock without a waiting main program"))?;
        self.task = None;
        self.put_exec(exec);
        root.take_waiting_on();
        Err(tasks::deadlock_error())
    }

    fn switch_to(&mut self, task: TaskRef) -> Result<()> {
        let is_root = Rc::ptr_eq(&task, &tasks::root());
        self.task = if is_root { None } else { Some(Rc::clone(&task)) };
        match self.parked.remove(&task.id) {
            Some(exec) => {
                self.put_exec(exec);
                match task.take_waiting_on().and_then(|target| target.outcome()) {
                    Some(Ok(value)) => self.stack.push(value),
                    Some(Err(error)) => return Err(error),
                    None => self.stack.push(Value::Null),
                }
                Ok(())
            }
            None => {
                let (callee, args) = task
                    .take_call()
                    .ok_or_else(|| bad("a task to start has no function"))?;
                let exec = self.fresh_exec();
                self.put_exec(exec);
                let count = args.len();
                self.stack.push(callee);
                for arg in args {
                    self.stack.push(arg);
                }
                self.call_with(count as u32, false)
            }
        }
    }

    pub(super) fn unhandled(&mut self, error: ArgonError) -> Result<Option<ArgonError>> {
        let aborts = !error.kind.is_catchable() && error.kind != ErrorKind::Cancelled;
        if self.on_root() || aborts {
            return Err(error);
        }
        Ok(self.finish_task(Err(error)).err())
    }

    fn finish_task(&mut self, outcome: std::result::Result<Value, ArgonError>) -> Result<()> {
        let task = self.running_task();
        tasks::finish(&task, outcome);
        self.run_next()
    }

    pub(super) fn halt(&mut self) -> Result<Flow> {
        if self.on_root() {
            return Ok(Flow::Halt);
        }
        let result = self.stack.pop().unwrap_or(Value::Null);
        self.finish_task(Ok(result))?;
        Ok(Flow::Continue)
    }

    pub(super) fn drop_tasks(&mut self) {
        self.parked.clear();
        self.task = None;
        tasks::reset();
    }
}
