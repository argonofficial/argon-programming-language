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

use super::Interpreter;
use crate::ast::FunctionDecl;
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::tasks::{self, Next, TaskRef};
use crate::vm::Value;
use corosensei::stack::DefaultStack;
use corosensei::{Coroutine, CoroutineResult, Yielder};
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::time::Instant;

const TASK_STACK_BYTES: usize = 128 * 1024 * 1024;

pub(super) enum Resume {
    Run,
    Cancel,
}

type Body = Coroutine<Resume, (), Result<Value>, DefaultStack>;

#[derive(Default)]
pub(super) struct CallState<'p> {
    active: Vec<&'p FunctionDecl>,
    call_sites: Vec<Position>,
}

pub(super) struct TaskCo<'p> {
    co: Body,
    task: TaskRef,
    state: CallState<'p>,
}

type Runner = fn(*mut (), &Yielder<Resume, ()>, Value, Vec<Value>) -> Result<Value>;

fn cancelled() -> ArgonError {
    ArgonError::new(ErrorKind::Cancelled, "the task was cancelled")
}

impl<'p, 'io, W: Write + 'io, R: BufRead + 'io> Interpreter<'p, 'io, W, R> {
    fn take_state(&mut self) -> CallState<'p> {
        CallState {
            active: std::mem::take(&mut self.active),
            call_sites: std::mem::take(&mut self.call_sites),
        }
    }

    fn put_state(&mut self, state: CallState<'p>) {
        self.active = state.active;
        self.call_sites = state.call_sites;
    }

    fn task_body(
        pointer: *mut (),
        yielder: &Yielder<Resume, ()>,
        callee: Value,
        args: Vec<Value>,
    ) -> Result<Value> {
        let interpreter = unsafe { &mut *(pointer as *mut Self) };
        interpreter.yielder = yielder;
        interpreter.call_with(&callee, args, Position::UNKNOWN, false)
    }

    pub(super) fn spawn_async(&mut self, callee: Value, args: Vec<Value>, label: Option<&str>) -> Result<Value> {
        let task = tasks::spawn_call(callee, args, label.unwrap_or("<anonymous>"))?;
        Ok(Value::Task(task))
    }

    pub(super) fn await_value(&mut self, value: Value, pos: Position) -> Result<Value> {
        let Value::Task(target) = value else {
            return Ok(value);
        };
        if let Some(outcome) = target.outcome() {
            return outcome.map_err(|e| e.at(pos));
        }
        let me = self.current.clone().unwrap_or_else(tasks::root);
        if me.cancel_requested() {
            return Err(cancelled().at(pos));
        }
        if Rc::ptr_eq(&me, &target) {
            return Err(tasks::task_error("a task cannot await itself").at(pos));
        }
        tasks::block_on(&me, &target);
        if self.current.is_some() {
            if let Resume::Cancel = self.suspend() {
                return Err(cancelled().at(pos));
            }
        } else {
            self.drive(&me).map_err(|e| e.at(pos))?;
        }
        match me.take_waiting_on().and_then(|target| target.outcome()) {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) => Err(error.at(pos)),
            None => Ok(Value::Null),
        }
    }

    fn suspend(&mut self) -> Resume {
        let yielder = unsafe { &*self.yielder };
        let message = yielder.suspend(());
        self.yielder = yielder;
        message
    }

    fn drive(&mut self, me: &TaskRef) -> Result<()> {
        loop {
            match tasks::next() {
                Next::Run(task) => {
                    if Rc::ptr_eq(&task, me) {
                        return Ok(());
                    }
                    self.run_step(task)?;
                }
                Next::Sleep(until) => {
                    self.out.flush()?;
                    let now = Instant::now();
                    if until > now {
                        std::thread::sleep(until - now);
                    }
                }
                Next::Idle => {
                    me.take_waiting_on();
                    return Err(tasks::deadlock_error());
                }
            }
        }
    }

    fn new_coroutine(&mut self, task: TaskRef) -> Result<TaskCo<'p>> {
        let (callee, args) = task
            .take_call()
            .ok_or_else(|| ArgonError::new(ErrorKind::InvalidOperation, "a task to start has no function"))?;
        let stack = DefaultStack::new(TASK_STACK_BYTES).map_err(|error| {
            tasks::task_error(format!("cannot start the task '{}': no memory for its stack ({error})", task.label()))
        })?;
        let pointer = self as *mut Self as *mut ();
        let runner: Runner = Self::task_body;
        let co = Coroutine::with_stack(stack, move |yielder: &Yielder<Resume, ()>, _first: Resume| {
            runner(pointer, yielder, callee, args)
        });
        Ok(TaskCo {
            co,
            task,
            state: CallState::default(),
        })
    }

    fn run_step(&mut self, task: TaskRef) -> Result<()> {
        let mut slot = match self.coroutines.remove(&task.id) {
            Some(slot) => slot,
            None => match self.new_coroutine(Rc::clone(&task)) {
                Ok(slot) => slot,
                Err(error) => {
                    tasks::finish(&task, Err(error));
                    return Ok(());
                }
            },
        };
        let input = if task.cancel_requested() { Resume::Cancel } else { Resume::Run };
        let outcome = self.resume(&mut slot, input);
        match outcome {
            CoroutineResult::Yield(()) => {
                self.coroutines.insert(task.id, slot);
                Ok(())
            }
            CoroutineResult::Return(result) => {
                if let Err(error) = &result {
                    if !error.kind.is_catchable() && error.kind != ErrorKind::Cancelled {
                        return Err(error.clone());
                    }
                }
                tasks::finish(&task, result);
                Ok(())
            }
        }
    }

    fn resume(&mut self, slot: &mut TaskCo<'p>, input: Resume) -> CoroutineResult<(), Result<Value>> {
        let driver = self.take_state();
        self.put_state(std::mem::take(&mut slot.state));
        let previous = self.current.replace(Rc::clone(&slot.task));
        let outcome = slot.co.resume(input);
        self.current = previous;
        slot.state = self.take_state();
        self.put_state(driver);
        outcome
    }

    pub(super) fn shutdown_tasks(&mut self) {
        let leftovers: Vec<TaskCo<'p>> = self.coroutines.drain().map(|(_, slot)| slot).collect();
        for mut slot in leftovers {
            tasks::cancel(&slot.task);
            let _ = self.resume(&mut slot, Resume::Cancel);
        }
        tasks::reset();
    }
}
