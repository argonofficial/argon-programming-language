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

use super::builtin_os::{file_error, os_error};
use super::{as_i64, as_str, bytes_arg, bytes_value, invalid_argument, native, native_with_optional, param, string_array, strings_arg, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::{ArgonError, Result};
use crate::vm::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

const MAX_OPEN_FILES: usize = 1024;
const MAX_READ: i64 = 1 << 30;

const PATH: &[Param] = &[param("path", ArgKind::Text)];
const PATH_AND_MODE: &[Param] = &[param("path", ArgKind::Text), param("mode", ArgKind::Text)];
const PATH_AND_TEXT_ARRAY: &[Param] = &[param("path", ArgKind::Text), param("lines", ArgKind::Array)];
const PATH_AND_BYTES: &[Param] = &[param("path", ArgKind::Text), param("bytes", ArgKind::Array)];
const PATH_AND_SIZE: &[Param] = &[param("path", ArgKind::Text), param("size", ArgKind::Int)];
const FROM_TO: &[Param] = &[param("from", ArgKind::Text), param("to", ArgKind::Text)];
const HANDLE: &[Param] = &[param("handle", ArgKind::Int)];
const HANDLE_AND_COUNT: &[Param] = &[param("handle", ArgKind::Int), param("count", ArgKind::Int)];
const HANDLE_AND_TEXT: &[Param] = &[param("handle", ArgKind::Int), param("text", ArgKind::Text)];
const HANDLE_AND_BYTES: &[Param] = &[param("handle", ArgKind::Int), param("bytes", ArgKind::Array)];
const SEEK: &[Param] = &[
    param("handle", ArgKind::Int),
    param("offset", ArgKind::Int),
    param("whence", ArgKind::Text),
];
const NONE: &[Param] = &[];

const NULL: ResultType = ResultType::Fixed(Type::Null);
const INT: ResultType = ResultType::Fixed(Type::Int);
const BOOL: ResultType = ResultType::Fixed(Type::Bool);
const STRING: ResultType = ResultType::Fixed(Type::String);
const STRINGS: ResultType = ResultType::Fixed(Type::ArrayOf(BaseType::String));
const BYTES: ResultType = ResultType::Fixed(Type::ArrayOf(BaseType::Int));

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "io",
    functions: &[
        native_with_optional("open", PATH_AND_MODE, 1, INT, open),
        native("close", HANDLE, NULL, close),
        native("read", HANDLE_AND_COUNT, STRING, read),
        native("read_all", HANDLE, STRING, read_all),
        native("read_line", HANDLE, ResultType::Fixed(Type::Nullable(BaseType::String)), read_line),
        native("read_chunk", HANDLE_AND_COUNT, BYTES, read_chunk),
        native("write", HANDLE_AND_TEXT, INT, write),
        native("write_line", HANDLE_AND_TEXT, INT, write_line),
        native("write_chunk", HANDLE_AND_BYTES, INT, write_chunk),
        native("sync", HANDLE, NULL, sync),
        native_with_optional("seek", SEEK, 2, INT, seek),
        native("tell", HANDLE, INT, tell),
        native("eof", HANDLE, BOOL, eof),
        native("size", HANDLE, INT, size),
        native("read_lines", PATH, STRINGS, read_lines),
        native("write_lines", PATH_AND_TEXT_ARRAY, NULL, write_lines),
        native("append_lines", PATH_AND_TEXT_ARRAY, NULL, append_lines),
        native("read_bytes", PATH, BYTES, read_bytes),
        native("write_bytes", PATH_AND_BYTES, NULL, write_bytes),
        native("append_bytes", PATH_AND_BYTES, NULL, append_bytes),
        native("copy", FROM_TO, INT, copy),
        native("rename", FROM_TO, NULL, rename),
        native("truncate", PATH_AND_SIZE, NULL, truncate),
        native("touch", PATH, NULL, touch),
        native("is_file", PATH, BOOL, is_file),
        native("is_dir", PATH, BOOL, is_dir),
        native("is_symlink", PATH, BOOL, is_symlink),
        native("modified", PATH, ResultType::Fixed(Type::Float), modified),
        native("walk", PATH, STRINGS, walk),
        native("remove_tree", PATH, NULL, remove_tree),
        native("temp_dir", NONE, STRING, temp_dir),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

struct OpenFile {
    file: BufReader<File>,
    path: String,
    readable: bool,
    writable: bool,
}

#[derive(Default)]
struct Table {
    next: i64,
    files: HashMap<i64, OpenFile>,
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(Table::default());
}

pub(crate) fn release_all() {
    let files = TABLE.with(|table| std::mem::take(&mut *table.borrow_mut()));
    drop(files);
}

fn with_file<T>(function: &str, handle: &Value, action: impl FnOnce(&mut OpenFile) -> Result<T>) -> Result<T> {
    let id = as_i64(handle);
    TABLE.with(|table| {
        let mut table = table.borrow_mut();
        let file = table.files.get_mut(&id).ok_or_else(|| {
            invalid_argument(format!("io.{function}: {id} is not an open file handle (was it closed?)"))
        })?;
        action(file)
    })
}

fn need_read(function: &str, file: &OpenFile) -> Result<()> {
    if file.readable {
        Ok(())
    } else {
        Err(file_error(format!(
            "io.{function}: '{}' was opened for writing only; open it with \"r\", \"r+\", \"w+\" or \"a+\" to read",
            file.path
        )))
    }
}

fn need_write(function: &str, file: &OpenFile) -> Result<()> {
    if file.writable {
        Ok(())
    } else {
        Err(file_error(format!(
            "io.{function}: '{}' was opened for reading only; open it with \"w\", \"a\", \"r+\", \"w+\" or \"a+\" to write",
            file.path
        )))
    }
}

fn count_arg(function: &str, value: &Value) -> Result<usize> {
    let count = as_i64(value);
    if !(0..=MAX_READ).contains(&count) {
        return Err(invalid_argument(format!(
            "io.{function}: the count must be between 0 and {MAX_READ}, found {count}"
        )));
    }
    Ok(count as usize)
}

fn open(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let mode = args.get(1).map_or("r", as_str);
    let mut options = OpenOptions::new();
    let (readable, writable) = match mode {
        "r" => {
            options.read(true);
            (true, false)
        }
        "w" => {
            options.write(true).create(true).truncate(true);
            (false, true)
        }
        "a" => {
            options.append(true).create(true);
            (false, true)
        }
        "r+" => {
            options.read(true).write(true);
            (true, true)
        }
        "w+" => {
            options.read(true).write(true).create(true).truncate(true);
            (true, true)
        }
        "a+" => {
            options.read(true).append(true).create(true);
            (true, true)
        }
        _ => {
            return Err(invalid_argument(format!(
                "io.open: unknown mode {mode:?}; use \"r\", \"w\", \"a\", \"r+\", \"w+\" or \"a+\""
            )))
        }
    };
    let file = options.open(path).map_err(|e| os_error("open file", path, &e))?;
    if file.metadata().map_or(false, |m| m.is_dir()) {
        return Err(file_error(format!("cannot open file '{path}': it is a directory")));
    }
    TABLE.with(|table| {
        let mut table = table.borrow_mut();
        if table.files.len() >= MAX_OPEN_FILES {
            return Err(file_error(format!(
                "io.open: too many open files ({MAX_OPEN_FILES}); close some with io.close"
            )));
        }
        table.next += 1;
        let id = table.next;
        table.files.insert(
            id,
            OpenFile {
                file: BufReader::new(file),
                path: path.to_string(),
                readable,
                writable,
            },
        );
        Ok(Value::Int(id))
    })
}

fn close(_: Ctx, args: &[Value]) -> Result<Value> {
    let id = as_i64(&args[0]);
    let removed = TABLE.with(|table| table.borrow_mut().files.remove(&id));
    match removed {
        Some(mut open_file) => {
            if open_file.writable {
                open_file
                    .file
                    .get_mut()
                    .flush()
                    .map_err(|e| os_error("close file", &open_file.path, &e))?;
            }
            Ok(Value::Null)
        }
        None => Err(invalid_argument(format!(
            "io.close: {id} is not an open file handle (was it already closed?)"
        ))),
    }
}

fn read_up_to(file: &mut OpenFile, count: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    (&mut file.file)
        .take(count as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| os_error("read file", &file.path, &e))?;
    Ok(bytes)
}

fn complete_utf8(file: &mut OpenFile, mut bytes: Vec<u8>) -> Result<Value> {
    loop {
        match std::str::from_utf8(&bytes) {
            Ok(_) => break,
            Err(error) if error.error_len().is_none() && bytes.len() - error.valid_up_to() < 4 => {
                let more = read_up_to(file, 1)?;
                if more.is_empty() {
                    return Err(not_utf8(&file.path));
                }
                bytes.extend(more);
            }
            Err(_) => return Err(not_utf8(&file.path)),
        }
    }
    Ok(text_value(String::from_utf8(bytes).map_err(|_| not_utf8("the file"))?))
}

fn not_utf8(path: &str) -> ArgonError {
    file_error(format!("cannot read file '{path}': it is not valid UTF-8 text"))
}

fn read(_: Ctx, args: &[Value]) -> Result<Value> {
    let count = count_arg("read", &args[1])?;
    with_file("read", &args[0], |file| {
        need_read("read", file)?;
        let bytes = read_up_to(file, count)?;
        complete_utf8(file, bytes)
    })
}

fn read_all(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("read_all", &args[0], |file| {
        need_read("read_all", file)?;
        let mut bytes = Vec::new();
        file.file
            .read_to_end(&mut bytes)
            .map_err(|e| os_error("read file", &file.path, &e))?;
        String::from_utf8(bytes).map(text_value).map_err(|_| not_utf8(&file.path))
    })
}

fn read_line(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("read_line", &args[0], |file| {
        need_read("read_line", file)?;
        let mut bytes = Vec::new();
        let read = file
            .file
            .read_until(b'\n', &mut bytes)
            .map_err(|e| os_error("read file", &file.path, &e))?;
        if read == 0 {
            return Ok(Value::Null);
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        String::from_utf8(bytes).map(text_value).map_err(|_| not_utf8(&file.path))
    })
}

fn read_chunk(_: Ctx, args: &[Value]) -> Result<Value> {
    let count = count_arg("read_chunk", &args[1])?;
    with_file("read_chunk", &args[0], |file| {
        need_read("read_chunk", file)?;
        Ok(bytes_value(&read_up_to(file, count)?))
    })
}

fn write_bytes_to(function: &str, handle: &Value, data: &[u8]) -> Result<Value> {
    with_file(function, handle, |file| {
        need_write(function, file)?;
        file.file
            .seek(SeekFrom::Current(0))
            .map_err(|e| os_error("write to file", &file.path, &e))?;
        file.file
            .get_mut()
            .write_all(data)
            .map_err(|e| os_error("write to file", &file.path, &e))?;
        Ok(Value::Int(data.len() as i64))
    })
}

fn write(_: Ctx, args: &[Value]) -> Result<Value> {
    write_bytes_to("write", &args[0], as_str(&args[1]).as_bytes())
}

fn write_line(_: Ctx, args: &[Value]) -> Result<Value> {
    let mut data = as_str(&args[1]).as_bytes().to_vec();
    data.push(b'\n');
    write_bytes_to("write_line", &args[0], &data)
}

fn write_chunk(_: Ctx, args: &[Value]) -> Result<Value> {
    let bytes = bytes_arg(&args[1], "io.write_chunk")?;
    write_bytes_to("write_chunk", &args[0], &bytes)
}

fn sync(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("sync", &args[0], |file| {
        file.file
            .get_ref()
            .sync_all()
            .map_err(|e| os_error("sync file", &file.path, &e))?;
        Ok(Value::Null)
    })
}

fn seek(_: Ctx, args: &[Value]) -> Result<Value> {
    let offset = as_i64(&args[1]);
    let whence = args.get(2).map_or("start", as_str);
    let target = match whence {
        "start" => u64::try_from(offset)
            .map(SeekFrom::Start)
            .map_err(|_| invalid_argument(format!("io.seek: a position from the start cannot be negative, found {offset}")))?,
        "current" => SeekFrom::Current(offset),
        "end" => SeekFrom::End(offset),
        other => {
            return Err(invalid_argument(format!(
                "io.seek: unknown whence {other:?}; use \"start\", \"current\" or \"end\""
            )))
        }
    };
    with_file("seek", &args[0], |file| {
        let position = file
            .file
            .seek(target)
            .map_err(|e| os_error("seek in file", &file.path, &e))?;
        i64::try_from(position)
            .map(Value::Int)
            .map_err(|_| file_error("the position does not fit in an Int".to_string()))
    })
}

fn tell(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("tell", &args[0], |file| {
        let position = file
            .file
            .stream_position()
            .map_err(|e| os_error("get the position in file", &file.path, &e))?;
        Ok(Value::Int(i64::try_from(position).unwrap_or(i64::MAX)))
    })
}

fn eof(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("eof", &args[0], |file| {
        need_read("eof", file)?;
        file.file
            .fill_buf()
            .map(|buffer| Value::Bool(buffer.is_empty()))
            .map_err(|e| os_error("read file", &file.path, &e))
    })
}

fn size(_: Ctx, args: &[Value]) -> Result<Value> {
    with_file("size", &args[0], |file| {
        let length = file
            .file
            .get_ref()
            .metadata()
            .map_err(|e| os_error("get the size of", &file.path, &e))?
            .len();
        i64::try_from(length)
            .map(Value::Int)
            .map_err(|_| file_error(format!("the size of '{}' does not fit in an Int", file.path)))
    })
}

fn read_text(path: &str) -> Result<String> {
    let bytes = fs::read(path).map_err(|e| os_error("read file", path, &e))?;
    String::from_utf8(bytes).map_err(|_| not_utf8(path))
}

fn read_lines(_: Ctx, args: &[Value]) -> Result<Value> {
    let text = read_text(as_str(&args[0]))?;
    Ok(string_array(text.lines().map(str::to_string)))
}

fn lines_text(args: &[Value], function: &str) -> Result<String> {
    let mut text = String::new();
    for line in strings_arg(&args[1], function)? {
        text.push_str(&line);
        text.push('\n');
    }
    Ok(text)
}

fn write_lines(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let text = lines_text(args, "io.write_lines")?;
    fs::write(path, text).map_err(|e| os_error("write file", path, &e))?;
    Ok(Value::Null)
}

fn append_to(path: &str, data: &[u8]) -> Result<Value> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| os_error("append to file", path, &e))?;
    file.write_all(data).map_err(|e| os_error("append to file", path, &e))?;
    Ok(Value::Null)
}

fn append_lines(_: Ctx, args: &[Value]) -> Result<Value> {
    let text = lines_text(args, "io.append_lines")?;
    append_to(as_str(&args[0]), text.as_bytes())
}

fn read_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let bytes = fs::read(path).map_err(|e| os_error("read file", path, &e))?;
    Ok(bytes_value(&bytes))
}

