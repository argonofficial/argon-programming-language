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

use super::{as_i64, as_str, bytes_arg, bytes_value, invalid_argument, native, native_with_optional, param, string_array, text_value, ArgKind, BuiltinModule, NativeContext, Param, ResultType};
use crate::ast::{BaseType, Type};
use crate::errors::{ArgonError, ErrorKind, Result};
use crate::vm::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::time::Duration;

const MAX_HANDLES: usize = 256;
const DEFAULT_RECEIVE: i64 = 4096;
const MAX_RECEIVE: i64 = 1 << 26;
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 64 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

const HOST: &[Param] = &[param("host", ArgKind::Text)];
const HOST_PORT: &[Param] = &[param("host", ArgKind::Text), param("port", ArgKind::Int)];
const HOST_PORT_TIMEOUT: &[Param] = &[
    param("host", ArgKind::Text),
    param("port", ArgKind::Int),
    param("timeout", ArgKind::Number),
];
const HANDLE: &[Param] = &[param("handle", ArgKind::Int)];
const HANDLE_TEXT: &[Param] = &[param("handle", ArgKind::Int), param("text", ArgKind::Text)];
const HANDLE_BYTES: &[Param] = &[param("handle", ArgKind::Int), param("bytes", ArgKind::Array)];
const HANDLE_MAX: &[Param] = &[param("handle", ArgKind::Int), param("max", ArgKind::Int)];
const HANDLE_SECONDS: &[Param] = &[param("handle", ArgKind::Int), param("seconds", ArgKind::Number)];
const URL_TIMEOUT: &[Param] = &[param("url", ArgKind::Text), param("timeout", ArgKind::Number)];
const URL_BODY_TYPE: &[Param] = &[
    param("url", ArgKind::Text),
    param("body", ArgKind::Text),
    param("content_type", ArgKind::Text),
];

const NULL: ResultType = ResultType::Fixed(Type::Null);
const INT: ResultType = ResultType::Fixed(Type::Int);
const STRING: ResultType = ResultType::Fixed(Type::String);

pub static MODULE: BuiltinModule = BuiltinModule {
    name: "network",
    functions: &[
        native("resolve", HOST, ResultType::Fixed(Type::ArrayOf(BaseType::String)), resolve),
        native_with_optional("port_open", HOST_PORT_TIMEOUT, 2, ResultType::Fixed(Type::Bool), port_open),
        native_with_optional("tcp_connect", HOST_PORT_TIMEOUT, 2, INT, tcp_connect),
        native("tcp_listen", HOST_PORT, INT, tcp_listen),
        native("tcp_accept", HANDLE, INT, tcp_accept),
        native("send", HANDLE_TEXT, INT, send),
        native("send_bytes", HANDLE_BYTES, INT, send_bytes),
        native_with_optional("receive", HANDLE_MAX, 1, STRING, receive),
        native("receive_line", HANDLE, ResultType::Fixed(Type::Nullable(BaseType::String)), receive_line),
        native_with_optional(
            "receive_bytes",
            HANDLE_MAX,
            1,
            ResultType::Fixed(Type::ArrayOf(BaseType::Int)),
            receive_bytes,
        ),
        native("set_timeout", HANDLE_SECONDS, NULL, set_timeout),
        native("local_port", HANDLE, INT, local_port),
        native("peer_address", HANDLE, STRING, peer_address),
        native("close", HANDLE, NULL, close),
        native_with_optional("http_get", URL_TIMEOUT, 1, STRING, http_get),
        native_with_optional("http_post", URL_BODY_TYPE, 2, STRING, http_post),
    ],
    constants: &[],
};

type Ctx<'a, 'b> = &'a mut NativeContext<'b>;

fn network_error(message: String) -> ArgonError {
    ArgonError::new(ErrorKind::NetworkError, message)
}

