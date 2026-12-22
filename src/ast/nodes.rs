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

use crate::errors::Position;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseType {
    Int,
    Float,
    String,
    Bool,
    LongInt,
    LongFloat,
    Decimal,
    LongDecimal,
}

impl BaseType {
    pub fn to_type(self) -> Type {
        match self {
            BaseType::Int => Type::Int,
            BaseType::Float => Type::Float,
            BaseType::String => Type::String,
            BaseType::Bool => Type::Bool,
            BaseType::LongInt => Type::LongInt,
            BaseType::LongFloat => Type::LongFloat,
            BaseType::Decimal => Type::Decimal,
            BaseType::LongDecimal => Type::LongDecimal,
        }
    }

    pub fn from_type(ty: Type) -> Option<BaseType> {
        match ty {
            Type::Int => Some(BaseType::Int),
            Type::Float => Some(BaseType::Float),
            Type::String => Some(BaseType::String),
            Type::Bool => Some(BaseType::Bool),
            Type::LongInt => Some(BaseType::LongInt),
            Type::LongFloat => Some(BaseType::LongFloat),
            Type::Decimal => Some(BaseType::Decimal),
            Type::LongDecimal => Some(BaseType::LongDecimal),
            _ => None,
        }
    }

    pub fn from_index(index: u32) -> Option<BaseType> {
        [
            BaseType::Int,
            BaseType::Float,
            BaseType::String,
            BaseType::Bool,
            BaseType::LongInt,
            BaseType::LongFloat,
            BaseType::Decimal,
            BaseType::LongDecimal,
        ]
        .get(index as usize)
        .copied()
    }

    pub fn index(self) -> u32 {
        match self {
            BaseType::Int => 0,
            BaseType::Float => 1,
            BaseType::String => 2,
            BaseType::Bool => 3,
            BaseType::LongInt => 4,
            BaseType::LongFloat => 5,
            BaseType::Decimal => 6,
            BaseType::LongDecimal => 7,
        }
    }
}

pub const MAP_TYPE_NAME: &str = "Map";

pub const GENERIC_ARRAY_NAME: &str = "#array";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
    String,
    Bool,
    Any,
    Null,
    Nullable(BaseType),
    Array,
    ArrayOf(BaseType),
    Function,
    Task,
    Error,
    LongInt,
    LongFloat,
    Decimal,
    LongDecimal,
    Param(u8),
    Named(u32),
}

impl Type {
    pub const ERASED: Type = Type::Param(u8::MAX);

    pub fn map_of(key: Type, value: Type) -> Type {
        super::generic_types::intern(MAP_TYPE_NAME, &[key, value])
    }

    pub fn map_parts(self) -> Option<(Type, Type)> {
        let Type::Named(index) = self else {
            return None;
        };
        let entry = super::generic_types::lookup(index)?;
        match entry.args.as_slice() {
            [key, value] if entry.name == MAP_TYPE_NAME => Some((*key, *value)),
            _ => None,
        }
    }

    pub fn is_map(self) -> bool {
        self.map_parts().is_some()
    }

    pub fn generic_array_of(element: Type) -> Type {
        super::generic_types::intern(GENERIC_ARRAY_NAME, &[element])
    }

    pub fn generic_array_element(self) -> Option<Type> {
        let Type::Named(index) = self else {
            return None;
        };
        let entry = super::generic_types::lookup(index)?;
        match entry.args.as_slice() {
            [element] if entry.name == GENERIC_ARRAY_NAME => Some(*element),
            _ => None,
        }
    }

    pub fn array_of_element(element: Type) -> Type {
        match element {
            Type::Int => Type::ArrayOf(BaseType::Int),
            Type::Float => Type::ArrayOf(BaseType::Float),
            Type::String => Type::ArrayOf(BaseType::String),
            Type::Bool => Type::ArrayOf(BaseType::Bool),
            _ => Type::Array,
        }
    }

    pub fn runtime_form(self) -> Type {
        if let Some((key, value)) = self.map_parts() {
            return Type::map_of(key.runtime_form(), value.runtime_form());
        }
        match self {
            Type::Param(_) => Type::Any,
            Type::Named(index) => match super::generic_types::lookup(index) {
                Some(entry) => super::generic_types::intern(&entry.name, &[]),
                None => Type::Any,
            },
            other => other,
        }
    }

