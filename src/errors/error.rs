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

use std::fmt;

#[derive(Debug, Clone, Copy, Default)]
pub struct Position {
    pub line: usize,
    pub column: usize,
    pub file: u32,
}

impl PartialEq for Position {
    fn eq(&self, other: &Self) -> bool {
        self.line == other.line && self.column == other.column
    }
}

impl Eq for Position {}

impl Position {
    pub const UNKNOWN: Position = Position {
        line: 0,
        column: 0,
        file: 0,
    };

    pub fn new(line: usize, column: usize) -> Self {
        Position {
            line,
            column,
            file: 0,
        }
    }

    pub fn in_file(mut self, file: u32) -> Self {
        self.file = file;
        self
    }

    pub fn key(&self) -> (u32, usize, usize) {
        (self.file, self.line, self.column)
    }

    pub fn is_known(&self) -> bool {
        self.line > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    InvalidToken,
    UnexpectedSyntax,
    MissingExpression,
    UndefinedVariable,
    DuplicateDeclaration,
    TypeMismatch,
    DivisionByZero,
    InvalidOperation,
    IntegerOverflow,
    InvalidBytecode,
    StackUnderflow,
    IndexOutOfBounds,
    InvalidIndex,
    InvalidArgument,
    InvalidCall,
    UndefinedFunction,
    StackOverflow,
    EndOfInput,
    Io,
    InvalidConversion,
    InvalidRange,
    InvalidSwitch,
    Raised,
    InvalidErrorHandling,
    InvalidGeneric,
    ModuleNotFound,
    InvalidModulePath,
    AmbiguousModule,
    MissingExport,
    PrivateImport,
    DuplicateImport,
    DuplicateExport,
    UndefinedExport,
    InvalidExport,
    AmbiguousImport,
    InvalidImport,
    CircularDependency,
    ModuleInit,
    MissingKey,
    InvalidMapping,
    FileNotFound,
    PermissionDenied,
    FileError,
    NetworkError,
    InvalidAwait,
    Cancelled,
    TaskError,
}

pub const ERROR_TYPES: [&str; 14] = [
    "ArithmeticError",
    "TypeError",
    "ValueError",
    "IndexError",
    "CallError",
    "InputError",
    "RuntimeError",
    "NullError",
    "ReferenceError",
    "NetworkError",
    "PermissionError",
    "FileError",
    "MemoryError",
    "TaskError",
];

fn screaming_snake(name: &str) -> String {
    let mut code = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_uppercase() && index > 0 {
            code.push('_');
        }
        code.push(c.to_ascii_uppercase());
    }
    code
}

impl ErrorKind {
    pub fn is_catchable(self) -> bool {
        !matches!(
            self,
            ErrorKind::InvalidBytecode
                | ErrorKind::Cancelled
                | ErrorKind::InvalidAwait
                | ErrorKind::StackUnderflow
                | ErrorKind::Io
                | ErrorKind::InvalidErrorHandling
                | ErrorKind::ModuleNotFound
                | ErrorKind::InvalidModulePath
                | ErrorKind::AmbiguousModule
                | ErrorKind::MissingExport
                | ErrorKind::PrivateImport
                | ErrorKind::DuplicateImport
                | ErrorKind::DuplicateExport
                | ErrorKind::UndefinedExport
                | ErrorKind::InvalidExport
                | ErrorKind::AmbiguousImport
                | ErrorKind::InvalidImport
                | ErrorKind::CircularDependency
                | ErrorKind::ModuleInit
        )
    }

