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

use super::cache::{CachedModule, Fingerprint, ModuleCache};
use super::resolver::{self, ResolverConfig};
use crate::ast::{Program, Stmt};
use crate::errors::{register_source, ArgonError, ErrorKind, Position, Result};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type ModuleId = usize;

#[derive(Debug, Clone)]
pub struct ImportEdge {
    pub statement: usize,
    pub target: ModuleId,
    pub pos: Position,
    pub lazy: bool,
}

#[derive(Debug, Clone)]
pub struct LoadedModule {
    pub id: ModuleId,
    pub path: Option<PathBuf>,
    pub name: String,
    pub file_id: u32,
    pub program: Arc<Program>,
    pub imports: Vec<ImportEdge>,
    pub native: bool,
}

pub struct Loader<'a> {
    pub config: &'a ResolverConfig,
    pub cache: &'a mut ModuleCache,
    pub modules: Vec<LoadedModule>,
    by_path: HashMap<PathBuf, ModuleId>,
    by_native: HashMap<&'static str, ModuleId>,
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Fingerprint {
        length: meta.len(),
        modified: meta.modified().ok(),
    })
}

impl<'a> Loader<'a> {
    pub fn new(config: &'a ResolverConfig, cache: &'a mut ModuleCache) -> Self {
        Loader {
            config,
            cache,
            modules: Vec::new(),
            by_path: HashMap::new(),
            by_native: HashMap::new(),
        }
    }

    pub fn load(
        mut self,
        entry: Program,
        origin: Option<&Path>,
    ) -> Result<Vec<LoadedModule>> {
        let canonical = origin.and_then(|p| p.canonicalize().ok());
        let name = match &canonical {
            Some(path) => path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "main".to_string()),
            None => "main".to_string(),
        };
        if let Some(path) = &canonical {
            self.by_path.insert(path.clone(), 0);
        }
        self.modules.push(LoadedModule {
            id: 0,
            path: canonical,
            name,
            file_id: 0,
            program: Arc::new(entry),
            imports: Vec::new(),
            native: false,
        });
        let mut pending: VecDeque<ModuleId> = VecDeque::from([0]);
        while let Some(id) = pending.pop_front() {
            let program = self.modules[id].program.clone();
            let directory = self.directory_of(id);
            let mut edges = Vec::new();
            for (index, statement) in program.statements.iter().enumerate() {
                let Stmt::Import(decl) = statement else {
                    continue;
                };
                let target = self.resolve_module(
                    &directory,
                    &decl.path,
                    decl.pos,
                    decl.builtin,
                    &mut pending,
                )?;
                edges.push(ImportEdge {
                    statement: index,
                    target,
                    pos: decl.pos,
                    lazy: decl.lazy,
                });
            }
            self.modules[id].imports = edges;
        }
        Ok(self.modules)
    }

    fn directory_of(&self, id: ModuleId) -> PathBuf {
        match &self.modules[id].path {
            Some(path) => path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.config.root.clone()),
            None => self.config.root.clone(),
        }
    }

    fn resolve_module(
        &mut self,
        directory: &Path,
        path: &crate::ast::ModulePath,
        at: Position,
        directive: Option<Position>,
        pending: &mut VecDeque<ModuleId>,
    ) -> Result<ModuleId> {
        resolver::validate(path).map_err(|e| e.at(at))?;
        let builtin = match path.segments.as_slice() {
            [only] => crate::builtin_modules::registry().module(only),
            _ => None,
        };
        if let Some(directive) = directive {
            return match builtin {
                Some(builtin) => Ok(self.native_module(builtin.name)),
                None => Err(not_builtin(path, directive)),
            };
        }
        let key = (directory.to_path_buf(), path.dotted());
        let file = if let Some(file) = self.cache.resolutions.get(&key) {
            self.cache.stats.resolution_hits += 1;
            file.clone()
        } else {
            let found = resolver::candidates(directory, path, self.config, at)?;
            if found.is_empty() {
                if let Some(builtin) = builtin {
                    return Ok(self.native_module(builtin.name));
                }
            }
            let file = resolver::choose(found, path, directory, self.config, at)?;
            self.cache.resolutions.insert(key, file.clone());
            file
        };
        if let Some(&id) = self.by_path.get(&file) {
            return Ok(id);
        }
        let (program, file_id) = self.parse(&file, path, at)?;
        let id = self.modules.len();
        self.by_path.insert(file.clone(), id);
        self.modules.push(LoadedModule {
            id,
            name: resolver::logical_name(&file, self.config),
            path: Some(file),
            file_id,
            program,
            imports: Vec::new(),
            native: false,
        });
        pending.push_back(id);
        Ok(id)
    }

    fn native_module(&mut self, name: &'static str) -> ModuleId {
        if let Some(&id) = self.by_native.get(name) {
            return id;
        }
        let id = self.modules.len();
        self.by_native.insert(name, id);
        self.modules.push(LoadedModule {
            id,
            path: None,
            name: name.to_string(),
            file_id: 0,
            program: Arc::new(Program { statements: Vec::new() }),
            imports: Vec::new(),
            native: true,
        });
        id
    }

    fn parse(
        &mut self,
        file: &Path,
        path: &crate::ast::ModulePath,
        at: Position,
    ) -> Result<(Arc<Program>, u32)> {
        let current = fingerprint(file);
        if let (Some(cached), Some(current)) = (self.cache.modules.get(file), &current) {
            if &cached.fingerprint == current {
                self.cache.stats.hits += 1;
                return Ok((cached.program.clone(), cached.file_id));
            }
        }
        let init_error = |message: String| {
            ArgonError::new(ErrorKind::ModuleInit, message).at(at)
        };
        let bytes = std::fs::read(file).map_err(|error| {
            init_error(format!(
                "cannot read module '{}' ({}): {error}",
                path.dotted(),
                file.display()
            ))
        })?;
        let text = String::from_utf8(bytes).map_err(|_| {
            init_error(format!(
                "module '{}' ({}) is not valid UTF-8",
                path.dotted(),
                file.display()
            ))
        })?;
        let file_id = register_source(&file.display().to_string(), &text);
        let program = crate::lexer::tokenize_file(&text, file_id)
            .and_then(crate::parser::parse)
            .map_err(|mut error| {
                if error.file.is_none() && error.line.is_some() {
                    error.file = Some(file_id);
                }
                error
            })?;
        let program = Arc::new(program);
        self.cache.stats.parses += 1;
        if let Some(fingerprint) = current {
            self.cache.modules.insert(
                file.to_path_buf(),
                CachedModule {
                    program: program.clone(),
                    file_id,
                    fingerprint,
                },
            );
        }
        Ok((program, file_id))
    }
}

fn not_builtin(path: &crate::ast::ModulePath, directive: Position) -> ArgonError {
    let names: Vec<&str> = crate::builtin_modules::registry()
        .modules()
        .iter()
        .map(|module| module.name)
        .collect();
    ArgonError::new(
        ErrorKind::InvalidImport,
        format!("'#builtin' needs the name of a built-in module, but '{}' is not one", path.dotted()),
    )
    .with_help(format!("the built-in modules are {}", names.join(", ")))
    .at(directive)
}
