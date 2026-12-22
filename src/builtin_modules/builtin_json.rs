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
use super::{as_i64, as_str, invalid_argument, native, native_with_optional, param, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::Type;
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::{maps, ArrayData, Value};
use std::fmt::Write as _;
use std::fs;

const MAX_DEPTH: usize = 256;

const TEXT: &[Param] = &[param("text", ArgKind::Text)];
const VALUE: &[Param] = &[param("value", ArgKind::Any)];
const VALUE_AND_INDENT: &[Param] = &[param("value", ArgKind::Any), param("indent", ArgKind::Int)];
const PATH: &[Param] = &[param("path", ArgKind::Text)];
const PATH_AND_VALUE: &[Param] = &[param("path", ArgKind::Text), param("value", ArgKind::Any)];

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "json",
    functions: &[
        native("parse", TEXT, ResultType::Fixed(Type::Any), parse),
        native("valid", TEXT, ResultType::Fixed(Type::Bool), valid),
        native("stringify", VALUE, ResultType::Fixed(Type::String), stringify),
        native_with_optional("pretty", VALUE_AND_INDENT, 1, ResultType::Fixed(Type::String), pretty),
        native("load", PATH, ResultType::Fixed(Type::Any), load),
        native("save", PATH_AND_VALUE, ResultType::Fixed(Type::Null), save),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn json_error(message: String) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidConversion, message)
}