    pub fn type_and_code(self) -> (&'static str, &'static str) {
        match self {
            ErrorKind::DivisionByZero => ("ArithmeticError", "DIVISION_BY_ZERO"),
            ErrorKind::IntegerOverflow => ("ArithmeticError", "INTEGER_OVERFLOW"),
            ErrorKind::TypeMismatch => ("TypeError", "TYPE_MISMATCH"),
            ErrorKind::InvalidOperation => ("TypeError", "INVALID_OPERATION"),
            ErrorKind::InvalidConversion => ("ValueError", "INVALID_CONVERSION"),
            ErrorKind::InvalidArgument => ("ValueError", "INVALID_ARGUMENT"),
            ErrorKind::InvalidRange => ("ValueError", "INVALID_RANGE"),
            ErrorKind::IndexOutOfBounds => ("IndexError", "INDEX_OUT_OF_BOUNDS"),
            ErrorKind::InvalidIndex => ("IndexError", "INVALID_INDEX"),
            ErrorKind::InvalidCall => ("CallError", "INVALID_CALL"),
            ErrorKind::EndOfInput => ("InputError", "END_OF_INPUT"),
            ErrorKind::StackOverflow => ("RuntimeError", "STACK_OVERFLOW"),
            ErrorKind::Raised => ("RuntimeError", "RAISED"),
            ErrorKind::MissingKey => ("IndexError", "MISSING_KEY"),
            ErrorKind::InvalidMapping => ("TypeError", "INVALID_MAPPING"),
            ErrorKind::FileNotFound => ("FileError", "FILE_NOT_FOUND"),
            ErrorKind::PermissionDenied => ("PermissionError", "PERMISSION_DENIED"),
            ErrorKind::FileError => ("FileError", "FILE_ERROR"),
            ErrorKind::NetworkError => ("NetworkError", "NETWORK_ERROR"),
            ErrorKind::TaskError => ("TaskError", "TASK_ERROR"),
            ErrorKind::Cancelled => ("CancelledError", "CANCELLED"),
            ErrorKind::InvalidAwait => ("SyntaxError", "INVALID_AWAIT"),
            _ => ("RuntimeError", "RUNTIME_ERROR"),
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            ErrorKind::InvalidToken => "Lexical",
            ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression => "Syntax",
            ErrorKind::UndefinedVariable
            | ErrorKind::UndefinedFunction
            | ErrorKind::DuplicateDeclaration => "Name",
            ErrorKind::InvalidCall => "Function",
            ErrorKind::TypeMismatch | ErrorKind::InvalidConversion => "Type",
            ErrorKind::InvalidSwitch => "Switch",
            ErrorKind::Raised => "Runtime",
            ErrorKind::InvalidErrorHandling => "ErrorHandling",
            ErrorKind::InvalidGeneric => "GenericType",
            ErrorKind::ModuleNotFound
            | ErrorKind::InvalidModulePath
            | ErrorKind::AmbiguousModule
            | ErrorKind::MissingExport
            | ErrorKind::PrivateImport
            | ErrorKind::DuplicateImport
            | ErrorKind::DuplicateExport
            | ErrorKind::UndefinedExport
            | ErrorKind::InvalidExport
            | ErrorKind::AmbiguousImport
            | ErrorKind::InvalidImport
            | ErrorKind::CircularDependency
            | ErrorKind::ModuleInit => "Module",
            ErrorKind::DivisionByZero
            | ErrorKind::InvalidOperation
            | ErrorKind::IntegerOverflow => "Arithmetic",
            ErrorKind::InvalidBytecode => "Bytecode",
            ErrorKind::StackUnderflow | ErrorKind::StackOverflow | ErrorKind::InvalidRange => {
                "Runtime"
            }
            ErrorKind::IndexOutOfBounds | ErrorKind::InvalidIndex => "Array",
            ErrorKind::InvalidArgument => "Value",
            ErrorKind::EndOfInput | ErrorKind::Io => "IO",
            ErrorKind::FileNotFound | ErrorKind::PermissionDenied | ErrorKind::FileError => "File",
            ErrorKind::NetworkError => "Network",
            ErrorKind::TaskError | ErrorKind::Cancelled | ErrorKind::InvalidAwait => "Task",
            ErrorKind::MissingKey | ErrorKind::InvalidMapping => "Map",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArgonError {
    pub kind: ErrorKind,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub raised: Option<(String, String)>,
    pub trace: Vec<String>,
    pub cleanup: Option<Box<ArgonError>>,
    pub file: Option<u32>,
    pub help: Option<String>,
}

impl PartialEq for ArgonError {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.message == other.message
            && self.line == other.line
            && self.column == other.column
            && self.raised == other.raised
            && self.cleanup == other.cleanup
    }
}

pub type Result<T> = std::result::Result<T, ArgonError>;

pub fn describe_function(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("function '{}'", short_name(name)),
        None => "anonymous function".to_string(),
    }
}

impl ArgonError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        ArgonError {
            kind,
            message: message.into(),
            line: None,
            column: None,
            raised: None,
            trace: Vec::new(),
            cleanup: None,
            file: None,
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn raised(error_type: Option<(&str, String)>, message: impl Into<String>) -> Self {
        let mut error = ArgonError::new(ErrorKind::Raised, message);
        error.raised = error_type.map(|(name, code)| (name.to_string(), code));
        error
    }

