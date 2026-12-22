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

use crate::errors::{ArgonError, ErrorKind, Result};
use crate::numeric::NumKind;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Num(NumKind, String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Int(i64),
    Float(u64),
    Bool(bool),
    Str(String),
    Num(NumKind, String),
}

impl Key {
    fn of(constant: &Constant) -> Key {
        match constant {
            Constant::Int(n) => Key::Int(*n),
            Constant::Float(n) => Key::Float(n.to_bits()),
            Constant::Bool(b) => Key::Bool(*b),
            Constant::Str(s) => Key::Str(s.clone()),
            Constant::Num(kind, text) => Key::Num(*kind, text.clone()),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ConstantPool {
    items: Vec<Constant>,
    index: HashMap<Key, u32>,
}

impl ConstantPool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, constant: Constant) -> Result<u32> {
        let key = Key::of(&constant);
        if let Some(&existing) = self.index.get(&key) {
            return Ok(existing);
        }
        let index = u32::try_from(self.items.len()).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "too many constants in one chunk")
        })?;
        self.items.push(constant);
        self.index.insert(key, index);
        Ok(index)
    }

    pub fn get(&self, index: u32) -> Option<&Constant> {
        self.items.get(index as usize)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Constant> {
        self.items.iter()
    }
}

impl PartialEq for ConstantPool {
    fn eq(&self, other: &Self) -> bool {
        self.items.len() == other.items.len()
            && self
                .items
                .iter()
                .zip(&other.items)
                .all(|(a, b)| Key::of(a) == Key::of(b))
    }
}
