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

use super::{as_str, bytes_arg, bytes_value, native, param, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::Value;

const TEXT: &[Param] = &[param("text", ArgKind::Text)];
const BYTES: &[Param] = &[param("bytes", ArgKind::Array)];

const STRING: ResultType = ResultType::Fixed(Type::String);
const BYTE_ARRAY: ResultType = ResultType::Fixed(Type::ArrayOf(BaseType::Int));

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "encoding",
    functions: &[
        native("base64_encode", TEXT, STRING, base64_encode),
        native("base64_decode", TEXT, STRING, base64_decode),
        native("hex_encode", TEXT, STRING, hex_encode),
        native("hex_decode", TEXT, STRING, hex_decode),
        native("url_encode", TEXT, STRING, url_encode),
        native("url_decode", TEXT, STRING, url_decode),
        native("to_bytes", TEXT, BYTE_ARRAY, to_bytes),
        native("from_bytes", BYTES, STRING, from_bytes),
        native("bytes_to_hex", BYTES, STRING, bytes_to_hex),
        native("hex_to_bytes", TEXT, BYTE_ARRAY, hex_to_bytes),
        native("bytes_to_base64", BYTES, STRING, bytes_to_base64),
        native("base64_to_bytes", TEXT, BYTE_ARRAY, base64_to_bytes),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn conversion(message: String) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidConversion, message)
}

fn utf8(bytes: Vec<u8>, function: &str) -> Result<Value> {
    String::from_utf8(bytes)
        .map(text_value)
        .map_err(|_| conversion(format!("encoding.{function}: the decoded bytes are not valid UTF-8 text")))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) fn base64_encode_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

fn base64_decode_text(text: &str, function: &str) -> Result<Vec<u8>> {
    let fail = |why: String| conversion(format!("encoding.{function}: invalid base64: {why}"));
    let text = text.trim().as_bytes();
    if text.len() % 4 != 0 {
        return Err(fail(format!("the length {} is not a multiple of 4", text.len())));
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let groups = text.len() / 4;
    for (index, group) in text.chunks(4).enumerate() {
        let padding = group.iter().rev().take_while(|&&c| c == b'=').count();
        if padding > 2 || (padding > 0 && index + 1 != groups) {
            return Err(fail("misplaced '=' padding".to_string()));
        }
        let mut n: u32 = 0;
        for (position, &c) in group.iter().enumerate() {
            let value = if position >= 4 - padding {
                0
            } else {
                ALPHABET
                    .iter()
                    .position(|&a| a == c)
                    .ok_or_else(|| fail(format!("'{}' is not a base64 character", c as char)))? as u32
            };
            n = (n << 6) | value;
        }
        out.push((n >> 16) as u8);
        if padding < 2 {
            out.push((n >> 8) as u8);
        }
        if padding < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

fn base64_encode(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(base64_encode_bytes(as_str(&args[0]).as_bytes())))
}

fn base64_decode(_: Ctx, args: &[Value]) -> Result<Value> {
    utf8(base64_decode_text(as_str(&args[0]), "base64_decode")?, "base64_decode")
}

fn bytes_to_base64(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(base64_encode_bytes(&bytes_arg(&args[0], "encoding.bytes_to_base64")?)))
}

fn base64_to_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(bytes_value(&base64_decode_text(as_str(&args[0]), "base64_to_bytes")?))
}

fn hex_of(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn hex_decode_text(text: &str, function: &str) -> Result<Vec<u8>> {
    let fail = |why: String| conversion(format!("encoding.{function}: invalid hex: {why}"));
    let text = text.trim();
    if text.len() % 2 != 0 {
        return Err(fail(format!("the length {} is odd", text.len())));
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let digit = |c: u8| {
                (c as char)
                    .to_digit(16)
                    .ok_or_else(|| fail(format!("'{}' is not a hex digit", c as char)))
            };
            Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
        })
        .collect()
}

fn hex_encode(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(hex_of(as_str(&args[0]).as_bytes())))
}

fn hex_decode(_: Ctx, args: &[Value]) -> Result<Value> {
    utf8(hex_decode_text(as_str(&args[0]), "hex_decode")?, "hex_decode")
}

fn bytes_to_hex(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(text_value(hex_of(&bytes_arg(&args[0], "encoding.bytes_to_hex")?)))
}

fn hex_to_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(bytes_value(&hex_decode_text(as_str(&args[0]), "hex_to_bytes")?))
}

fn url_encode(_: Ctx, args: &[Value]) -> Result<Value> {
    let mut out = String::new();
    for &byte in as_str(&args[0]).as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Ok(text_value(out))
}

pub(crate) fn percent_decode(text: &str, function: &str) -> Result<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = bytes.get(index + 1..index + 3).and_then(|pair| std::str::from_utf8(pair).ok());
            let byte = pair
                .filter(|pair| pair.bytes().all(|c| c.is_ascii_hexdigit()))
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| {
                    conversion(format!(
                        "encoding.{function}: '%' at position {index} is not followed by two hex digits"
                    ))
                })?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| conversion(format!("encoding.{function}: the decoded bytes are not valid UTF-8 text")))
}

fn url_decode(_: Ctx, args: &[Value]) -> Result<Value> {
    percent_decode(as_str(&args[0]), "url_decode").map(text_value)
}

fn to_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    Ok(bytes_value(as_str(&args[0]).as_bytes()))
}

fn from_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    utf8(bytes_arg(&args[0], "encoding.from_bytes")?, "from_bytes")
}