fn write_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let bytes = bytes_arg(&args[1], "io.write_bytes")?;
    fs::write(path, bytes).map_err(|e| os_error("write file", path, &e))?;
    Ok(Value::Null)
}

fn append_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let bytes = bytes_arg(&args[1], "io.append_bytes")?;
    append_to(as_str(&args[0]), &bytes)
}

fn copy(_: Ctx, args: &[Value]) -> Result<Value> {
    let (from, to) = (as_str(&args[0]), as_str(&args[1]));
    if crate::same_file(Path::new(from), Path::new(to)) {
        return Err(invalid_argument(format!(
            "io.copy: '{from}' and '{to}' are the same file; copying would erase it"
        )));
    }
    let copied = fs::copy(from, to).map_err(|e| os_error("copy file", from, &e))?;
    Ok(Value::Int(i64::try_from(copied).unwrap_or(i64::MAX)))
}

fn rename(_: Ctx, args: &[Value]) -> Result<Value> {
    let (from, to) = (as_str(&args[0]), as_str(&args[1]));
    fs::rename(from, to).map_err(|e| os_error("rename", from, &e))?;
    Ok(Value::Null)
}

fn truncate(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let size = u64::try_from(as_i64(&args[1]))
        .map_err(|_| invalid_argument("io.truncate: the size cannot be negative"))?;
    let file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|e| os_error("truncate file", path, &e))?;
    file.set_len(size).map_err(|e| os_error("truncate file", path, &e))?;
    Ok(Value::Null)
}

