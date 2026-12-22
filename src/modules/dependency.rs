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

use super::loader::{LoadedModule, ModuleId};
use super::visibility::ModuleInfo;
use crate::errors::{ArgonError, ErrorKind, Position, Result};

#[derive(Debug, Clone)]
pub struct DependencyGraph {
    edges: Vec<Vec<(ModuleId, Position)>>,
    /// For each edge, whether every import of that module in this file is `lazy`.
    lazy: Vec<Vec<bool>>,
    names: Vec<String>,
}

impl DependencyGraph {
    pub fn build(modules: &[LoadedModule]) -> Self {
        let mut edges = Vec::with_capacity(modules.len());
        let mut lazy = Vec::with_capacity(modules.len());
        for module in modules {
            let mut list: Vec<(ModuleId, Position)> = Vec::new();
            let mut flags: Vec<bool> = Vec::new();
            for edge in &module.imports {
                match list.iter().position(|(target, _)| *target == edge.target) {
                    None => {
                        list.push((edge.target, edge.pos));
                        flags.push(edge.lazy);
                    }
                    Some(at) => flags[at] &= edge.lazy,
                }
            }
            edges.push(list);
            lazy.push(flags);
        }
        DependencyGraph {
            edges,
            lazy,
            names: modules.iter().map(|m| m.name.clone()).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.edges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }

    pub fn dependencies(&self, id: ModuleId) -> Vec<ModuleId> {
        self.edges[id].iter().map(|(target, _)| *target).collect()
    }

    /// The same graph without its `lazy import` edges.
    pub fn eager_only(&self) -> DependencyGraph {
        let mut graph = self.clone();
        for (list, flags) in graph.edges.iter_mut().zip(&self.lazy) {
            let mut index = 0;
            list.retain(|_| {
                index += 1;
                !flags[index - 1]
            });
        }
        graph.lazy = graph.edges.iter().map(|l| vec![false; l.len()]).collect();
        graph
    }

    /// Modules that run when the program starts: reachable from `root` through plain imports.
    pub fn eager_modules(&self, root: ModuleId) -> Vec<bool> {
        let eager = self.eager_only();
        let mut seen = vec![false; self.edges.len()];
        seen[root] = true;
        for id in eager.reachable(root) {
            seen[id] = true;
        }
        seen
    }

    pub fn name(&self, id: ModuleId) -> &str {
        &self.names[id]
    }

    pub fn reachable(&self, id: ModuleId) -> Vec<ModuleId> {
        let mut seen = vec![false; self.edges.len()];
        let mut order = Vec::new();
        let mut stack: Vec<ModuleId> = self.dependencies(id).into_iter().rev().collect();
        while let Some(next) = stack.pop() {
            if seen[next] {
                continue;
            }
            seen[next] = true;
            order.push(next);
            stack.extend(self.dependencies(next).into_iter().rev());
        }
        order
    }

    pub fn init_order(&self, root: ModuleId) -> Vec<ModuleId> {
        let mut visited = vec![false; self.edges.len()];
        let mut order = Vec::with_capacity(self.edges.len());
        let mut stack: Vec<(ModuleId, usize)> = vec![(root, 0)];
        visited[root] = true;
        while let Some(&(node, next)) = stack.last() {
            if let Some(&(target, _)) = self.edges[node].get(next) {
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                if !visited[target] {
                    visited[target] = true;
                    stack.push((target, 0));
                }
            } else {
                order.push(node);
                stack.pop();
            }
        }
        order
    }

    pub fn cycles(&self) -> Vec<Vec<ModuleId>> {
        let n = self.edges.len();
        let mut index = vec![usize::MAX; n];
        let mut low = vec![0usize; n];
        let mut on_stack = vec![false; n];
        let mut stack: Vec<ModuleId> = Vec::new();
        let mut counter = 0usize;
        let mut components: Vec<Vec<ModuleId>> = Vec::new();
        for start in 0..n {
            if index[start] != usize::MAX {
                continue;
            }
            let mut work: Vec<(ModuleId, usize)> = vec![(start, 0)];
            index[start] = counter;
            low[start] = counter;
            counter += 1;
            stack.push(start);
            on_stack[start] = true;
            while let Some(&(node, next)) = work.last() {
                if let Some(&(target, _)) = self.edges[node].get(next) {
                    if let Some(top) = work.last_mut() {
                        top.1 += 1;
                    }
                    if index[target] == usize::MAX {
                        index[target] = counter;
                        low[target] = counter;
                        counter += 1;
                        stack.push(target);
                        on_stack[target] = true;
                        work.push((target, 0));
                    } else if on_stack[target] {
                        low[node] = low[node].min(index[target]);
                    }
                } else {
                    work.pop();
                    if let Some(&(parent, _)) = work.last() {
                        low[parent] = low[parent].min(low[node]);
                    }
                    if low[node] == index[node] {
                        let mut component = Vec::new();
                        while let Some(member) = stack.pop() {
                            on_stack[member] = false;
                            component.push(member);
                            if member == node {
                                break;
                            }
                        }
                        let self_loop = component.len() == 1
                            && self.edges[component[0]].iter().any(|(t, _)| *t == component[0]);
                        if component.len() > 1 || self_loop {
                            component.sort_unstable();
                            components.push(component);
                        }
                    }
                }
            }
        }
        components.sort();
        components
    }

    fn cycle_through(&self, from: ModuleId, component: &[ModuleId]) -> Vec<ModuleId> {
        let mut parent: Vec<Option<ModuleId>> = vec![None; self.edges.len()];
        let mut seen = vec![false; self.edges.len()];
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(from);
        while let Some(node) = queue.pop_front() {
            for &(target, _) in &self.edges[node] {
                if !component.contains(&target) {
                    continue;
                }
                if target == from {
                    let mut path = vec![from];
                    let mut cursor = node;
                    let mut reversed = vec![];
                    while cursor != from {
                        reversed.push(cursor);
                        cursor = parent[cursor].unwrap_or(from);
                    }
                    reversed.reverse();
                    path.extend(reversed);
                    path.push(from);
                    return path;
                }
                if !seen[target] {
                    seen[target] = true;
                    parent[target] = Some(node);
                    queue.push_back(target);
                }
            }
        }
        vec![from, from]
    }

    pub fn check_cycles(&self, infos: &[ModuleInfo]) -> Result<()> {
        for component in self.cycles() {
            let stateful: Vec<ModuleId> = component
                .iter()
                .copied()
                .filter(|&id| infos[id].stateful)
                .collect();
            let is_self_import = component.len() == 1;
            if stateful.len() < 2 && !is_self_import {
                continue;
            }
            let start = stateful.first().copied().unwrap_or(component[0]);
            let path = self.cycle_through(start, &component);
            let shown: Vec<&str> = path.iter().map(|&id| self.names[id].as_str()).collect();
            let at = self.edges[start]
                .iter()
                .find(|(target, _)| *target == path[1])
                .map(|(_, pos)| *pos)
                .unwrap_or(Position::UNKNOWN);
            let message = if is_self_import {
                format!("module '{}' imports itself", self.names[start])
            } else {
                format!("circular module dependency: {}", shown.join(" -> "))
            };
            let help = if is_self_import {
                "remove the import".to_string()
            } else {
                let names: Vec<&str> = stateful.iter().map(|&id| self.names[id].as_str()).collect();
                format!(
                    "these modules run code when they initialize ({}), so none of them can be initialized first; move the shared declarations into a third module, or keep top-level statements and 'let' in only one module of the cycle",
                    names.join(", ")
                )
            };
            return Err(ArgonError::new(ErrorKind::CircularDependency, message)
                .with_help(help)
                .at(at));
        }
        Ok(())
    }

    pub fn render(&self, root: ModuleId) -> String {
        let mut out = String::new();
        out.push_str(&self.names[root]);
        out.push('\n');
        let mut expanded = vec![false; self.edges.len()];
        expanded[root] = true;
        let mut stack: Vec<(ModuleId, usize, String)> = vec![(root, 0, String::new())];
        while let Some((node, next, prefix)) = stack.pop() {
            let children = &self.edges[node];
            if next >= children.len() {
                continue;
            }
            stack.push((node, next + 1, prefix.clone()));
            let last = next + 1 == children.len();
            let child = children[next].0;
            let branch = if last { "└── " } else { "├── " };
            out.push_str(&prefix);
            out.push_str(branch);
            out.push_str(&self.names[child]);
            if expanded[child] {
                out.push_str(" (*)\n");
                continue;
            }
            out.push('\n');
            expanded[child] = true;
            let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
            stack.push((child, 0, child_prefix));
        }
        out
    }
}
