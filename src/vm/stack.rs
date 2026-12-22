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

use super::value::Value;
use crate::errors::{ArgonError, ErrorKind, Result};

#[derive(Debug, Default)]
pub struct Stack {
    items: Vec<Value>,
}

fn underflow() -> ArgonError {
    ArgonError::new(
        ErrorKind::StackUnderflow,
        "stack underflow: instruction needs a value but the operand stack is empty",
    )
}

impl Stack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, value: Value) {
        self.items.push(value);
    }

    pub fn pop(&mut self) -> Result<Value> {
        self.items.pop().ok_or_else(underflow)
    }

    #[inline(always)]
    pub fn pop_opt(&mut self) -> Option<Value> {
        self.items.pop()
    }

    pub fn peek(&self) -> Result<&Value> {
        self.items.last().ok_or_else(underflow)
    }

    pub fn pop_many(&mut self, count: usize) -> Result<Vec<Value>> {
        if count > self.items.len() {
            return Err(underflow());
        }
        let split = self.items.len() - count;
        Ok(self.items.split_off(split))
    }

    #[inline(always)]
    pub fn int_binary(&mut self, op: fn(i64, i64) -> Option<i64>) -> bool {
        let n = self.items.len();
        if n < 2 {
            return false;
        }
        let (Value::Int(a), Value::Int(b)) = (&self.items[n - 2], &self.items[n - 1]) else {
            return false;
        };
        let Some(result) = op(*a, *b) else {
            return false;
        };
        self.items[n - 2] = Value::Int(result);
        self.items.truncate(n - 1);
        true
    }

    #[inline(always)]
    pub fn int_compare(&mut self, op: fn(i64, i64) -> bool) -> bool {
        let n = self.items.len();
        if n < 2 {
            return false;
        }
        let (Value::Int(a), Value::Int(b)) = (&self.items[n - 2], &self.items[n - 1]) else {
            return false;
        };
        let result = op(*a, *b);
        self.items[n - 2] = Value::Bool(result);
        self.items.truncate(n - 1);
        true
    }

    #[inline(always)]
    pub fn pop_bool(&mut self) -> Option<bool> {
        match self.items.last() {
            Some(Value::Bool(b)) => {
                let b = *b;
                self.items.pop();
                Some(b)
            }
            _ => None,
        }
    }

    pub fn truncate(&mut self, len: usize) {
        self.items.truncate(len);
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Value> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