fn net_error(action: &str, subject: &str, error: &io::Error) -> ArgonError {
    match error.kind() {
        io::ErrorKind::PermissionDenied => ArgonError::new(
            ErrorKind::PermissionDenied,
            format!("cannot {action} '{subject}': {error}"),
        ),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            network_error(format!("cannot {action} '{subject}': the operation timed out"))
        }
        _ => network_error(format!("cannot {action} '{subject}': {error}")),
    }
}

enum Socket {
    Stream(BufReader<TcpStream>),
    Listener(TcpListener),
}

struct Entry {
    socket: Socket,
    label: String,
}

#[derive(Default)]
struct Table {
    next: i64,
    entries: HashMap<i64, Entry>,
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(Table::default());
}

pub(crate) fn release_all() {
    let entries = TABLE.with(|table| std::mem::take(&mut *table.borrow_mut()));
    drop(entries);
}

fn add(socket: Socket, label: String) -> Result<Value> {
    TABLE.with(|table| {
        let mut table = table.borrow_mut();
        if table.entries.len() >= MAX_HANDLES {
            return Err(network_error(format!(
                "network: too many open sockets ({MAX_HANDLES}); close some with network.close"
            )));
        }
        table.next += 1;
        let id = table.next;
        table.entries.insert(id, Entry { socket, label });
        Ok(Value::Int(id))
    })
}

fn with_entry<T>(function: &str, handle: &Value, action: impl FnOnce(&mut Entry) -> Result<T>) -> Result<T> {
    let id = as_i64(handle);
    TABLE.with(|table| {
        let mut table = table.borrow_mut();
        let entry = table.entries.get_mut(&id).ok_or_else(|| {
            invalid_argument(format!("network.{function}: {id} is not an open socket handle (was it closed?)"))
        })?;
        action(entry)
    })
}

fn with_stream<T>(
    function: &str,
    handle: &Value,
    action: impl FnOnce(&mut BufReader<TcpStream>, &str) -> Result<T>,
) -> Result<T> {
    with_entry(function, handle, |entry| match &mut entry.socket {
        Socket::Stream(stream) => action(stream, &entry.label),
        Socket::Listener(_) => Err(invalid_argument(format!(
            "network.{function}: '{}' is a listening socket, not a connection",
            entry.label
        ))),
    })
}

fn host_arg(function: &str, value: &Value) -> Result<String> {
    let host = as_str(value).trim();
    if host.is_empty() || host.contains(['\0', '/', ' ']) {
        return Err(invalid_argument(format!("network.{function}: {host:?} is not a valid host name or address")));
    }
    Ok(host.to_string())
}

fn port_arg(function: &str, value: &Value, allow_zero: bool) -> Result<u16> {
    let port = as_i64(value);
    let least = i64::from(!allow_zero);
    if !(least..=65535).contains(&port) {
        return Err(invalid_argument(format!(
            "network.{function}: the port must be between {least} and 65535, found {port}"
        )));
    }
    Ok(port as u16)
}

fn timeout_arg(function: &str, value: &Value, zero_is_forever: bool) -> Result<Option<Duration>> {
    let seconds = super::as_f64(value);
    if !seconds.is_finite() || !(0.0..=86_400.0).contains(&seconds) || (seconds == 0.0 && !zero_is_forever) {
        let least = if zero_is_forever { "0" } else { "more than 0" };
        return Err(invalid_argument(format!(
            "network.{function}: the timeout must be {least} and at most 86400 seconds, found {seconds}"
        )));
    }
    Ok((seconds > 0.0).then(|| Duration::from_secs_f64(seconds)))
}

fn optional_timeout(function: &str, args: &[Value], index: usize, default: Duration) -> Result<Duration> {
    match args.get(index) {
        None => Ok(default),
        Some(value) => Ok(timeout_arg(function, value, false)?.unwrap_or(default)),
    }
}

fn max_arg(function: &str, args: &[Value]) -> Result<usize> {
    let max = args.get(1).map_or(DEFAULT_RECEIVE, as_i64);
    if !(1..=MAX_RECEIVE).contains(&max) {
        return Err(invalid_argument(format!(
            "network.{function}: max must be between 1 and {MAX_RECEIVE}, found {max}"
        )));
    }
    Ok(max as usize)
}

