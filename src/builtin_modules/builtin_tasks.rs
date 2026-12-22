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

use super::{as_f64, invalid_argument, native, param, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::Type;
use crate::errors::Result;
use crate::tasks::{self, TaskRef};
use crate::vm::Value;
use std::time::Duration;

const NONE: &[Param] = &[];
const SECONDS: &[Param] = &[param("seconds", ArgKind::Number)];
const TASK: &[Param] = &[param("task", ArgKind::Any)];
const TASKS: &[Param] = &[param("tasks", ArgKind::Array)];

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "tasks",
    functions: &[
        native("sleep", SECONDS, ResultType::Fixed(Type::Task), sleep),
        native("yield_now", NONE, ResultType::Fixed(Type::Task), yield_now),
        native("all", TASKS, ResultType::Fixed(Type::Task), all),
        native("race", TASKS, ResultType::Fixed(Type::Task), race),
        native("cancel", TASK, ResultType::Fixed(Type::Bool), cancel),
        native("status", TASK, ResultType::Fixed(Type::String), status),
        native("is_done", TASK, ResultType::Fixed(Type::Bool), is_done),
        native("name", TASK, ResultType::Fixed(Type::String), name),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn task_arg(function: &str, value: &Value) -> Result<TaskRef> {
    match value {
        Value::Task(task) => Ok(TaskRef::clone(task)),
        other => Err(invalid_argument(format!(
            "tasks.{function}: expected a Task (the result of calling an 'async fn'), found {}",
            other.type_of()
        ))),
    }
}

fn task_list(function: &str, value: &Value) -> Result<Vec<TaskRef>> {
    let Value::Array(array) = value else {
        return Err(invalid_argument(format!("tasks.{function}: expected an array of tasks")));
    };
    let data = array
        .try_borrow()
        .map_err(|_| invalid_argument(format!("tasks.{function}: the array is in use")))?;
    data.items
        .iter()
        .enumerate()
        .map(|(index, item)| match item {
            Value::Task(task) => Ok(TaskRef::clone(task)),
            other => Err(invalid_argument(format!(
                "tasks.{function}: element {index} must be a Task, found {}",
                other.type_of()
            ))),
        })
        .collect()
}

fn sleep(_: Ctx, args: &[Value]) -> Result<Value> {
    let seconds = as_f64(&args[0]);
    if !seconds.is_finite() || !(0.0..=31_536_000.0).contains(&seconds) {
        return Err(invalid_argument(format!(
            "tasks.sleep: the time must be between 0 and 31536000 seconds, found {seconds}"
        )));
    }
    Ok(Value::Task(tasks::timer(Duration::from_secs_f64(seconds))?))
}

fn yield_now(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(Value::Task(tasks::timer(Duration::ZERO)?))
}

fn all(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Task(tasks::all(task_list("all", &args[0])?)?))
}

fn race(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Task(tasks::race(task_list("race", &args[0])?)?))
}

fn cancel(_: Ctx, args: &[Value]) -> Result<Value> {
    let task = task_arg("cancel", &args[0])?;
    let was_running = !task.is_done();
    tasks::cancel(&task);
    Ok(Value::Bool(was_running))
}

fn status(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(task_arg("status", &args[0])?.status_name()))
}

fn is_done(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(task_arg("is_done", &args[0])?.is_done()))
}

fn name(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(task_arg("name", &args[0])?.label()))
}
