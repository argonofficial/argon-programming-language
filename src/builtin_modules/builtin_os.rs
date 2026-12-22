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

use super::{as_str, invalid_argument, param, text_value, ArgKind, BuiltinModule, NativeContext, NativeFn, NativeImpl, Param, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::{ArrayData, Value};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

const PATH: &[Param] = &[param("path", ArgKind::Text)];
const PATH_AND_CONTENT: &[Param] = &[param("path", ArgKind::Text), param("content", ArgKind::Text)];
const NAME: &[Param] = &[param("name", ArgKind::Text)];
const NAME_AND_VALUE: &[Param] = &[param("name", ArgKind::Text), param("value", ArgKind::Text)];
const NONE: &[Param] = &[];

const fn function(
    name: &'static str,
    params: &'static [Param],
    result: ResultType,
    run: NativeImpl,
) -> NativeFn {
    NativeFn {
        name,
        params,
        required: params.len(),
        result,
        run,
    }
}

const NULL: ResultType = ResultType::Fixed(Type::Null);
const STRING: ResultType = ResultType::Fixed(Type::String);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "os",
    functions: &[
        function("read_file", PATH, STRING, read_file),
        function("write_file", PATH_AND_CONTENT, NULL, write_file),
        function("append_file", PATH_AND_CONTENT, NULL, append_file),
        function("delete_file", PATH, NULL, delete_file),
        function("file_exists", PATH, ResultType::Fixed(Type::Bool), file_exists),
        function("create_dir", PATH, NULL, create_dir),
        function("delete_dir", PATH, NULL, delete_dir),
        function("list_dir", PATH, ResultType::Fixed(Type::ArrayOf(BaseType::String)), list_dir),
        function("file_size", PATH, ResultType::Fixed(Type::Int), file_size),
        function("get_env", NAME, ResultType::Fixed(Type::Nullable(BaseType::String)), get_env),
        function("set_env", NAME_AND_VALUE, NULL, set_env),
        function("current_dir", NONE, STRING, current_dir),
        function("change_dir", PATH, NULL, change_dir),
        function("platform", NONE, STRING, platform),
        function("architecture", NONE, STRING, architecture),
        function("hostname", NONE, STRING, hostname),
        function("available_parallelism", NONE, ResultType::Fixed(Type::Int), available_parallelism),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

pub(crate) fn os_error(action: &str, subject: &str, error: &io::Error) -> ArgonError {
    let kind = match error.kind() {
        io::ErrorKind::NotFound => ErrorKind::FileNotFound,
        io::ErrorKind::PermissionDenied => ErrorKind::PermissionDenied,
        _ => ErrorKind::FileError,
    };
    ArgonError::new(kind, format!("cannot {action} '{subject}': {error}"))
}

pub(crate) fn file_error(message: String) -> ArgonError {
    ArgonError::new(ErrorKind::FileError, message)
}

fn read_file(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let bytes = fs::read(path).map_err(|e| os_error("read file", path, &e))?;
    String::from_utf8(bytes)
        .map(text_value)
        .map_err(|_| file_error(format!("cannot read file '{path}': it is not valid UTF-8 text")))
}

fn write_file(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    fs::write(path, as_str(&args[1])).map_err(|e| os_error("write file", path, &e))?;
    Ok(Value::Null)
}

fn append_file(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| os_error("append to file", path, &e))?;
    file.write_all(as_str(&args[1]).as_bytes())
        .map_err(|e| os_error("append to file", path, &e))?;
    Ok(Value::Null)
}

fn delete_file(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    fs::remove_file(path).map_err(|e| os_error("delete file", path, &e))?;
    Ok(Value::Null)
}

fn file_exists(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    Path::new(path)
        .try_exists()
        .map(Value::Bool)
        .map_err(|e| os_error("check whether the path exists", path, &e))
}

fn create_dir(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    fs::create_dir_all(path).map_err(|e| os_error("create directory", path, &e))?;
    Ok(Value::Null)
}

fn delete_dir(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    fs::remove_dir(path).map_err(|e| os_error("delete directory", path, &e))?;
    Ok(Value::Null)
}

fn list_dir(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(|e| os_error("list directory", path, &e))? {
        let entry = entry.map_err(|e| os_error("list directory", path, &e))?;
        let name = entry.file_name().into_string().map_err(|name| {
            file_error(format!(
                "cannot list directory '{path}': the name {name:?} is not valid UTF-8"
            ))
        })?;
        names.push(name);
    }
    names.sort_unstable();
    let items = names.into_iter().map(text_value).collect();
    Ok(Value::Array(ArrayData::new_ref(Some(BaseType::String), items)))
}

fn file_size(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let metadata = fs::metadata(path).map_err(|e| os_error("get the size of", path, &e))?;
    if !metadata.is_file() {
        return Err(file_error(format!(
            "cannot get the size of '{path}': it is not a file"
        )));
    }
    i64::try_from(metadata.len())
        .map(Value::Int)
        .map_err(|_| file_error(format!("the size of '{path}' does not fit in an Int")))
}

fn check_env_name(function: &str, name: &str) -> Result<()> {
    if name.is_empty() || name.contains(['=', '\0']) {
        return Err(invalid_argument(format!(
            "os.{function}: {name:?} is not a valid environment variable name (it must not be empty or contain '=' or a NUL character)"
        )));
    }
    Ok(())
}

fn get_env(_: Ctx, args: &[Value]) -> Result<Value> {
    let name = as_str(&args[0]);
    check_env_name("get_env", name)?;
    match std::env::var_os(name) {
        None => Ok(Value::Null),
        Some(value) => value.into_string().map(text_value).map_err(|_| {
            ArgonError::new(
                ErrorKind::InvalidConversion,
                format!("the value of the environment variable '{name}' is not valid UTF-8"),
            )
        }),
    }
}

fn set_env(_: Ctx, args: &[Value]) -> Result<Value> {
    let (name, value) = (as_str(&args[0]), as_str(&args[1]));
    check_env_name("set_env", name)?;
    if value.contains('\0') {
        return Err(invalid_argument(
            "os.set_env: an environment variable value must not contain a NUL character",
        ));
    }
    std::env::set_var(name, value);
    Ok(Value::Null)
}

fn current_dir(_: Ctx, _: &[Value]) -> Result<Value> {
    let path = std::env::current_dir()
        .map_err(|e| os_error("get", "the current directory", &e))?;
    path.into_os_string()
        .into_string()
        .map(text_value)
        .map_err(|_| file_error("the current directory is not valid UTF-8".to_string()))
}

fn change_dir(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    std::env::set_current_dir(path).map_err(|e| os_error("change directory to", path, &e))?;
    Ok(Value::Null)
}

fn platform(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(text_value(std::env::consts::OS))
}

fn architecture(_: Ctx, _: &[Value]) -> Result<Value> {
    Ok(text_value(std::env::consts::ARCH))
}

#[cfg(unix)]
fn system_hostname() -> Result<String> {
    extern "C" {
        fn gethostname(name: *mut std::os::raw::c_char, length: usize) -> std::os::raw::c_int;
    }
    let mut buffer = [0u8; 1024];
    let status = unsafe { gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if status != 0 {
        return Err(os_error("get", "the host name", &io::Error::last_os_error()));
    }
    let end = buffer.iter().position(|&byte| byte == 0).unwrap_or(buffer.len());
    String::from_utf8(buffer[..end].to_vec())
        .map_err(|_| file_error("the host name is not valid UTF-8".to_string()))
}

#[cfg(windows)]
fn system_hostname() -> Result<String> {
    std::env::var("COMPUTERNAME").map_err(|e| {
        file_error(format!("cannot get the host name: the COMPUTERNAME variable is unavailable ({e})"))
    })
}

#[cfg(not(any(unix, windows)))]
fn system_hostname() -> Result<String> {
    Err(file_error(
        "cannot get the host name: this platform does not provide one".to_string(),
    ))
}

fn hostname(_: Ctx, _: &[Value]) -> Result<Value> {
    system_hostname().map(text_value)
}

fn available_parallelism(_: Ctx, _: &[Value]) -> Result<Value> {
    let count = std::thread::available_parallelism()
        .map_err(|e| os_error("determine", "the available parallelism", &e))?;
    i64::try_from(count.get())
        .map(Value::Int)
        .map_err(|_| file_error("the available parallelism does not fit in an Int".to_string()))
}