fn addresses(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    Ok((host, port).to_socket_addrs()?.collect())
}

fn connect(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    let target = format!("{host}:{port}");
    let found = addresses(host, port).map_err(|e| net_error("resolve", host, &e))?;
    let mut last = None;
    for address in found {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some(error),
        }
    }
    Err(match last {
        Some(error) => net_error("connect to", &target, &error),
        None => network_error(format!("cannot connect to '{target}': the name has no addresses")),
    })
}

fn open_stream(stream: TcpStream) -> Result<BufReader<TcpStream>> {
    stream
        .set_read_timeout(Some(STREAM_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(STREAM_TIMEOUT)))
        .map_err(|e| net_error("configure", "the connection", &e))?;
    let _ = stream.set_nodelay(true);
    Ok(BufReader::new(stream))
}

fn resolve(_: Ctx, args: &[Value]) -> Result<Value> {
    let host = host_arg("resolve", &args[0])?;
    let mut seen = Vec::new();
    for address in addresses(&host, 0).map_err(|e| net_error("resolve", &host, &e))? {
        let text = address.ip().to_string();
        if !seen.contains(&text) {
            seen.push(text);
        }
    }
    Ok(string_array(seen))
}

fn port_open(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let host = host_arg("port_open", &args[0])?;
    let port = port_arg("port_open", &args[1], false)?;
    let timeout = optional_timeout("port_open", args, 2, Duration::from_secs(2))?;
    ctx.out.flush()?;
    Ok(Value::Bool(connect(&host, port, timeout).is_ok()))
}

fn tcp_connect(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let host = host_arg("tcp_connect", &args[0])?;
    let port = port_arg("tcp_connect", &args[1], false)?;
    let timeout = optional_timeout("tcp_connect", args, 2, Duration::from_secs(10))?;
    ctx.out.flush()?;
    let stream = connect(&host, port, timeout)?;
    add(Socket::Stream(open_stream(stream)?), format!("{host}:{port}"))
}

fn tcp_listen(_: Ctx, args: &[Value]) -> Result<Value> {
    let host = host_arg("tcp_listen", &args[0])?;
    let port = port_arg("tcp_listen", &args[1], true)?;
    let target = format!("{host}:{port}");
    let found = addresses(&host, port).map_err(|e| net_error("resolve", &host, &e))?;
    let address = found
        .first()
        .ok_or_else(|| network_error(format!("cannot listen on '{target}': the name has no addresses")))?;
    let listener = TcpListener::bind(address).map_err(|e| net_error("listen on", &target, &e))?;
    add(Socket::Listener(listener), target)
}

fn tcp_accept(ctx: Ctx, args: &[Value]) -> Result<Value> {
    ctx.out.flush()?;
    let listener = with_entry("tcp_accept", &args[0], |entry| match &entry.socket {
        Socket::Listener(listener) => listener
            .try_clone()
            .map(|clone| (clone, entry.label.clone()))
            .map_err(|e| net_error("accept on", &entry.label, &e)),
        Socket::Stream(_) => Err(invalid_argument(format!(
            "network.tcp_accept: '{}' is a connection, not a listening socket",
            entry.label
        ))),
    })?;
    let (listener, label) = listener;
    let (stream, peer) = listener.accept().map_err(|e| net_error("accept on", &label, &e))?;
    add(Socket::Stream(open_stream(stream)?), peer.to_string())
}

fn send_data(function: &str, handle: &Value, data: &[u8]) -> Result<Value> {
    with_stream(function, handle, |stream, label| {
        stream
            .get_mut()
            .write_all(data)
            .map_err(|e| net_error("send to", label, &e))?;
        Ok(Value::Int(data.len() as i64))
    })
}

fn send(_: Ctx, args: &[Value]) -> Result<Value> {
    send_data("send", &args[0], as_str(&args[1]).as_bytes())
}

fn send_bytes(_: Ctx, args: &[Value]) -> Result<Value> {
    let bytes = bytes_arg(&args[1], "network.send_bytes")?;
    send_data("send_bytes", &args[0], &bytes)
}