    pub fn type_name(&self) -> String {
        match &self.raised {
            Some((name, _)) => name.clone(),
            None => self.kind.type_and_code().0.to_string(),
        }
    }

    pub fn code(&self) -> String {
        match &self.raised {
            Some((_, code)) => code.clone(),
            None => self.kind.type_and_code().1.to_string(),
        }
    }

    pub fn default_code(type_name: &str) -> String {
        screaming_snake(type_name)
    }

    pub fn with_cleanup(mut self, cleanup: ArgonError) -> Self {
        if self.cleanup.is_none() {
            self.cleanup = Some(Box::new(cleanup));
        }
        self
    }

    pub fn location(&self) -> String {
        match (self.line, self.column) {
            (Some(line), Some(column)) => format!("line {line}, column {column}"),
            (Some(line), None) => format!("line {line}"),
            _ => "unknown location".to_string(),
        }
    }

    pub fn at(mut self, pos: Position) -> Self {
        if self.line.is_none() && pos.is_known() {
            self.line = Some(pos.line);
            self.column = Some(pos.column);
            self.file = (pos.file != 0).then_some(pos.file);
        }
        self
    }

    pub fn category(&self) -> &'static str {
        self.kind.category()
    }

    pub fn invalid_operands(op: &str, left: impl fmt::Display, right: impl fmt::Display) -> Self {
        ArgonError::new(
            ErrorKind::InvalidOperation,
            format!("cannot apply '{op}' to {left} and {right}"),
        )
    }

    pub fn wrong_argument_count(name: Option<&str>, required: usize, max: usize, found: usize) -> Self {
        let expected = if required == max {
            format!("{max} argument{}", if max == 1 { "" } else { "s" })
        } else {
            format!("{required} to {max} arguments")
        };
        ArgonError::new(
            ErrorKind::InvalidCall,
            format!("{} expects {expected}, found {found}", describe_function(name)),
        )
    }

    pub fn argument_type(
        name: Option<&str>,
        index: usize,
        param: &str,
        expected: impl fmt::Display,
        found: impl fmt::Display,
    ) -> Self {
        ArgonError::new(
            ErrorKind::TypeMismatch,
            format!(
                "argument {index} ('{param}') of {} must be {expected}, found {found}",
                describe_function(name)
            ),
        )
    }

    pub fn invalid_operand(op: &str, operand: impl fmt::Display) -> Self {
        ArgonError::new(
            ErrorKind::InvalidOperation,
            format!("cannot apply unary '{op}' to {operand}"),
        )
    }
}

pub fn trace_line(name: &str, line: Option<usize>, column: Option<usize>) -> String {
    let name = short_name(name);
    match (line, column) {
        (Some(line), Some(column)) => format!("{name} (line {line}, column {column})"),
        (Some(line), None) => format!("{name} (line {line})"),
        _ => format!("{name} (unknown location)"),
    }
}

impl fmt::Display for ArgonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error: {}", self.category(), self.message)?;
        match (self.line, self.column) {
            (Some(line), Some(column)) => write!(f, " (line {line}, column {column})"),
            (Some(line), None) => write!(f, " (line {line})"),
            _ => Ok(()),
        }?;
        if let Some(cleanup) = &self.cleanup {
            write!(f, "; the cleanup in 'ensure' also failed: {}", cleanup.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ArgonError {}

impl From<std::io::Error> for ArgonError {
    fn from(err: std::io::Error) -> Self {
        ArgonError::new(ErrorKind::Io, err.to_string())
    }
}

pub const MODULE_SEPARATOR: &str = "::";

pub fn short_name(name: &str) -> &str {
    match name.rfind(MODULE_SEPARATOR) {
        Some(index) => &name[index + MODULE_SEPARATOR.len()..],
        None => name,
    }
}

struct SourceFile {
    path: String,
    text: std::sync::Arc<str>,
}

fn registry() -> &'static std::sync::Mutex<Vec<SourceFile>> {
    static FILES: std::sync::OnceLock<std::sync::Mutex<Vec<SourceFile>>> = std::sync::OnceLock::new();
    FILES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn register_source(path: &str, text: &str) -> u32 {
    let mut files = registry().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    files.push(SourceFile {
        path: path.to_string(),
        text: std::sync::Arc::from(text),
    });
    files.len() as u32
}

pub fn source_file(id: u32) -> Option<(String, std::sync::Arc<str>)> {
    let files = registry().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let file = files.get((id as usize).checked_sub(1)?)?;
    Some((file.path.clone(), file.text.clone()))
}
