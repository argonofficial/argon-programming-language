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

use crate::ast::Program;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::ThreadId;
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint {
    pub length: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
pub struct CachedModule {
    pub program: Arc<Program>,
    pub file_id: u32,
    pub fingerprint: Fingerprint,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub parses: usize,
    pub hits: usize,
    pub resolution_hits: usize,
}

#[derive(Debug)]
pub struct ModuleCache {
    pub(crate) modules: HashMap<PathBuf, CachedModule>,
    pub(crate) resolutions: HashMap<(PathBuf, String), PathBuf>,
    pub stats: CacheStats,
    thread: ThreadId,
}

impl Default for ModuleCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleCache {
    pub fn new() -> Self {
        ModuleCache {
            modules: HashMap::new(),
            resolutions: HashMap::new(),
            stats: CacheStats::default(),
            thread: std::thread::current().id(),
        }
    }

    pub(crate) fn check_thread(&mut self) {
        let current = std::thread::current().id();
        if self.thread != current {
            self.modules.clear();
            self.resolutions.clear();
            self.thread = current;
        }
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    pub fn clear(&mut self) {
        self.modules.clear();
        self.resolutions.clear();
    }
}