fn not_utf8(label: &str) -> ArgonError {
    ArgonError::new(
        ErrorKind::InvalidConversion,
        format!("network: the data received from '{label}' is not valid UTF-8 text (use receive_bytes)"),
    )
}

fn read_some(stream: &mut BufReader<TcpStream>, label: &str, max: usize) -> Result<Vec<u8>> {
    let mut buffer = vec![0u8; max];
    let read = stream.read(&mut buffer).map_err(|e| net_error("receive from", label, &e))?;
    buffer.truncate(read);
    Ok(buffer)
}

fn receive(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let max = max_arg("receive", args)?;
    ctx.out.flush()?;
    with_stream("receive", &args[0], |stream, label| {
        let mut bytes = read_some(stream, label, max)?;
        loop {
            match std::str::from_utf8(&bytes) {
                Ok(_) => break,
                Err(error) if error.error_len().is_none() && bytes.len() - error.valid_up_to() < 4 => {
                    let more = read_some(stream, label, 1)?;
                    if more.is_empty() {
                        return Err(not_utf8(label));
                    }
                    bytes.extend(more);
                }
                Err(_) => return Err(not_utf8(label)),
            }
        }
        String::from_utf8(bytes).map(text_value).map_err(|_| not_utf8(label))
    })
}

fn receive_bytes(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let max = max_arg("receive_bytes", args)?;
    ctx.out.flush()?;
    with_stream("receive_bytes", &args[0], |stream, label| {
        Ok(bytes_value(&read_some(stream, label, max)?))
    })
}

fn receive_line(ctx: Ctx, args: &[Value]) -> Result<Value> {
    ctx.out.flush()?;
    with_stream("receive_line", &args[0], |stream, label| {
        let mut bytes = Vec::new();
        let read = stream
            .by_ref()
            .take(MAX_BODY)
            .read_until(b'\n', &mut bytes)
            .map_err(|e| net_error("receive from", label, &e))?;
        if read == 0 {
            return Ok(Value::Null);
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        String::from_utf8(bytes).map(text_value).map_err(|_| not_utf8(label))
    })
}

fn set_timeout(_: Ctx, args: &[Value]) -> Result<Value> {
    let timeout = timeout_arg("set_timeout", &args[1], true)?;
    with_stream("set_timeout", &args[0], |stream, label| {
        let socket = stream.get_ref();
        socket
            .set_read_timeout(timeout)
            .and_then(|()| socket.set_write_timeout(timeout))
            .map_err(|e| net_error("set the timeout of", label, &e))?;
        Ok(Value::Null)
    })
}

fn local_port(_: Ctx, args: &[Value]) -> Result<Value> {
    with_entry("local_port", &args[0], |entry| {
        let address = match &entry.socket {
            Socket::Stream(stream) => stream.get_ref().local_addr(),
            Socket::Listener(listener) => listener.local_addr(),
        }
        .map_err(|e| net_error("get the port of", &entry.label, &e))?;
        Ok(Value::Int(i64::from(address.port())))
    })
}

fn peer_address(_: Ctx, args: &[Value]) -> Result<Value> {
    with_stream("peer_address", &args[0], |stream, label| {
        stream
            .get_ref()
            .peer_addr()
            .map(|address| text_value(address.to_string()))
            .map_err(|e| net_error("get the address of", label, &e))
    })
}

fn close(_: Ctx, args: &[Value]) -> Result<Value> {
    let id = as_i64(&args[0]);
    let removed = TABLE.with(|table| table.borrow_mut().entries.remove(&id));
    match removed {
        Some(Entry { socket: Socket::Stream(stream), .. }) => {
            let _ = stream.get_ref().shutdown(Shutdown::Both);
            Ok(Value::Null)
        }
        Some(_) => Ok(Value::Null),
        None => Err(invalid_argument(format!(
            "network.close: {id} is not an open socket handle (was it already closed?)"
        ))),
    }
}

struct Url {
    host: String,
    port: u16,
    authority: String,
    target: String,
}

impl Url {
    fn text(&self) -> String {
        format!("http://{}{}", self.authority, self.target)
    }
}

fn parse_url(function: &str, text: &str) -> Result<Url> {
    let text = text.trim();
    if text.chars().any(char::is_control) {
        return Err(invalid_argument(format!(
            "network.{function}: the URL {text:?} must not contain line breaks or other control characters"
        )));
    }
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
        Some((scheme, _)) if scheme.eq_ignore_ascii_case("https") => {
            return Err(network_error(format!(
                "network.{function}: https URLs are not supported (the network module has no TLS); use an http URL: {text}"
            )))
        }
        Some((scheme, _)) => {
            return Err(invalid_argument(format!("network.{function}: unsupported URL scheme '{scheme}' in {text}")))
        }
        None => {
            return Err(invalid_argument(format!(
                "network.{function}: {text:?} is not a URL (it must start with http://)"
            )))
        }
    };
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, target) = match rest.find(['/', '?']) {
        Some(index) if rest.as_bytes()[index] == b'/' => (&rest[..index], rest[index..].to_string()),
        Some(index) => (&rest[..index], format!("/{}", &rest[index..])),
        None => (rest, "/".to_string()),
    };
    if authority.contains('@') {
        return Err(invalid_argument(format!(
            "network.{function}: user names and passwords in URLs are not supported"
        )));
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner
            .split_once(']')
            .ok_or_else(|| invalid_argument(format!("network.{function}: unclosed '[' in {text}")))?;
        (host.to_string(), after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    let port = match port {
        None | Some("") => 80,
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| invalid_argument(format!("network.{function}: invalid port {port:?} in {text}")))?,
    };
    if host.is_empty() || host.contains(['\0', ' ']) {
        return Err(invalid_argument(format!("network.{function}: the URL {text:?} has no valid host")));
    }
    Ok(Url {
        host,
        port,
        authority: authority.to_string(),
        target,
    })
}

