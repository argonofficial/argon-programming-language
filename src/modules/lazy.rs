//! `lazy import`: a module that is only imported lazily keeps its declarations in place, but
//! the code at its top level runs the first time one of its exported functions is called.
//!
//! After linking, a module is a flat list of statements. For a deferred module they become:
//!
//! * a `ready` flag, then every top-level `let` declared up front (typed ones with a start
//!   value of their type), then the functions, structs and enums unchanged;
//! * an `init` function holding the module's code, with each `let` turned into an assignment;
//! * a guard at the start of every exported function that
//!   calls `init` while the flag is still false. The flag is set first thing in `init`, so a
//!   call made while the module initializes does not start it again.

use super::visibility::{DeclKind, ModuleInfo};
use crate::ast::{Expr, FunctionDecl, Literal, Stmt, Type, UnaryOp};
use crate::errors::{ArgonError, ErrorKind, Position, Result, MODULE_SEPARATOR};
use std::collections::HashSet;

fn ready_name(prefix: &str) -> String {
    format!("{prefix}{MODULE_SEPARATOR}@ready")
}

fn init_name(prefix: &str) -> String {
    format!("{prefix}{MODULE_SEPARATOR}@init")
}

fn variable(name: String, pos: Position) -> Expr {
    Expr::Variable { name, pos }
}

/// `if !ready { init() }`
fn guard(prefix: &str, pos: Position) -> Stmt {
    let call = Expr::Call {
        callee: Box::new(variable(init_name(prefix), pos)),
        args: Vec::new(),
        pos,
    };
    Stmt::If {
        condition: Expr::Unary {
            op: UnaryOp::Not,
            operand: Box::new(variable(ready_name(prefix), pos)),
            pos,
        },
        then_branch: vec![Stmt::Expr { expr: call, pos }],
        else_branch: None,
        pos,
    }
}

/// The value a variable of this type holds until its module runs.
fn start_value(ty: Type, pos: Position) -> Option<Expr> {
    let literal = |value| Some(Expr::Literal { value, pos });
    match ty {
        Type::Int => literal(Literal::Int(0)),
        Type::Float => literal(Literal::Float(0.0)),
        Type::String => literal(Literal::Str(String::new())),
        Type::Bool => literal(Literal::Bool(false)),
        Type::Any | Type::Nullable(_) => literal(Literal::Null),
        Type::Array | Type::ArrayOf(_) => Some(Expr::Array { elements: Vec::new(), pos }),
        _ => None,
    }
}

fn unsupported(what: String, help: &str, pos: Position) -> ArgonError {
    ArgonError::new(ErrorKind::InvalidImport, what).with_help(help.to_string()).at(pos)
}

/// A module that is deferred cannot export a variable: reading it from outside could not
/// start the module.
pub fn check_exports(info: &ModuleInfo) -> Result<()> {
    match info.exported_decls().find(|d| d.kind == DeclKind::Variable) {
        Some(decl) => Err(unsupported(
            format!(
                "module '{}' is imported lazily, but it exports the variable '{}'",
                info.name, decl.name
            ),
            "export a function that returns the value, or import the module without 'lazy'",
            decl.pos,
        )),
        None => Ok(()),
    }
}

/// Rewrites the linked statements of one deferred module. `dependencies` are the deferred
/// modules it imports normally: they start right before this module does.
pub fn defer(info: &ModuleInfo, statements: Vec<Stmt>, dependencies: &[&ModuleInfo]) -> Result<Vec<Stmt>> {
    check_exports(info)?;
    let prefix = info.prefix.as_str();
    let pos = info
        .decls
        .first()
        .map_or(Position::UNKNOWN, |d| d.pos);
    let exported: Vec<(String, DeclKind)> = info
        .exported_decls()
        .map(|d| (info.mangle(&d.name), d.kind))
        .collect();
    // Methods cannot use module variables, so only plain exported functions start the module.
    let needs_guard = |name: &str| {
        exported
            .iter()
            .any(|(mangled, kind)| *kind == DeclKind::Function && mangled == name)
    };

    let mut hoisted: Vec<Stmt> = Vec::new();
    let mut declared: HashSet<String> = HashSet::new();
    let mut declarations: Vec<Stmt> = Vec::new();
    let mut code: Vec<Stmt> = Vec::new();
    for statement in statements {
        match statement {
            Stmt::Let { name, ty, init, pos } => {
                let start = match ty {
                    Some(ty) => Some(start_value(ty, pos).ok_or_else(|| {
                        unsupported(
                            format!(
                                "the variable '{}' of a lazy module has a type that needs a start value",
                                name.rsplit(MODULE_SEPARATOR).next().unwrap_or(&name)
                            ),
                            "use Int, Float, String, Bool, Any, an array or a nullable type, drop the annotation, or import the module without 'lazy'",
                            pos,
                        )
                    })?),
                    None => None,
                };
                declared.insert(name.clone());
                hoisted.push(Stmt::Let { name: name.clone(), ty, init: start, pos });
                if let Some(value) = init {
                    code.push(Stmt::Assign { name, value, pos });
                }
            }
            Stmt::Input { target: Some(name), pos } => {
                if declared.insert(name.clone()) {
                    hoisted.push(Stmt::Let {
                        name: name.clone(),
                        ty: None,
                        init: Some(Expr::Literal { value: Literal::Str(String::new()), pos }),
                        pos,
                    });
                }
                code.push(Stmt::Input { target: Some(name), pos });
            }
            Stmt::Contain { node } if node.binding.is_some() => {
                return Err(unsupported(
                    format!("'contain as' at the top level of lazy module '{}' is not supported", info.name),
                    "move it into a function, or import the module without 'lazy'",
                    node.pos,
                ));
            }
            Stmt::Function(mut decl) => {
                if decl.name.as_deref().map_or(false, needs_guard) {
                    decl.body.insert(0, guard(prefix, decl.pos));
                }
                declarations.push(Stmt::Function(decl));
            }
            declaration @ (Stmt::Struct(_) | Stmt::Enum(_)) => declarations.push(declaration),
            other => code.push(other),
        }
    }

    let mut body = vec![Stmt::Assign {
        name: ready_name(prefix),
        value: Expr::Literal { value: Literal::Bool(true), pos },
        pos,
    }];
    body.extend(dependencies.iter().map(|d| guard(&d.prefix, pos)));
    body.extend(code);
    let init = Stmt::Function(Box::new(FunctionDecl {
        name: Some(init_name(prefix)),
        generics: Vec::new(),
        params: Vec::new(),
        return_type: None,
        body,
        pos,
        is_async: false,
    }));

    let mut out = vec![Stmt::Let {
        name: ready_name(prefix),
        ty: Some(Type::Bool),
        init: Some(Expr::Literal { value: Literal::Bool(false), pos }),
        pos,
    }];
    out.extend(hoisted);
    out.extend(declarations);
    out.push(init);
    Ok(out)
}