    pub fn from_name(name: &str) -> Option<Type> {
        match name {
            "Int" => Some(Type::Int),
            "Float" | "Double" | "DOUBLE" => Some(Type::Float),
            "LongInt" | "LONGINT" => Some(Type::LongInt),
            "LongFloat" | "LONGFLOAT" | "LongDouble" | "LONGDOUBLE" => Some(Type::LongFloat),
            "Decimal" | "DECIMAL" => Some(Type::Decimal),
            "LongDecimal" | "LONGDECIMAL" => Some(Type::LongDecimal),
            "String" => Some(Type::String),
            "Bool" => Some(Type::Bool),
            "Any" => Some(Type::Any),
            "Fn" => Some(Type::Function),
            "Task" => Some(Type::Task),
            "Error" => Some(Type::Error),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Type::Int => "Int",
            Type::Float => "Float",
            Type::String => "String",
            Type::Bool => "Bool",
            Type::Any => "Any",
            Type::Null => "Null",
            Type::Nullable(BaseType::Int) => "Int?",
            Type::Nullable(BaseType::Float) => "Float?",
            Type::Nullable(BaseType::String) => "String?",
            Type::Nullable(BaseType::Bool) => "Bool?",
            Type::Nullable(BaseType::LongInt) => "LongInt?",
            Type::Nullable(BaseType::LongFloat) => "LongFloat?",
            Type::Nullable(BaseType::Decimal) => "Decimal?",
            Type::Nullable(BaseType::LongDecimal) => "LongDecimal?",
            Type::Array => "Any[]",
            Type::ArrayOf(BaseType::Int) => "Int[]",
            Type::ArrayOf(BaseType::Float) => "Float[]",
            Type::ArrayOf(BaseType::String) => "String[]",
            Type::ArrayOf(BaseType::Bool) => "Bool[]",
            Type::ArrayOf(BaseType::LongInt) => "LongInt[]",
            Type::ArrayOf(BaseType::LongFloat) => "LongFloat[]",
            Type::ArrayOf(BaseType::Decimal) => "Decimal[]",
            Type::ArrayOf(BaseType::LongDecimal) => "LongDecimal[]",
            Type::Function => "Fn",
            Type::Task => "Task",
            Type::Error => "Error",
            Type::LongInt => "LongInt",
            Type::LongFloat => "LongFloat",
            Type::Decimal => "Decimal",
            Type::LongDecimal => "LongDecimal",
            Type::Param(_) => "T",
            Type::Named(_) => "struct or enum",
        }
    }

    fn base(self) -> Option<BaseType> {
        BaseType::from_type(self)
    }

    pub fn make_nullable(self) -> Option<Type> {
        self.base().map(Type::Nullable)
    }

    pub fn is_array(self) -> bool {
        matches!(self, Type::Array | Type::ArrayOf(_))
    }

    pub fn element_type(self) -> Option<Type> {
        match self {
            Type::Array => Some(Type::Any),
            Type::ArrayOf(base) => Some(base.to_type()),
            _ => None,
        }
    }

    pub fn strip_nullable(self) -> Type {
        match self {
            Type::Nullable(base) => base.to_type(),
            other => other,
        }
    }

    pub fn tag(self) -> u32 {
        match self {
            Type::Int => 0,
            Type::Float => 1,
            Type::String => 2,
            Type::Bool => 3,
            Type::Any => 4,
            Type::Null => 5,
            Type::Nullable(base) => match base.index() {
                index @ 0..=3 => 6 + index,
                index => 18 + index,
            },
            Type::Array => 10,
            Type::ArrayOf(base) => match base.index() {
                index @ 0..=3 => 11 + index,
                index => 22 + index,
            },
            Type::Function => 15,
            Type::Error => 16,
            Type::Task => 17,
            Type::LongInt => 18,
            Type::LongFloat => 19,
            Type::Decimal => 20,
            Type::LongDecimal => 21,
            Type::Param(_) | Type::Named(_) => 4,
        }
    }

