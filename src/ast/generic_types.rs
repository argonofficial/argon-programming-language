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

use super::nodes::Type;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, PartialEq)]
pub struct TypeRef {
    pub name: String,
    pub args: Vec<Type>,
}

static TABLE: Mutex<Vec<TypeRef>> = Mutex::new(Vec::new());

fn table() -> MutexGuard<'static, Vec<TypeRef>> {
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn intern(name: &str, args: &[Type]) -> Type {
    let mut table = table();
    if let Some(index) = table
        .iter()
        .position(|entry| entry.name == name && entry.args == args)
    {
        return Type::Named(index as u32);
    }
    table.push(TypeRef {
        name: name.to_string(),
        args: args.to_vec(),
    });
    Type::Named((table.len() - 1) as u32)
}

pub fn lookup(index: u32) -> Option<TypeRef> {
    table().get(index as usize).cloned()
}
