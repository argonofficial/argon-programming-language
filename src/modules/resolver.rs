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

use crate::ast::ModulePath;
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use std::path::{Path, PathBuf};

pub const MODULE_EXTENSION: &str = "arg";

#[derive(Debug, Clone)]
pub struct ResolverConfig {
    pub root: PathBuf,
    pub search_paths: Vec<PathBuf>,
}

impl ResolverConfig {
    pub fn roots(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.root).chain(self.search_paths.iter())
    }

    pub fn root_of(&self, file: &Path) -> Option<&PathBuf> {
        self.roots().find(|root| file.starts_with(root))
    }
}

fn is_valid_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

pub fn validate(path: &ModulePath) -> Result<()> {
    let shown = path.dotted();
    if path.segments.is_empty() {
        return Err(ArgonError::new(ErrorKind::InvalidModulePath, "the module path is empty")
            .at(path.pos));
    }
    for segment in &path.segments {
        if !is_valid_segment(segment) {
            return Err(ArgonError::new(
                ErrorKind::InvalidModulePath,
                format!("invalid module path '{shown}': '{segment}' is not a valid module name"),
            )
            .with_help("module names are made of letters, digits and '_' and do not start with a digit")
            .at(path.pos));
        }
    }
    Ok(())
}

pub fn relative_file(path: &ModulePath) -> PathBuf {
    let mut file = PathBuf::new();
    for segment in &path.segments {
        file.push(segment);
    }
    file.set_extension(MODULE_EXTENSION);
    file
}

pub fn candidates(
    importer_dir: &Path,
    path: &ModulePath,
    config: &ResolverConfig,
    at: Position,
) -> Result<Vec<PathBuf>> {
    validate(path).map_err(|e| e.at(at))?;
    let relative = relative_file(path);
    let mut bases: Vec<&Path> = vec![importer_dir];
    bases.extend(config.roots().map(PathBuf::as_path));
    let mut found: Vec<PathBuf> = Vec::new();
    for base in bases {
        let candidate = base.join(&relative);
        if !candidate.is_file() {
            continue;
        }
        let canonical = candidate.canonicalize().map_err(|error| {
            ArgonError::new(
                ErrorKind::ModuleInit,
                format!("cannot resolve module '{}': {error}", path.dotted()),
            )
            .at(at)
        })?;
        if config.root_of(&canonical).is_none() {
            return Err(ArgonError::new(
                ErrorKind::InvalidModulePath,
                format!(
                    "module '{}' resolves to '{}', which is outside the module search roots",
                    path.dotted(),
                    canonical.display()
                ),
            )
            .with_help("modules must live below the project directory or a configured search path")
            .at(at));
        }
        if !found.contains(&canonical) {
            found.push(canonical);
        }
    }
    Ok(found)
}

pub fn choose(
    found: Vec<PathBuf>,
    path: &ModulePath,
    importer_dir: &Path,
    config: &ResolverConfig,
    at: Position,
) -> Result<PathBuf> {
    match found.len() {
        1 => Ok(found.into_iter().next().unwrap_or_default()),
        0 => {
            let relative = relative_file(path);
            let mut places: Vec<String> = vec![importer_dir.join(&relative).display().to_string()];
            for root in config.roots() {
                let place = root.join(&relative).display().to_string();
                if !places.contains(&place) {
                    places.push(place);
                }
            }
            Err(ArgonError::new(
                ErrorKind::ModuleNotFound,
                format!("cannot find module '{}'", path.dotted()),
            )
            .with_help(format!("looked for {}", places.join(", ")))
            .at(at))
        }
        _ => {
            let list: Vec<String> = found.iter().map(|f| format!("'{}'", f.display())).collect();
            Err(ArgonError::new(
                ErrorKind::AmbiguousModule,
                format!(
                    "the module path '{}' is ambiguous: it matches {}",
                    path.dotted(),
                    list.join(" and ")
                ),
            )
            .with_help("rename one of the files, or remove one of the module search paths")
            .at(at))
        }
    }
}

pub fn logical_name(file: &Path, config: &ResolverConfig) -> String {
    let relative = config
        .root_of(file)
        .and_then(|root| file.strip_prefix(root).ok())
        .unwrap_or(file);
    let stem = relative.with_extension("");
    let parts: Vec<String> = stem
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    parts.join(".")
}