struct Parser<'a> {
    source: &'a str,
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Parser<'a> {
    fn fail<T>(&self, why: impl AsRef<str>) -> Result<T> {
        self.fail_at(self.position, why)
    }

    fn fail_at<T>(&self, offset: usize, why: impl AsRef<str>) -> Result<T> {
        let before = &self.source[..offset.min(self.source.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        Err(json_error(format!(
            "json: invalid JSON at line {line}, column {column}: {}",
            why.as_ref()
        )))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn found(&self) -> String {
        match self.source[self.position..].chars().next() {
            Some(c) => format!("unexpected character {c:?}"),
            None => "unexpected end of the text".to_string(),
        }
    }

    fn expect(&mut self, byte: u8) -> Result<()> {
        if self.peek() == Some(byte) {
            self.position += 1;
            Ok(())
        } else {
            self.fail(format!("{}, expected '{}'", self.found(), byte as char))
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value> {
        if self.source[self.position..].starts_with(word) {
            self.position += word.len();
            Ok(value)
        } else {
            self.fail(self.found())
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return self.fail(format!("nesting is deeper than {MAX_DEPTH} levels"));
        }
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(text_value),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.fail(self.found()),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value> {
        self.position += 1;
        let map = maps::new(Type::map_of(Type::String, Type::Any));
        let Value::Map(handle) = &map else { unreachable!("maps::new returns a map") };
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(map);
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return self.fail(format!("{}, expected a String key", self.found()));
            }
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            let value = self.value(depth + 1)?;
            maps::set(handle, &text_value(key), value)?;
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b'}') => {
                    self.position += 1;
                    return Ok(map);
                }
                _ => return self.fail(format!("{}, expected ',' or '}}'", self.found())),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value> {
        self.position += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return Ok(Value::Array(ArrayData::new_ref(None, items)));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b']') => {
                    self.position += 1;
                    return Ok(Value::Array(ArrayData::new_ref(None, items)));
                }
                _ => return self.fail(format!("{}, expected ',' or ']'", self.found())),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32> {
        let digits = self.source.get(self.position..self.position + 4);
        match digits.filter(|d| d.bytes().all(|c| c.is_ascii_hexdigit())) {
            Some(d) => {
                self.position += 4;
                Ok(u32::from_str_radix(d, 16).unwrap_or(0))
            }
            None => self.fail("a \\u escape needs four hex digits"),
        }
    }

    fn string(&mut self) -> Result<String> {
        let start = self.position;
        self.position += 1;
        let mut out = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return self.fail_at(start, "the String is not closed");
            };
            match byte {
                b'"' => {
                    self.position += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.position += 1;
                    let escape = self.peek();
                    self.position += 1;
                    match escape {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => {
                            let first = self.hex4()?;
                            let code = if (0xD800..0xDC00).contains(&first) {
                                if self.source[self.position..].starts_with("\\u") {
                                    self.position += 2;
                                    let second = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&second) {
                                        return self.fail("a high surrogate must be followed by a low surrogate");
                                    }
                                    0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                                } else {
                                    return self.fail("a high surrogate must be followed by a low surrogate");
                                }
                            } else if (0xDC00..0xE000).contains(&first) {
                                return self.fail("a low surrogate without a high surrogate");
                            } else {
                                first
                            };
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        _ => {
                            self.position -= 1;
                            return self.fail("invalid escape sequence");
                        }
                    }
                }
                0..=0x1F => return self.fail("a control character must be escaped inside a String"),
                _ => {
                    let c = self.source[self.position..].chars().next().unwrap_or('\u{FFFD}');
                    out.push(c);
                    self.position += c.len_utf8();
                }
            }
        }
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek() {
            Some(b'0') => self.position += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return self.fail("a number needs a digit"),
        }
        let mut whole = true;
        if self.peek() == Some(b'.') {
            whole = false;
            self.position += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.fail("a digit must follow the decimal point");
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            whole = false;
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.fail("a digit must follow the exponent");
            }
            self.digits();
        }
        let text = &self.source[start..self.position];
        if whole {
            if let Ok(n) = text.parse::<i64>() {
                return Ok(Value::Int(n));
            }
        }
        match text.parse::<f64>() {
            Ok(f) if f.is_finite() => Ok(Value::Float(f)),
            _ => self.fail_at(start, format!("the number {text} is out of range")),
        }
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
    }
}

fn parse_text(source: &str) -> Result<Value> {
    let mut parser = Parser {
        source,
        bytes: source.as_bytes(),
        position: 0,
    };
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.position < source.len() {
        return parser.fail(format!("{} after the end of the value", parser.found()));
    }
    Ok(value)
}

fn parse(_: Ctx, args: &[Value]) -> Result<Value> {
    parse_text(as_str(&args[0]))
}

fn valid(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(Value::Bool(parse_text(as_str(&args[0])).is_ok()))
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Writer {
    out: String,
    indent: Option<usize>,
}

impl Writer {
    fn newline(&mut self, depth: usize) {
        if let Some(width) = self.indent {
            self.out.push('\n');
            self.out.extend(std::iter::repeat(' ').take(width * depth));
        }
    }

    fn unsupported(what: &str) -> ArgonError {
        json_error(format!("json: {what} cannot be converted to JSON"))
    }

    fn container(&mut self, open: char, close: char, entries: Vec<(Option<String>, &Value)>, depth: usize) -> Result<()> {
        self.out.push(open);
        if entries.is_empty() {
            self.out.push(close);
            return Ok(());
        }
        for (index, (key, value)) in entries.iter().enumerate() {
            if index > 0 {
                self.out.push(',');
            }
            self.newline(depth + 1);
            if let Some(key) = key {
                write_string(&mut self.out, key);
                self.out.push(':');
                if self.indent.is_some() {
                    self.out.push(' ');
                }
            }
            self.value(value, depth + 1)?;
        }
        self.newline(depth);
        self.out.push(close);
        Ok(())
    }

    fn value(&mut self, value: &Value, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(json_error(format!(
                "json: the value is nested deeper than {MAX_DEPTH} levels (or refers to itself)"
            )));
        }
        match value {
            Value::Null => self.out.push_str("null"),
            Value::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            Value::Int(n) => {
                let _ = write!(self.out, "{n}");
            }
            Value::Float(f) if f.is_finite() => {
                let _ = write!(self.out, "{f:?}");
            }
            Value::Float(f) => return Err(Self::unsupported(&format!("the number {f}"))),
            Value::Num(num) => {
                let _ = write!(self.out, "{num}");
            }
            Value::Str(text) => write_string(&mut self.out, text),
            Value::Array(array) => {
                let data = array.try_borrow().map_err(|_| Self::unsupported("an array that is in use"))?;
                let entries = data.items.iter().map(|item| (None, item)).collect();
                return self.container('[', ']', entries, depth);
            }
            Value::Map(map) => {
                let data = map.try_borrow().map_err(|_| Self::unsupported("a map that is in use"))?;
                let entries = data
                    .entries()
                    .map(|(key, value)| (Some(key.to_string()), value))
                    .collect();
                return self.container('{', '}', entries, depth);
            }
            Value::Struct(data) => {
                let fields = data.fields.try_borrow().map_err(|_| Self::unsupported("a struct that is in use"))?;
                let entries = data
                    .names
                    .iter()
                    .zip(fields.iter())
                    .map(|(name, field)| (Some(name.clone()), field))
                    .collect();
                return self.container('{', '}', entries, depth);
            }
            Value::Function(_) => return Err(Self::unsupported("a function")),
            Value::Task(_) => return Err(Self::unsupported("a task")),
            Value::Enum(_) => return Err(Self::unsupported("an enum value")),
            Value::Error(_) => return Err(Self::unsupported("an error value")),
            Value::Cell(_) => return Err(Self::unsupported("this value")),
        }
        Ok(())
    }
}

fn to_json(value: &Value, indent: Option<usize>) -> Result<String> {
    let mut writer = Writer {
        out: String::new(),
        indent,
    };
    writer.value(value, 0)?;
    Ok(writer.out)
}

fn stringify(_: Ctx, args: &[Value]) -> Result<Value> {
    to_json(&args[0], None).map(text_value)
}

fn indent_arg(args: &[Value]) -> Result<usize> {
    match args.get(1) {
        None => Ok(2),
        Some(value) => {
            let indent = as_i64(value);
            usize::try_from(indent)
                .ok()
                .filter(|n| *n <= 16)
                .ok_or_else(|| invalid_argument(format!("json.pretty: the indent must be between 0 and 16, found {indent}")))
        }
    }
}

fn pretty(_: Ctx, args: &[Value]) -> Result<Value> {
    to_json(&args[0], Some(indent_arg(args)?)).map(text_value)
}

fn load(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let bytes = fs::read(path).map_err(|e| os_error("read file", path, &e))?;
    let text = String::from_utf8(bytes).map_err(|_| {
        ArgonError::new(ErrorKind::FileError, format!("cannot read file '{path}': it is not valid UTF-8 text"))
    })?;
    parse_text(text.strip_prefix('\u{feff}').unwrap_or(&text))
        .map_err(|e| ArgonError::new(e.kind, format!("{} (in file '{path}')", e.message)))
}

fn save(_: Ctx, args: &[Value]) -> Result<Value> {
    let path = as_str(&args[0]);
    let mut text = to_json(&args[1], Some(2))?;
    text.push('\n');
    fs::write(path, text).map_err(|e| os_error("write file", path, &e))?;
    Ok(Value::Null)
}
