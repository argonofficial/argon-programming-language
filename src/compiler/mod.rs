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

mod arrays;
pub mod bytecode;
#[allow(clippy::module_inception)]
mod compiler;
pub mod constants;
pub mod instructions;
pub mod optimization;

use crate::ast::Type;
use std::collections::HashMap;

pub use bytecode::{Chunk, EnumDef, StructDef, VariantDef};
pub use compiler::{compile, Compiler};

#[derive(Debug, Default)]
pub struct Analysis {
    pub(crate) literals: HashMap<(u32, usize, usize), Type>,
    pub(crate) map_checks: HashMap<(u32, usize, usize), Type>,
    pub(crate) closures: std::collections::HashSet<(u32, usize, usize)>,
    pub(crate) late: std::collections::HashSet<(u32, usize, usize)>,
}

pub fn analyze(program: &crate::ast::Program) -> crate::errors::Result<Analysis> {
    crate::stack::on_large_stack("argon-analysis", || {
        Compiler::new()
            .compile_analyzed(program)
            .map(|(_, analysis)| analysis)
    })
}
pub use constants::{Constant, ConstantPool};
pub use instructions::Instruction;
