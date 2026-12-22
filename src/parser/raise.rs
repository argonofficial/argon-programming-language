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

use super::Parser;
use crate::ast::{Expr, Stmt};
use crate::errors::{ArgonError, ErrorKind, Result, ERROR_TYPES};

impl Parser {
    pub(super) fn parse_raise(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let value = self.parse_expression()?;

        if let Expr::Call { callee, args, .. } = &value {
            if let Expr::Variable { name, pos: name_pos } = &**callee {
                if ERROR_TYPES.contains(&name.as_str()) {
                    if args.is_empty() || args.len() > 2 {
                        return Err(ArgonError::new(
                            ErrorKind::UnexpectedSyntax,
                            format!(
                                "'raise {name}(...)' takes a message and an optional code, found {} arguments",
                                args.len()
                            ),
                        )
                        .at(*name_pos));
                    }
                    let mut args = args.clone();
                    let code = if args.len() == 2 { args.pop() } else { None };
                    let message = args.remove(0);
                    return Ok(Stmt::Raise {
                        error_type: Some((name.clone(), *name_pos)),
                        message,
                        code,
                        pos: keyword.pos,
                    });
                }
            }
        }
        Ok(Stmt::Raise {
            error_type: None,
            message: value,
            code: None,
            pos: keyword.pos,
        })
    }
}