struct Response {
    status: u16,
    reason: String,
    location: Option<String>,
    body: Vec<u8>,
}

fn read_line_limited(stream: &mut BufReader<TcpStream>, label: &str) -> Result<String> {
    let mut line = Vec::new();
    let read = stream
        .by_ref()
        .take(64 * 1024)
        .read_until(b'\n', &mut line)
        .map_err(|e| net_error("receive from", label, &e))?;
    if read == 0 {
        return Err(network_error(format!("cannot receive from '{label}': the connection closed early")));
    }
    Ok(String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string())
}

fn exchange(method: &str, url: &Url, body: Option<(&str, &str)>, timeout: Duration) -> Result<Response> {
    let label = url.authority.clone();
    let stream = connect(&url.host, url.port, timeout)?;
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|()| stream.set_write_timeout(Some(timeout)))
        .map_err(|e| net_error("configure", &label, &e))?;
    let mut stream = BufReader::new(stream);

    let mut request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: argon\r\nAccept: */*\r\nConnection: close\r\n",
        url.target, url.authority
    );
    if let Some((content, content_type)) = body {
        request.push_str(&format!("Content-Type: {content_type}\r\nContent-Length: {}\r\n", content.len()));
    }
    request.push_str("\r\n");
    if let Some((content, _)) = body {
        request.push_str(content);
    }
    stream
        .get_mut()
        .write_all(request.as_bytes())
        .map_err(|e| net_error("send to", &label, &e))?;

    let status_line = read_line_limited(&mut stream, &label)?;
    let mut parts = status_line.splitn(3, ' ');
    let (version, status, reason) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let status: u16 = status
        .parse()
        .ok()
        .filter(|_| version.starts_with("HTTP/"))
        .ok_or_else(|| network_error(format!("'{label}' did not answer with HTTP: {status_line:?}")))?;

    let (mut length, mut chunked, mut location) = (None, false, None);
    loop {
        let line = read_line_limited(&mut stream, &label)?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.parse::<u64>().ok(),
                "transfer-encoding" => chunked = value.to_ascii_lowercase().contains("chunked"),
                "location" => location = Some(value.to_string()),
                _ => {}
            }
        }
    }

    let mut body = Vec::new();
    let has_body = !(status < 200 || status == 204 || status == 304 || method == "HEAD");
    if has_body {
        let too_large = || network_error(format!("the response from '{label}' is larger than {} MiB", MAX_BODY >> 20));
        if chunked {
            loop {
                let size_line = read_line_limited(&mut stream, &label)?;
                let size_text = size_line.split(';').next().unwrap_or("").trim();
                let size = u64::from_str_radix(size_text, 16)
                    .map_err(|_| network_error(format!("'{label}' sent an invalid chunk size {size_text:?}")))?;
                if size == 0 {
                    while !read_line_limited(&mut stream, &label)?.is_empty() {}
                    break;
                }
                if body.len() as u64 + size > MAX_BODY {
                    return Err(too_large());
                }
                (&mut stream)
                    .take(size)
                    .read_to_end(&mut body)
                    .map_err(|e| net_error("receive from", &label, &e))?;
                read_line_limited(&mut stream, &label)?;
            }
        } else {
            let limit = length.unwrap_or(MAX_BODY + 1);
            (&mut stream)
                .take(limit.min(MAX_BODY + 1))
                .read_to_end(&mut body)
                .map_err(|e| net_error("receive from", &label, &e))?;
            if body.len() as u64 > MAX_BODY {
                return Err(too_large());
            }
            if let Some(expected) = length {
                if (body.len() as u64) < expected {
                    return Err(network_error(format!(
                        "the response from '{label}' ended after {} of {expected} bytes",
                        body.len()
                    )));
                }
            }
        }
    }
    Ok(Response {
        status,
        reason: reason.to_string(),
        location,
        body,
    })
}

fn request(
    ctx: Ctx,
    function: &str,
    method: &str,
    url_text: &str,
    body: Option<(&str, &str)>,
    timeout: Duration,
) -> Result<Value> {
    ctx.out.flush()?;
    let mut url = parse_url(function, url_text)?;
    let mut method = method;
    let mut body = body;
    for _ in 0..=MAX_REDIRECTS {
        let response = exchange(method, &url, body, timeout)?;
        let redirect = matches!(response.status, 301 | 302 | 303 | 307 | 308)
            .then_some(response.location.as_deref())
            .flatten();
        if let Some(location) = redirect {
            let next = if location.starts_with('/') {
                format!("http://{}{location}", url.authority)
            } else {
                location.to_string()
            };
            url = parse_url(function, &next)
                .map_err(|e| network_error(format!("{} (while following a redirect)", e.message)))?;
            if matches!(response.status, 301 | 302 | 303) {
                method = "GET";
                body = None;
            }
            continue;
        }
        if response.status >= 400 {
            return Err(network_error(format!(
                "HTTP {} {}: {method} {}",
                response.status,
                response.reason,
                url.text()
            )));
        }
        return String::from_utf8(response.body).map(text_value).map_err(|_| {
            ArgonError::new(
                ErrorKind::InvalidConversion,
                format!("network.{function}: the response from '{}' is not valid UTF-8 text", url.authority),
            )
        });
    }
    Err(network_error(format!(
        "network.{function}: more than {MAX_REDIRECTS} redirects, the last one to {}",
        url.text()
    )))
}

fn http_get(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let timeout = optional_timeout("http_get", args, 1, Duration::from_secs(15))?;
    request(ctx, "http_get", "GET", as_str(&args[0]), None, timeout)
}

fn http_post(ctx: Ctx, args: &[Value]) -> Result<Value> {
    let content_type = args.get(2).map_or("text/plain; charset=utf-8", as_str);
    if content_type.contains(['\r', '\n']) {
        return Err(invalid_argument("network.http_post: the content type must not contain a line break"));
    }
    request(
        ctx,
        "http_post",
        "POST",
        as_str(&args[0]),
        Some((as_str(&args[1]), content_type)),
        Duration::from_secs(15),
    )
}
