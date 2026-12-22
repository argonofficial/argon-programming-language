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

use super::token::{Token, TokenKind};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::numeric::{BigDecimal, Num, NumKind, DECIMAL_DIGITS};

pub struct Lexer {
    chars: Vec<char>,
    index: usize,
    line: usize,
    column: usize,
    file: u32,
}

pub fn tokenize(source: &str) -> Result<Vec<Token>> {
    Lexer::new(source).tokenize()
}

pub fn tokenize_file(source: &str, file: u32) -> Result<Vec<Token>> {
    Lexer::for_file(source, file).tokenize()
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Lexer {
            chars: source.chars().collect(),
            index: 0,
            line: 1,
            column: 1,
            file: 0,
        }
    }

    pub fn for_file(source: &str, file: u32) -> Self {
        Lexer {
            file,
            ..Lexer::new(source)
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        loop {
            self.skip_trivia()?;
            let pos = self.pos();
            let Some(c) = self.peek() else {
                tokens.push(Token::new(TokenKind::Eof, pos));
                return Ok(tokens);
            };
            self.scan(c, pos, &mut tokens)?;
        }
    }

    fn scan(&mut self, c: char, pos: Position, tokens: &mut Vec<Token>) -> Result<()> {
        if c == 'f' && self.peek_next() == Some('"') {
            return self.interpolated(pos, tokens);
        }
        let kind = if c.is_ascii_digit() {
            self.number(pos)?
        } else if c == '"' {
            self.string(pos)?
        } else if c.is_alphabetic() || c == '_' {
            self.identifier()
        } else {
            self.operator(c, pos)?
        };
        tokens.push(Token::new(kind, pos));
        Ok(())
    }

    fn interpolated(&mut self, pos: Position, tokens: &mut Vec<Token>) -> Result<()> {
        self.advance();
        self.advance();
        tokens.push(Token::new(TokenKind::InterpBegin, pos));
        let unterminated =
            || ArgonError::new(ErrorKind::InvalidToken, "unterminated interpolated string").at(pos);
        let mut text = String::new();
        let mut text_pos = self.pos();
        loop {
            let here = self.pos();
            match self.peek() {
                None | Some('\n') => return Err(unterminated()),
                Some('"') => {
                    self.advance();
                    if !text.is_empty() {
                        tokens.push(Token::new(TokenKind::InterpText(std::mem::take(&mut text)), text_pos));
                    }
                    tokens.push(Token::new(TokenKind::InterpEnd, here));
                    return Ok(());
                }
                Some('{') if self.peek_next() == Some('{') => {
                    self.advance();
                    self.advance();
                    if text.is_empty() {
                        text_pos = here;
                    }
                    text.push('{');
                }
                Some('}') if self.peek_next() == Some('}') => {
                    self.advance();
                    self.advance();
                    if text.is_empty() {
                        text_pos = here;
                    }
                    text.push('}');
                }
                Some('}') => {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidToken,
                        "a single '}' in an interpolated string must be written '}}'",
                    )
                    .at(here))
                }
                Some('{') => {
                    self.advance();
                    if !text.is_empty() {
                        tokens.push(Token::new(TokenKind::InterpText(std::mem::take(&mut text)), text_pos));
                    }
                    tokens.push(Token::new(TokenKind::InterpExprStart, here));
                    let mut depth = 0usize;
                    loop {
                        self.skip_trivia()?;
                        let p = self.pos();
                        match self.peek() {
                            None => {
                                return Err(ArgonError::new(
                                    ErrorKind::InvalidToken,
                                    "unterminated '{' in an interpolated string",
                                )
                                .at(here))
                            }
                            Some('}') if depth == 0 => {
                                self.advance();
                                tokens.push(Token::new(TokenKind::InterpExprEnd, p));
                                break;
                            }
                            Some(c) => {
                                let before = tokens.len();
                                self.scan(c, p, tokens)?;
                                if tokens.len() == before + 1 {
                                    match tokens[before].kind {
                                        TokenKind::LBrace => depth += 1,
                                        TokenKind::RBrace => depth = depth.saturating_sub(1),
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    text_pos = self.pos();
                }
                Some('\\') => {
                    self.advance();
                    if text.is_empty() {
                        text_pos = here;
                    }
                    let c = self.escape(pos)?;
                    text.push(c);
                }
                Some(c) => {
                    if text.is_empty() {
                        text_pos = here;
                    }
                    self.advance();
                    text.push(c);
                }
            }
        }
    }

    fn pos(&self) -> Position {
        Position::new(self.line, self.column).in_file(self.file)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.index + 1).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.chars.get(self.index).copied()?;
        self.index += 1;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn match_char(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn skip_trivia(&mut self) -> Result<()> {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.advance();
                }
                Some('/') if self.peek_next() == Some('/') => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.advance();
                    }
                }
                Some('/') if self.peek_next() == Some('*') => {
                    let start = self.pos();
                    self.advance();
                    self.advance();
                    let mut depth = 1usize;
                    while depth > 0 {
                        match self.advance() {
                            None => {
                                return Err(ArgonError::new(
                                    ErrorKind::InvalidToken,
                                    "unterminated block comment",
                                )
                                .at(start))
                            }
                            Some('/') if self.peek() == Some('*') => {
                                self.advance();
                                depth += 1;
                            }
                            Some('*') if self.peek() == Some('/') => {
                                self.advance();
                                depth -= 1;
                            }
                            Some(_) => {}
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn digits(&mut self, text: &mut String) {
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                text.push(c);
                self.advance();
            } else if c == '_'
                && self.peek_next().is_some_and(|n| n.is_ascii_digit())
                && text.ends_with(|t: char| t.is_ascii_digit())
            {
                self.advance();
            } else {
                break;
            }
        }
    }

    fn number(&mut self, pos: Position) -> Result<TokenKind> {
        if self.peek() == Some('0') {
            let radix = match self.peek_next() {
                Some('x') | Some('X') => Some(16),
                Some('b') | Some('B') => Some(2),
                Some('o') | Some('O') => Some(8),
                _ => None,
            };
            if let Some(radix) = radix {
                return self.radix_number(radix, pos);
            }
        }
        let mut text = String::new();
        self.digits(&mut text);
        let mut is_float = false;
        if self.peek() == Some('.') && self.peek_next().is_some_and(|c| c.is_ascii_digit()) {
            is_float = true;
            text.push('.');
            self.advance();
            self.digits(&mut text);
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            let after_e = self.chars.get(self.index + 2).copied();
            let has_exponent = match self.peek_next() {
                Some(c) if c.is_ascii_digit() => true,
                Some('+') | Some('-') => after_e.is_some_and(|c| c.is_ascii_digit()),
                _ => false,
            };
            if has_exponent {
                is_float = true;
                text.push('e');
                self.advance();
                if let Some(sign) = self.peek().filter(|c| *c == '+' || *c == '-') {
                    text.push(sign);
                    self.advance();
                }
                self.digits(&mut text);
            }
        }
        if let Some(kind) = self.number_suffix() {
            return self.long_number(kind, text, is_float, pos);
        }
        if let Some(c) = self.peek() {
            if c.is_alphabetic() || c == '_' {
                return Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("invalid number literal: unexpected '{c}' after '{text}'"),
                )
                .at(pos));
            }
        }
        if is_float {
            match text.parse::<f64>() {
                Ok(value) if value.is_finite() => Ok(TokenKind::Float(value)),
                Ok(_) => Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("float literal '{text}' is out of range"),
                )
                .at(pos)),
                Err(_) => Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("invalid float literal '{text}'"),
                )
                .at(pos)),
            }
        } else {
            match text.parse::<i64>() {
                Ok(value) => Ok(TokenKind::Int(value)),
                Err(_) if text == "9223372036854775808" => Ok(TokenKind::Int(i64::MIN)),
                Err(_) => Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("integer literal '{text}' is out of range"),
                )
                .at(pos)),
            }
        }
    }

    fn number_suffix(&mut self) -> Option<NumKind> {
        let suffix = match (self.peek()?, self.peek_next()) {
            ('L', Some('D')) => "LD",
            ('L', Some('F')) => "LF",
            ('L', _) => "L",
            ('D', _) => "D",
            _ => return None,
        };
        let after = self.chars.get(self.index + suffix.len()).copied();
        if after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        for _ in 0..suffix.len() {
            self.advance();
        }
        NumKind::from_suffix(suffix)
    }

    fn long_number(&mut self, kind: NumKind, text: String, is_float: bool, pos: Position) -> Result<TokenKind> {
        let invalid = |message: String| ArgonError::new(ErrorKind::InvalidToken, message).at(pos);
        if kind == NumKind::LongInt && is_float {
            return Err(invalid(format!(
                "a LongInt literal must be a whole number, found '{text}{}'",
                kind.suffix()
            )));
        }
        let parsed = BigDecimal::parse(&text)
            .map_err(|reason| invalid(format!("invalid {} literal '{text}': {reason}", kind.name())))?;
        if kind == NumKind::Decimal && parsed.round_significant(DECIMAL_DIGITS) != parsed {
            return Err(invalid(format!(
                "Decimal literal '{text}' has more than {DECIMAL_DIGITS} significant digits; use the LD suffix for LongDecimal"
            )));
        }
        Num::parse(kind, &text)
            .map_err(|reason| invalid(format!("invalid {} literal '{text}': {reason}", kind.name())))?;
        Ok(TokenKind::Num(kind, text))
    }

    fn radix_number(&mut self, radix: u32, pos: Position) -> Result<TokenKind> {
        self.advance();
        let prefix = self.advance().unwrap_or('x');
        let mut digits = String::new();
        while let Some(c) = self.peek() {
            if c.is_digit(radix) {
                digits.push(c);
                self.advance();
            } else if c == '_'
                && !digits.is_empty()
                && self.peek_next().is_some_and(|n| n.is_digit(radix))
            {
                self.advance();
            } else {
                break;
            }
        }
        if digits.is_empty() {
            return Err(ArgonError::new(
                ErrorKind::InvalidToken,
                format!("invalid number literal: expected digits after '0{prefix}'"),
            )
            .at(pos));
        }
        if let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '_' {
                return Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("invalid number literal: unexpected '{c}' after '0{prefix}{digits}'"),
                )
                .at(pos));
            }
        }
        i64::from_str_radix(&digits, radix)
            .map(TokenKind::Int)
            .map_err(|_| {
                ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("integer literal '0{prefix}{digits}' is out of range"),
                )
                .at(pos)
            })
    }

    fn string(&mut self, pos: Position) -> Result<TokenKind> {
        self.advance();
        let unterminated =
            || ArgonError::new(ErrorKind::InvalidToken, "unterminated string literal").at(pos);
        let mut value = String::new();
        loop {
            match self.advance() {
                None | Some('\n') => return Err(unterminated()),
                Some('"') => return Ok(TokenKind::Str(value)),
                Some('\\') => {
                    let c = self.escape(pos)?;
                    value.push(c);
                }
                Some(c) => value.push(c),
            }
        }
    }

    fn escape(&mut self, string_pos: Position) -> Result<char> {
        let esc_pos = Position::new(self.line, self.column - 1).in_file(self.file);
        match self.advance() {
            Some('n') => Ok('\n'),
            Some('t') => Ok('\t'),
            Some('r') => Ok('\r'),
            Some('0') => Ok('\0'),
            Some('\\') => Ok('\\'),
            Some('"') => Ok('"'),
            Some('\'') => Ok('\''),
            Some('x') => self.hex_escape(esc_pos),
            Some('u') => self.unicode_escape(esc_pos),
            Some(other) if other != '\n' => Err(ArgonError::new(
                ErrorKind::InvalidToken,
                format!("invalid escape sequence '\\{other}'"),
            )
            .at(esc_pos)),
            _ => Err(ArgonError::new(ErrorKind::InvalidToken, "unterminated string literal").at(string_pos)),
        }
    }

    fn hex_escape(&mut self, esc_pos: Position) -> Result<char> {
        let invalid = |message: &str| ArgonError::new(ErrorKind::InvalidToken, message).at(esc_pos);
        let mut code = 0u32;
        for _ in 0..2 {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(digit) => {
                    code = code * 16 + digit;
                    self.advance();
                }
                None => return Err(invalid("invalid escape sequence: '\\x' needs two hex digits")),
            }
        }
        if code > 0x7F {
            return Err(invalid(
                "invalid escape sequence: '\\x' stops at \\x7F; use '\\u{...}' for other characters",
            ));
        }
        Ok(char::from(code as u8))
    }

    fn unicode_escape(&mut self, esc_pos: Position) -> Result<char> {
        let invalid = |message: &str| ArgonError::new(ErrorKind::InvalidToken, message).at(esc_pos);
        if !self.match_char('{') {
            return Err(invalid("invalid escape sequence: '\\u' must be followed by '{'"));
        }
        let mut code = 0u32;
        let mut count = 0;
        loop {
            match self.advance() {
                Some('}') => break,
                Some(c) if count < 6 && c.is_ascii_hexdigit() => {
                    code = code * 16 + c.to_digit(16).unwrap_or(0);
                    count += 1;
                }
                _ => {
                    return Err(invalid(
                        "invalid escape sequence: '\\u{...}' takes one to six hex digits",
                    ))
                }
            }
        }
        if count == 0 {
            return Err(invalid("invalid escape sequence: '\\u{}' has no digits"));
        }
        char::from_u32(code).ok_or_else(|| invalid("invalid escape sequence: not a Unicode character"))
    }

    fn identifier(&mut self) -> TokenKind {
        let mut name = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_alphanumeric() || *c == '_') {
            name.push(c);
            self.advance();
        }
        match name.as_str() {
            "let" => TokenKind::Let,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "outln" => TokenKind::Outln,
            "out" => TokenKind::Out,
            "in" => TokenKind::In,
            "null" => TokenKind::Null,
            "fn" => TokenKind::Fn,
            "return" => TokenKind::Return,
            "for" => TokenKind::For,
            "switch" => TokenKind::Switch,
            "contain" => TokenKind::Contain,
            "raise" => TokenKind::Raise,
            "defer" => TokenKind::Defer,
            "struct" => TokenKind::Struct,
            "enum" => TokenKind::Enum,
            _ => TokenKind::Ident(name),
        }
    }

    fn operator(&mut self, c: char, pos: Position) -> Result<TokenKind> {
        self.advance();
        let kind = match c {
            '+' if self.match_char('+') => TokenKind::PlusPlus,
            '+' if self.match_char('=') => TokenKind::PlusEq,
            '+' => TokenKind::Plus,
            '-' if self.match_char('>') => TokenKind::Arrow,
            '-' if self.match_char('-') => TokenKind::MinusMinus,
            '-' if self.match_char('=') => TokenKind::MinusEq,
            '-' => TokenKind::Minus,
            '*' if self.match_char('=') => TokenKind::StarEq,
            '*' => TokenKind::Star,
            '/' if self.match_char('=') => TokenKind::SlashEq,
            '/' => TokenKind::Slash,
            '%' if self.match_char('=') => TokenKind::PercentEq,
            '%' => TokenKind::Percent,
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            ':' => TokenKind::Colon,
            '?' if self.match_char('.') => TokenKind::QuestionDot,
            '?' if self.match_char('?') => TokenKind::QuestionQuestion,
            '?' => TokenKind::Question,
            '.' if self.match_char('.') => {
                if self.match_char('<') {
                    TokenKind::DotDotLess
                } else {
                    TokenKind::DotDot
                }
            }
            '.' => TokenKind::Dot,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            ',' => TokenKind::Comma,
            '=' if self.match_char('=') => TokenKind::EqEq,
            '=' if self.match_char('>') => TokenKind::FatArrow,
            '=' => TokenKind::Assign,
            '!' if self.match_char('=') => TokenKind::BangEq,
            '!' => TokenKind::Bang,
            '<' if self.match_char('=') => TokenKind::LessEq,
            '<' => TokenKind::Less,
            '>' if self.match_char('=') => TokenKind::GreaterEq,
            '>' => TokenKind::Greater,
            '&' if self.match_char('&') => TokenKind::AndAnd,
            '|' if self.match_char('|') => TokenKind::OrOr,
            '|' => TokenKind::Pipe,
            '&' => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    "unexpected '&'; did you mean '&&'?",
                )
                .at(pos))
            }
            '#' => {
                let mut name = String::new();
                while let Some(c) = self.peek().filter(|c| c.is_alphanumeric() || *c == '_') {
                    name.push(c);
                    self.advance();
                }
                if name == "builtin" {
                    TokenKind::BuiltinDirective
                } else {
                    let shown = if name.is_empty() { "'#'".to_string() } else { format!("'#{name}'") };
                    return Err(ArgonError::new(
                        ErrorKind::InvalidToken,
                        format!("unknown directive {shown}"),
                    )
                    .with_help("the only directive is '#builtin', written before an import: '#builtin import io'")
                    .at(pos));
                }
            }
            other => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidToken,
                    format!("unexpected character '{other}'"),
                )
                .at(pos))
            }
        };
        Ok(kind)
    }
}