fn touch(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| os_error("touch file", path, &e))?;
    file.set_modified(std::time::SystemTime::now())
        .map_err(|e| os_error("touch file", path, &e))?;
    Ok(Value::Null)
}

fn is_file(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(Path::new(as_str(&args[0])).is_file()))
}

fn is_dir(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(Path::new(as_str(&args[0])).is_dir()))
}

fn is_symlink(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(Path::new(as_str(&args[0])).is_symlink()))
}

fn modified(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let time = fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(|e| os_error("get the modification time of", path, &e))?;
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    Ok(Value::Float(seconds))
}

fn walk_into(root: &Path, directory: &Path, prefix: &str, found: &mut Vec<String>, depth: usize) -> Result<()> {
    const MAX_DEPTH: usize = 256;
    if depth > MAX_DEPTH {
        return Err(file_error(format!(
            "cannot walk '{}': the directories are nested deeper than {MAX_DEPTH} levels",
            root.display()
        )));
    }
    let entries = fs::read_dir(directory).map_err(|e| os_error("list directory", &directory.to_string_lossy(), &e))?;
    for entry in entries {
        let entry = entry.map_err(|e| os_error("list directory", &directory.to_string_lossy(), &e))?;
        let name = entry.file_name().into_string().map_err(|name| {
            file_error(format!("cannot walk '{}': the name {name:?} is not valid UTF-8", root.display()))
        })?;
        let file_type = entry
            .file_type()
            .map_err(|e| os_error("inspect", &entry.path().to_string_lossy(), &e))?;
        if file_type.is_dir() {
            let relative = format!("{prefix}{name}/");
            found.push(relative.clone());
            walk_into(root, &entry.path(), &relative, found, depth + 1)?;
        } else {
            found.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

fn walk(_: Ctx, args: &[Value]) -> Result<Value> {
    let root = Path::new(as_str(&args[0]));
    let mut found = Vec::new();
    walk_into(root, root, "", &mut found, 0)?;
    found.sort_unstable();
    Ok(string_array(found))
}

fn remove_tree(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    if path.trim().is_empty() {
        return Err(invalid_argument("io.remove_tree: the path is empty"));
    }
    let target = Path::new(path);
    let metadata = fs::symlink_metadata(target).map_err(|e| os_error("delete", path, &e))?;
    let real = fs::canonicalize(target).map_err(|e| os_error("delete", path, &e))?;
    if real.parent().is_none() {
        return Err(invalid_argument(format!(
            "io.remove_tree: '{path}' is a file system root; refusing to delete it"
        )));
    }
    if metadata.is_dir() {
        fs::remove_dir_all(target)
    } else {
        fs::remove_file(target)
    }
    .map_err(|e| os_error("delete", path, &e))?;
    Ok(Value::Null)
}

fn temp_dir(_: Ctx, _: &[Value]) -> Result<Value> {
    std::env::temp_dir()
        .into_os_string()
        .into_string()
        .map(text_value)
        .map_err(|_| file_error("the temporary directory is not valid UTF-8".to_string()))
}
