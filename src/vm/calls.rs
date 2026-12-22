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

use super::operations::conforms;
use super::value::Value;
use crate::ast::{Literal, Param, Type};
use crate::errors::{describe_function, ArgonError, ErrorKind, Result};
use std::rc::Rc;

pub const MAX_CALL_DEPTH: usize = 10_000;

pub fn literal_value(literal: &Literal) -> Value {
    match literal {
        Literal::Null => Value::Null,
        Literal::Int(n) => Value::Int(*n),
        Literal::Float(n) => Value::Float(*n),
        Literal::Num(kind, text) => Value::from_literal_number(*kind, text),
        Literal::Bool(b) => Value::Bool(*b),
        Literal::Str(s) => Value::Str(Rc::from(s.as_str())),
    }
}

pub fn bind_arguments(name: Option<&str>, params: &[Param], mut args: Vec<Value>) -> Result<Vec<Value>> {
    let required = params
        .iter()
        .position(|param| param.default.is_some())
        .unwrap_or(params.len());
    if args.len() < required || args.len() > params.len() {
        return Err(ArgonError::wrong_argument_count(
            name,
            required,
            params.len(),
            args.len(),
        ));
    }
    for param in &params[args.len()..] {
        match &param.default {
            Some(default) => args.push(literal_value(default)),
            None => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    format!(
                        "parameter '{}' of {} has no default after one that has",
                        param.name,
                        describe_function(name)
                    ),
                ))
            }
        }
    }
    for (index, (param, value)) in params.iter().zip(&args).enumerate() {
        if let Some(expected) = param.ty {
            if !conforms(value, expected) {
                return Err(ArgonError::argument_type(
                    name,
                    index + 1,
                    &param.name,
                    expected,
                    value.type_of(),
                ));
            }
        }
    }
    Ok(args)
}

pub fn check_return(name: Option<&str>, declared: Option<Type>, value: &Value) -> Result<()> {
    match declared {
        Some(expected) if !conforms(value, expected) => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "{} must return {expected}, but returned {}",
                describe_function(name),
                value.type_of()
            ),
        )),
        _ => Ok(()),
    }
}

pub fn not_callable(value: &Value) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidCall,
        format!(
            "cannot call a value of type {}: it is not a function",
            value.type_of()
        ),
    )
}

pub const TASK_CALL_DEPTH: usize = 1_000;

pub fn depth_limit(in_task: bool) -> usize {
    if in_task {
        TASK_CALL_DEPTH
    } else {
        MAX_CALL_DEPTH
    }
}

pub fn call_depth_exceeded(limit: usize) -> ArgonError {
    ArgonError::new(
        ErrorKind::StackOverflow,
        format!(
            "call stack overflow: more than {limit} nested calls (does a function recurse without an end?)"
        ),
    )
}
