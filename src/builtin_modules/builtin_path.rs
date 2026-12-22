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

use super::builtin_os::os_error;
use super::{as_str, native, param, string_array, strings_arg, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::Result;
use crate::vm::Value;
use std::path::{Component, Path, PathBuf};

const PATH: &[Param] = &[param("path", ArgKind::Text)];
const TWO_PATHS: &[Param] = &[param("base", ArgKind::Text), param("path", ArgKind::Text)];
const PARTS: &[Param] = &[param("parts", ArgKind::Array)];
const PATH_AND_EXTENSION: &[Param] = &[param("path", ArgKind::Text), param("extension", ArgKind::Text)];
const NONE: &[Param] = &[];

const STRING: ResultType = ResultType::Fixed(Type::String);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "path",
    functions: &[
        native("join", TWO_PATHS, STRING, join),
        native("join_all", PARTS, STRING, join_all),
        native("basename", PATH, STRING, basename),
        native("dirname", PATH, STRING, dirname),
        native("stem", PATH, STRING, stem),
        native("extension", PATH, STRING, extension),
        native("with_extension", PATH_AND_EXTENSION, STRING, with_extension),
        native("normalize", PATH, STRING, normalize),
        native("absolute", PATH, STRING, absolute),
        native("is_absolute", PATH, ResultType::Fixed(Type::Bool), is_absolute),
        native("split", PATH, ResultType::Fixed(Type::ArrayOf(BaseType::String)), split),
        native("separator", NONE, STRING, separator),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn text(path: &Path) -> Value {
    text_value(path.to_string_lossy())
}

fn join(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text(&Path::new(as_str(&args[0])).join(as_str(&args[1]))))
}

fn join_all(_: Ctx, args: &[Value]) -> Result<Value> {
    let parts = strings_arg(&args[0], "path.join_all")?;
    let mut joined = PathBuf::new();
    for part in &parts {
        joined.push(part);
    }
    Ok(text(&joined))
}

fn basename(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = Path::new(as_str(&args[0]));
    Ok(text_value(path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))
}

fn dirname(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = Path::new(as_str(&args[0]));
    Ok(match path.parent() {
        Some(parent) => text(parent),
        None if path.has_root() => text(path),
        None => text_value(""),
    })
}

fn stem(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = Path::new(as_str(&args[0]));
    Ok(text_value(path.file_stem().map(|n| n.to_string_lossy()).unwrap_or_default()))
}

fn extension(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = Path::new(as_str(&args[0]));
    Ok(text_value(path.extension().map(|n| n.to_string_lossy()).unwrap_or_default()))
}

fn with_extension(_: Ctx, args: &[Value]) -> Result<Value> {
    let extension = as_str(&args[1]);
    if extension.contains(['/', '\\']) {
        return Err(super::invalid_argument(
            "path.with_extension: the extension must not contain a path separator",
        ));
    }
    Ok(text(&Path::new(as_str(&args[0])).with_extension(extension.trim_start_matches('.'))))
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut parts: Vec<Component> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(component),
            },
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return PathBuf::from(".");
    }
    parts.iter().collect()
}

fn normalize(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text(&lexical_normalize(Path::new(as_str(&args[0])))))
}

fn absolute(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = Path::new(as_str(&args[0]));
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| os_error("get", "the current directory", &e))?
            .join(path)
    };
    Ok(text(&lexical_normalize(&full)))
}

fn is_absolute(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(Path::new(as_str(&args[0])).is_absolute()))
}

fn split(_: Ctx, args: &[Value]) -> Result<Value> {
    let parts = Path::new(as_str(&args[0]))
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned());
    Ok(string_array(parts))
}

fn separator(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(text_value(std::path::MAIN_SEPARATOR_STR))
}