    pub fn from_tag(tag: u32) -> Option<Type> {
        match tag {
            0 => Some(Type::Int),
            1 => Some(Type::Float),
            2 => Some(Type::String),
            3 => Some(Type::Bool),
            4 => Some(Type::Any),
            5 => Some(Type::Null),
            6 => Some(Type::Nullable(BaseType::Int)),
            7 => Some(Type::Nullable(BaseType::Float)),
            8 => Some(Type::Nullable(BaseType::String)),
            9 => Some(Type::Nullable(BaseType::Bool)),
            10 => Some(Type::Array),
            11 => Some(Type::ArrayOf(BaseType::Int)),
            12 => Some(Type::ArrayOf(BaseType::Float)),
            13 => Some(Type::ArrayOf(BaseType::String)),
            14 => Some(Type::ArrayOf(BaseType::Bool)),
            15 => Some(Type::Function),
            16 => Some(Type::Error),
            17 => Some(Type::Task),
            18 => Some(Type::LongInt),
            19 => Some(Type::LongFloat),
            20 => Some(Type::Decimal),
            21 => Some(Type::LongDecimal),
            22..=25 => BaseType::from_index(tag - 18).map(Type::Nullable),
            26..=29 => BaseType::from_index(tag - 22).map(Type::ArrayOf),
            _ => None,
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(self, Type::Int | Type::Float)
    }

    pub fn is_long_number(self) -> bool {
        matches!(self, Type::LongInt | Type::LongFloat | Type::Decimal | Type::LongDecimal)
    }

    pub fn is_any_number(self) -> bool {
        self.is_numeric() || self.is_long_number()
    }

    pub fn erased(self) -> Type {
        match self {
            Type::Param(_) | Type::Named(_) => Type::Any,
            other => other,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(element) = self.generic_array_element() {
            return write!(f, "{element}[]");
        }
        match self {
            Type::Named(index) => match super::generic_types::lookup(*index) {
                Some(entry) => {
                    f.write_str(crate::errors::short_name(&entry.name))?;
                    if !entry.args.is_empty() {
                        f.write_str(" of ")?;
                        for (position, arg) in entry.args.iter().enumerate() {
                            if position > 0 {
                                f.write_str(", ")?;
                            }
                            write!(f, "{arg}")?;
                        }
                    }
                    Ok(())
                }
                None => f.write_str("struct or enum"),
            },
            Type::Param(u8::MAX) => f.write_str("Any"),
            Type::Param(index) => write!(f, "generic parameter {index}"),
            other => f.write_str(other.name()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Num(crate::numeric::NumKind, String),
    Str(String),
    Bool(bool),
    Null,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Negate,
    Not,
}

impl UnaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            UnaryOp::Negate => "-",
            UnaryOp::Not => "!",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    And,
    Or,
    Coalesce,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Mod => "%",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Greater => ">",
            BinaryOp::Less => "<",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::LessEqual => "<=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
            BinaryOp::Coalesce => "??",
        }
    }

    pub fn is_arithmetic(self) -> bool {
        matches!(
            self,
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod
        )
    }

    pub fn is_equality(self) -> bool {
        matches!(self, BinaryOp::Equal | BinaryOp::NotEqual)
    }

    pub fn is_ordering(self) -> bool {
        matches!(
            self,
            BinaryOp::Greater | BinaryOp::Less | BinaryOp::GreaterEqual | BinaryOp::LessEqual
        )
    }

    pub fn is_logical(self) -> bool {
        matches!(self, BinaryOp::And | BinaryOp::Or)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    If {
        condition: Box<Expr>,
        then_value: Box<Expr>,
        else_value: Box<Expr>,
        pos: Position,
    },
    SafeAccess {
        target: Box<Expr>,
        name: String,
        args: Option<Vec<Expr>>,
        pos: Position,
    },
    Literal {
        value: Literal,
        pos: Position,
    },
    Variable {
        name: String,
        pos: Position,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        pos: Position,
    },
    Function {
        decl: Box<FunctionDecl>,
    },
    Input {
        target: Option<String>,
        pos: Position,
    },
    Array {
        elements: Vec<Expr>,
        pos: Position,
    },
    Map {
        entries: Vec<MapEntry>,
        explicit: Option<Type>,
        pos: Position,
    },
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
        pos: Position,
    },
    Method {
        target: Box<Expr>,
        name: String,
        args: Vec<Expr>,
        pos: Position,
    },
    Property {
        target: Box<Expr>,
        name: String,
        pos: Position,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
        pos: Position,
    },
    Await {
        operand: Box<Expr>,
        pos: Position,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
        pos: Position,
    },
    Switch { node: Box<SwitchNode> },
    GenericCall {
        name: String,
        type_args: Vec<Type>,
        args: Vec<Expr>,
        name_pos: Position,
        pos: Position,
    },
    GenericVariant {
        name: String,
        type_args: Vec<Type>,
        variant: String,
        args: Option<Vec<Expr>>,
        name_pos: Position,
        pos: Position,
    },
}

impl Expr {
    pub fn position(&self) -> Position {
        match self {
            Expr::Function { decl } => decl.pos,
            Expr::Switch { node } => node.pos,
            Expr::GenericCall { pos, .. } | Expr::GenericVariant { pos, .. } => *pos,
            Expr::Call { pos, .. }
            | Expr::Literal { pos, .. }
            | Expr::Variable { pos, .. }
            | Expr::Input { pos, .. }
            | Expr::Array { pos, .. }
            | Expr::Map { pos, .. }
            | Expr::Index { pos, .. }
            | Expr::Method { pos, .. }
            | Expr::Property { pos, .. }
            | Expr::Unary { pos, .. }
            | Expr::Await { pos, .. }
            | Expr::If { pos, .. }
            | Expr::SafeAccess { pos, .. }
            | Expr::Binary { pos, .. } => *pos,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapEntry {
    pub key: Expr,
    pub value: Expr,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        ty: Option<Type>,
        init: Option<Expr>,
        pos: Position,
    },
    Assign {
        name: String,
        value: Expr,
        pos: Position,
    },
    Out {
        args: Vec<Expr>,
        pos: Position,
    },
    Outln {
        args: Vec<Expr>,
        pos: Position,
    },
    Input {
        target: Option<String>,
        pos: Position,
    },
    IndexAssign {
        target: Expr,
        index: Expr,
        value: Expr,
        pos: Position,
    },
    Function(Box<FunctionDecl>),
    Return {
        value: Option<Expr>,
        pos: Position,
    },
    Expr {
        expr: Expr,
        pos: Position,
    },
    If {
        condition: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
        pos: Position,
    },
    While {
        condition: Expr,
        body: Vec<Stmt>,
        pos: Position,
    },
    Contain { node: Box<ContainNode> },
    Raise {
        error_type: Option<(String, Position)>,
        message: Expr,
        code: Option<Expr>,
        pos: Position,
    },
    Struct(Box<StructDecl>),
    Enum(Box<EnumDecl>),
    Defer { body: Vec<Stmt>, pos: Position },
    Block { body: Vec<Stmt>, pos: Position },
    FieldAssign {
        target: Expr,
        name: String,
        value: Expr,
        pos: Position,
    },
    Switch { node: Box<SwitchNode> },
    For {
        var: String,
        index_var: Option<String>,
        kind: ForKind,
        body: Vec<Stmt>,
        pos: Position,
    },
    Break {
        pos: Position,
    },
    Continue {
        pos: Position,
    },
    Import(Box<ImportDecl>),
    Export(Box<ExportDecl>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModulePath {
    pub segments: Vec<String>,
    pub pos: Position,
}

impl ModulePath {
    pub fn dotted(&self) -> String {
        self.segments.join(".")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportItem {
    pub name: String,
    pub alias: Option<String>,
    pub pos: Position,
}

impl ImportItem {
    pub fn bound_name(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    Module { alias: Option<(String, Position)> },
    Names(Vec<ImportItem>),
    Wildcard { pos: Position },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    pub path: ModulePath,
    pub kind: ImportKind,
    pub pos: Position,
    pub builtin: Option<Position>,
    /// `lazy import`: the module's code runs when it is first used.
    pub lazy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExportKind {
    Declaration(Box<Stmt>),
    Names(Vec<(String, Position)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportDecl {
    pub kind: ExportKind,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ForKind {
    Range {
        start: Expr,
        end: Expr,
        inclusive: bool,
        step: Option<Expr>,
    },
    Each { iterable: Expr },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Option<Type>,
    pub default: Option<Literal>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDecl {
    pub name: Option<String>,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub body: Vec<Stmt>,
    pub pos: Position,
    pub is_async: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Program {
    pub statements: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitchNode {
    pub subject: Expr,
    pub arms: Vec<SwitchArm>,
    pub default: Option<DefaultArm>,
    pub is_expression: bool,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitchArm {
    pub pattern: CasePattern,
    pub binding: Option<(String, Position)>,
    pub guard: Option<Expr>,
    pub body: SwitchBody,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DefaultArm {
    pub body: SwitchBody,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CasePattern {
    Alternatives(Vec<Pattern>),
    Components(Vec<ComponentPattern>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Value(Expr),
    Range { start: Expr, end: Expr, inclusive: bool },
    Variant {
        enum_name: String,
        variant: String,
        bindings: Vec<(String, Position)>,
        pos: Position,
    },
    Type { ty: Type, pos: Position },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentPattern {
    pub name: String,
    pub binding: Option<String>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SwitchBody {
    Stmt(Box<Stmt>),
    Block(Vec<Stmt>),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContainNode {
    pub propagate: bool,
    pub binding: Option<(String, Position)>,
    pub body: Vec<Stmt>,
    pub handlers: Vec<RecoverClause>,
    pub ensure: Option<Vec<Stmt>>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecoverClause {
    pub error_type: Option<String>,
    pub binding: Option<(String, Position)>,
    pub body: Vec<Stmt>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    pub name: String,
    pub constraint: Option<String>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: Type,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariantDecl {
    pub name: String,
    pub payload: Vec<Type>,
    pub pos: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<VariantDecl>,
    pub pos: Position,
}
