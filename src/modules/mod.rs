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

pub mod cache;
pub mod dependency;
pub mod lazy;
pub mod link;
pub mod loader;
pub mod namespace;
pub mod resolver;
pub mod visibility;

use crate::ast::{Program, Stmt};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use cache::{CacheStats, ModuleCache};
use dependency::DependencyGraph;
use link::{Hints, Rewriter};
use loader::{Loader, ModuleId};
use resolver::ResolverConfig;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub use link::Hints as UnresolvedHints;

#[inline(never)]
pub fn unlinked_statement(what: &str, pos: Position) -> ArgonError {
    ArgonError::new(
        ErrorKind::ModuleInit,
        format!(
            "'{what}' statements are resolved by the module linker before compilation; link the program first (argon::modules::link, or compile it with argon::compile_source / argon::compile_file)"
        ),
    )
    .at(pos)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSummary {
    pub id: ModuleId,
    pub name: String,
    pub path: Option<PathBuf>,
    pub prefix: String,
    pub exports: Vec<String>,
    pub stateful: bool,
    /// Imported only with `lazy import`: its code runs on first use.
    pub lazy: bool,
}

#[derive(Debug, Clone)]
pub struct Linked {
    pub program: Program,
    pub hints: Hints,
    pub graph: DependencyGraph,
    pub order: Vec<ModuleId>,
    pub modules: Vec<ModuleSummary>,
}

impl Linked {
    pub fn annotate(&self, error: ArgonError) -> ArgonError {
        self.hints.annotate(error)
    }

    pub fn init_order(&self) -> Vec<&str> {
        self.order
            .iter()
            .map(|&id| self.modules[id].name.as_str())
            .collect()
    }

    pub fn dependency_tree(&self) -> String {
        self.graph.render(0)
    }

    fn unchanged(program: Program) -> Linked {
        let graph = DependencyGraph::build(&[]);
        Linked {
            program,
            hints: Hints::default(),
            graph,
            order: vec![0],
            modules: Vec::new(),
        }
    }
}

pub fn uses_modules(program: &Program) -> bool {
    program
        .statements
        .iter()
        .any(|statement| matches!(statement, Stmt::Import(_) | Stmt::Export(_)))
}

#[derive(Debug, Default)]
pub struct ModuleSystem {
    cache: ModuleCache,
    search_paths: Vec<PathBuf>,
}

impl ModuleSystem {
    pub fn new() -> Self {
        ModuleSystem::default()
    }

    pub fn with_search_paths<I, P>(paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        ModuleSystem {
            cache: ModuleCache::new(),
            search_paths: paths
                .into_iter()
                .filter_map(|p| p.as_ref().canonicalize().ok())
                .collect(),
        }
    }

    pub fn from_environment() -> Self {
        match std::env::var_os("ARGON_PATH") {
            Some(value) => ModuleSystem::with_search_paths(std::env::split_paths(&value)),
            None => ModuleSystem::new(),
        }
    }

    pub fn stats(&self) -> CacheStats {
        self.cache.stats
    }

    pub fn cached_modules(&self) -> usize {
        self.cache.len()
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    fn config(&self, origin: Option<&Path>) -> Result<ResolverConfig> {
        let base = match origin.and_then(Path::parent) {
            Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
            _ => std::env::current_dir().map_err(|error| {
                ArgonError::new(
                    ErrorKind::ModuleInit,
                    format!("cannot determine the project directory: {error}"),
                )
            })?,
        };
        let root = base.canonicalize().map_err(|error| {
            ArgonError::new(
                ErrorKind::ModuleInit,
                format!("cannot open the project directory '{}': {error}", base.display()),
            )
        })?;
        Ok(ResolverConfig {
            root,
            search_paths: self.search_paths.clone(),
        })
    }

    pub fn link(&mut self, program: Program, origin: Option<&Path>) -> Result<Linked> {
        if !uses_modules(&program) {
            return Ok(Linked::unchanged(program));
        }
        self.cache.check_thread();
        let config = self.config(origin)?;
        let modules = Loader::new(&config, &mut self.cache).load(program, origin)?;

        let mut used: HashSet<String> = HashSet::new();
        let mut infos = Vec::with_capacity(modules.len());
        for module in &modules {
            let prefix = if module.id == 0 {
                String::new()
            } else if module.native {
                format!("@{}", module.name)
            } else {
                let mut prefix = module.name.clone();
                let mut copy = 1;
                while !used.insert(prefix.clone()) {
                    copy += 1;
                    prefix = format!("{}#{copy}", module.name);
                }
                prefix
            };
            infos.push(visibility::analyze(module, prefix)?);
        }

        let graph = DependencyGraph::build(&modules);
        // A lazy import cannot be part of an initialization cycle: nothing runs at import time.
        graph.eager_only().check_cycles(&infos)?;
        let eager = graph.eager_modules(0);
        let deferred: Vec<bool> = (0..modules.len())
            .map(|id| !eager[id] && !modules[id].native && infos[id].stateful)
            .collect();
        let scopes = modules
            .iter()
            .map(|module| namespace::build_scope(module, &infos))
            .collect::<Result<Vec<_>>>()?;

        let order = graph.init_order(0);
        let mut hints = Hints::default();
        let mut statements = Vec::new();
        for &id in &order {
            let mut rewriter = Rewriter::new(id, &infos, &scopes, &graph, &mut hints);
            let linked = rewriter.module(&modules[id].program.statements)?;
            if deferred[id] {
                let before: Vec<&visibility::ModuleInfo> = graph
                    .eager_only()
                    .dependencies(id)
                    .into_iter()
                    .filter(|&d| deferred[d])
                    .map(|d| &infos[d])
                    .collect();
                statements.extend(lazy::defer(&infos[id], linked, &before)?);
            } else {
                statements.extend(linked);
            }
        }

        let summaries = modules
            .iter()
            .zip(&infos)
            .map(|(module, info)| ModuleSummary {
                id: module.id,
                name: module.name.clone(),
                path: module.path.clone(),
                prefix: info.prefix.clone(),
                exports: info.exported_decls().map(|d| d.name.clone()).collect(),
                stateful: info.stateful,
                lazy: !eager[module.id],
            })
            .collect();
        Ok(Linked {
            program: Program { statements },
            hints,
            graph,
            order,
            modules: summaries,
        })
    }
}

pub fn link(program: Program, origin: Option<&Path>) -> Result<Linked> {
    ModuleSystem::from_environment().link(program, origin)
}
