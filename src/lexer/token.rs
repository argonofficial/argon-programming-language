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

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Int(i64),
    Float(f64),
    Num(crate::numeric::NumKind, String),
    Str(String),
    Ident(String),

    InterpBegin,
    InterpText(String),
    InterpExprStart,
    InterpExprEnd,
    InterpEnd,
    QuestionDot,
    QuestionQuestion,

    Let,
    If,
    Else,
    While,
    Break,
    Continue,
    True,
    False,
    Outln,
    Out,
    In,
    Null,
    Fn,
    Return,
    For,
    Switch,
    Contain,
    Raise,
    Defer,
    Struct,
    Enum,

    Plus,
    Minus,
    Star,
    Slash,
    Percent,

    EqEq,
    BangEq,
    Greater,
    Less,
    GreaterEq,
    LessEq,

    AndAnd,
    OrOr,
    Bang,

    Assign,
    FatArrow,
    Pipe,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    PlusPlus,
    MinusMinus,
    Colon,
    Question,
    Arrow,
    Dot,
    DotDot,
    DotDotLess,
    LBracket,
    RBracket,
    Comma,
    BuiltinDirective,
    LParen,
    RParen,
    LBrace,
    RBrace,

    Eof,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenKind::Int(n) => write!(f, "integer '{n}'"),
            TokenKind::Float(n) => write!(f, "float '{n:?}'"),
            TokenKind::Num(kind, text) => write!(f, "{} '{text}{}'", kind.name(), kind.suffix()),
            TokenKind::Str(s) => write!(f, "string \"{s}\""),
            TokenKind::Ident(s) => write!(f, "identifier '{s}'"),
            TokenKind::InterpBegin => f.write_str("an interpolated string"),
            TokenKind::InterpText(s) => write!(f, "string text \"{s}\""),
            TokenKind::InterpExprStart => f.write_str("'{' of an interpolation"),
            TokenKind::InterpExprEnd => f.write_str("'}' of an interpolation"),
            TokenKind::InterpEnd => f.write_str("the end of an interpolated string"),
            TokenKind::QuestionDot => f.write_str("'?.'"),
            TokenKind::QuestionQuestion => f.write_str("'??'"),
            TokenKind::Let => f.write_str("'let'"),
            TokenKind::If => f.write_str("'if'"),
            TokenKind::Else => f.write_str("'else'"),
            TokenKind::While => f.write_str("'while'"),
            TokenKind::Break => f.write_str("'break'"),
            TokenKind::Continue => f.write_str("'continue'"),
            TokenKind::True => f.write_str("'true'"),
            TokenKind::False => f.write_str("'false'"),
            TokenKind::Outln => f.write_str("'outln'"),
            TokenKind::Out => f.write_str("'out'"),
            TokenKind::In => f.write_str("'in'"),
            TokenKind::Null => f.write_str("'null'"),
            TokenKind::Fn => f.write_str("'fn'"),
            TokenKind::Return => f.write_str("'return'"),
            TokenKind::For => f.write_str("'for'"),
            TokenKind::Switch => f.write_str("'switch'"),
            TokenKind::Contain => f.write_str("'contain'"),
            TokenKind::Raise => f.write_str("'raise'"),
            TokenKind::Defer => f.write_str("'defer'"),
            TokenKind::Struct => f.write_str("'struct'"),
            TokenKind::Enum => f.write_str("'enum'"),
            TokenKind::Plus => f.write_str("'+'"),
            TokenKind::Minus => f.write_str("'-'"),
            TokenKind::Star => f.write_str("'*'"),
            TokenKind::Slash => f.write_str("'/'"),
            TokenKind::Percent => f.write_str("'%'"),
            TokenKind::EqEq => f.write_str("'=='"),
            TokenKind::BangEq => f.write_str("'!='"),
            TokenKind::Greater => f.write_str("'>'"),
            TokenKind::Less => f.write_str("'<'"),
            TokenKind::GreaterEq => f.write_str("'>='"),
            TokenKind::LessEq => f.write_str("'<='"),
            TokenKind::AndAnd => f.write_str("'&&'"),
            TokenKind::OrOr => f.write_str("'||'"),
            TokenKind::Bang => f.write_str("'!'"),
            TokenKind::Assign => f.write_str("'='"),
            TokenKind::FatArrow => f.write_str("'=>'"),
            TokenKind::Pipe => f.write_str("'|'"),
            TokenKind::PlusEq => f.write_str("'+='"),
            TokenKind::MinusEq => f.write_str("'-='"),
            TokenKind::StarEq => f.write_str("'*='"),
            TokenKind::SlashEq => f.write_str("'/='"),
            TokenKind::PercentEq => f.write_str("'%='"),
            TokenKind::PlusPlus => f.write_str("'++'"),
            TokenKind::MinusMinus => f.write_str("'--'"),
            TokenKind::Colon => f.write_str("':'"),
            TokenKind::Question => f.write_str("'?'"),
            TokenKind::Arrow => f.write_str("'->'"),
            TokenKind::Dot => f.write_str("'.'"),
            TokenKind::DotDot => f.write_str("'..'"),
            TokenKind::DotDotLess => f.write_str("'..<'"),
            TokenKind::LBracket => f.write_str("'['"),
            TokenKind::RBracket => f.write_str("']'"),
            TokenKind::Comma => f.write_str("','"),
            TokenKind::BuiltinDirective => f.write_str("'#builtin'"),
            TokenKind::LParen => f.write_str("'('"),
            TokenKind::RParen => f.write_str("')'"),
            TokenKind::LBrace => f.write_str("'{'"),
            TokenKind::RBrace => f.write_str("'}'"),
            TokenKind::Eof => f.write_str("end of file"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub pos: Position,
}

impl Token {
    pub fn new(kind: TokenKind, pos: Position) -> Self {
        Token { kind, pos }
    }
}
