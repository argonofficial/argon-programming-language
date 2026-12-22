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

mod contain;
mod eval;
mod scope;
mod switch;
mod tasks;

use crate::ast::{ForKind, FunctionDecl, Program, Stmt, Type};
use crate::compiler::Analysis;
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use crate::vm::calls;
use crate::vm::operations as ops;
use crate::vm::builtins;
use crate::vm::ranges;
use crate::vm::{arrays, io, maps, Value};
use scope::{Resolved, Scope};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::rc::Rc;

const INTERPRETER_STACK_BYTES: usize = 1024 * 1024 * 1024;

pub fn interpret<W: Write + Send, R: BufRead + Send>(
    program: &Program,
    out: &mut W,
    input: &mut R,
) -> Result<()> {
    let analysis = crate::compiler::analyze(program)?;
    interpret_analyzed(program, &analysis, out, input)
}

pub fn interpret_analyzed<W: Write + Send, R: BufRead + Send>(
    program: &Program,
    analysis: &Analysis,
    out: &mut W,
    input: &mut R,
) -> Result<()> {
    std::thread::scope(|threads| {
        let spawned = std::thread::Builder::new()
            .name("argon-interpreter".to_string())
            .stack_size(INTERPRETER_STACK_BYTES)
            .spawn_scoped(threads, move || {
                let mut interpreter = Interpreter::new(analysis, out, input);
                interpreter.run(program)
            });
        match spawned {
            Ok(handle) => handle.join().unwrap_or_else(|_| {
                Err(ArgonError::new(
                    ErrorKind::InvalidOperation,
                    "internal error: the interpreter thread panicked",
                ))
            }),
            Err(error) => Err(ArgonError::new(
                ErrorKind::Io,
                format!("cannot start the interpreter thread: {error}"),
            )),
        }
    })
}

struct FuncDef<'p> {
    decl: &'p FunctionDecl,
    parent: Rc<Scope>,
    limit: u64,
}

enum Control {
    Next,
    Break,
    Continue,
    Return(Value),
}

pub(crate) struct Interpreter<'p, 'io, W: Write, R: BufRead> {
    analysis: &'p Analysis,
    out: &'io mut W,
    input: &'io mut R,
    funcs: Vec<FuncDef<'p>>,
    ids: HashMap<usize, usize>,
    active: Vec<&'p FunctionDecl>,
    call_sites: Vec<Position>,
    structs: HashMap<String, StructRt>,
    enums: HashMap<String, EnumRt>,
    current: Option<crate::tasks::TaskRef>,
    coroutines: HashMap<u64, tasks::TaskCo<'p>>,
    yielder: *const corosensei::Yielder<tasks::Resume, ()>,
}

#[derive(Clone)]
pub(super) struct StructRt {
    pub def: u32,
    pub name: Rc<str>,
    pub names: Rc<Vec<String>>,
    pub field_types: Vec<Type>,
}

#[derive(Clone)]
pub(super) struct EnumRt {
    pub def: u32,
    pub name: Rc<str>,
    pub variants: Vec<(Rc<str>, Vec<Type>)>,
}

impl<'p, 'io, W: Write, R: BufRead> Interpreter<'p, 'io, W, R> {
    pub(crate) fn new(analysis: &'p Analysis, out: &'io mut W, input: &'io mut R) -> Self {
        Interpreter {
            analysis,
            out,
            input,
            funcs: Vec::new(),
            ids: HashMap::new(),
            active: Vec::new(),
            call_sites: Vec::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            current: None,
            coroutines: HashMap::new(),
            yielder: std::ptr::null(),
        }
    }

    pub(crate) fn run(&mut self, program: &'p Program) -> Result<()> {
        crate::tasks::reset();
        let result = self.run_program(program);
        self.shutdown_tasks();
        result
    }

    fn run_program(&mut self, program: &'p Program) -> Result<()> {
        for statement in &program.statements {
            match statement {
                Stmt::Struct(decl) => {
                    let def = self.structs.len() as u32;
                    self.structs.insert(
                        decl.name.clone(),
                        StructRt {
                            def,
                            name: Rc::from(decl.name.as_str()),
                            names: Rc::new(decl.fields.iter().map(|f| f.name.clone()).collect()),
                            field_types: decl.fields.iter().map(|f| f.ty).collect(),
                        },
                    );
                }
                Stmt::Enum(decl) => {
                    let def = self.enums.len() as u32;
                    self.enums.insert(
                        decl.name.clone(),
                        EnumRt {
                            def,
                            name: Rc::from(decl.name.as_str()),
                            variants: decl
                                .variants
                                .iter()
                                .map(|v| (Rc::from(v.name.as_str()), v.payload.clone()))
                                .collect(),
                        },
                    );
                }
                _ => {}
            }
        }
        let root = Scope::root();
        let result = self.exec_stmts(&program.statements, &root).map(|_| ());
        let flushed = self.out.flush().map_err(ArgonError::from);
        result.and(flushed)
    }

    fn intern(&mut self, decl: &'p FunctionDecl, scope: &Rc<Scope>) -> usize {
        let key = decl as *const FunctionDecl as usize;
        let closure = self.analysis.closures.contains(&decl.pos.key());
        if !closure {
            if let Some(&id) = self.ids.get(&key) {
                return id;
            }
        }
        let id = self.funcs.len();
        self.funcs.push(FuncDef {
            decl,
            parent: Rc::clone(scope),
            limit: if closure { scope::current_seq() } else { 0 },
        });
        if !closure {
            self.ids.insert(key, id);
        }
        id
    }

    fn hoist(&mut self, statements: &'p [Stmt], scope: &Rc<Scope>) {
        for statement in statements {
            if let Stmt::Function(decl) = statement {
                if self.analysis.late.contains(&decl.pos.key()) {
                    if let Some(name) = &decl.name {
                        scope.define_uninitialized(name, None);
                    }
                    continue;
                }
                let id = self.intern(decl, scope);
                if let Some(name) = &decl.name {
                    scope.define_function(name, id);
                }
            }
        }
    }

    fn exec_stmts(&mut self, statements: &'p [Stmt], scope: &Rc<Scope>) -> Result<Control> {
        self.hoist(statements, scope);
        let mut deferred: Vec<&'p [Stmt]> = Vec::new();
        let mark = self.active.len();
        let mut outcome: Result<Control> = Ok(Control::Next);
        for statement in statements {
            for (name, _) in crate::ast::input_targets(statement) {
                if matches!(scope.resolve(&name), Resolved::Missing) {
                    scope.define_variable(&name, None, Value::Null);
                }
            }
            if let Stmt::Defer { body, .. } = statement {
                deferred.push(body);
                continue;
            }
            match self.exec_stmt(statement, scope) {
                Ok(Control::Next) => {}
                other => {
                    outcome = other;
                    break;
                }
            }
        }
        if deferred.is_empty() {
            return outcome;
        }
        self.run_deferred(deferred, outcome, scope, mark)
    }

    fn run_deferred(
        &mut self,
        deferred: Vec<&'p [Stmt]>,
        outcome: Result<Control>,
        scope: &Rc<Scope>,
        mark: usize,
    ) -> Result<Control> {
        let (control, mut pending) = match outcome {
            Ok(control) => (control, None),
            Err(mut error) => {
                if !error.kind.is_catchable() {
                    return Err(error);
                }
                self.capture(&mut error, mark);
                (Control::Next, Some(error))
            }
        };
        for body in deferred.into_iter().rev() {
            match self.exec_block(body, scope) {
                Ok(_) => {}
                Err(mut error) if error.kind.is_catchable() => {
                    self.capture(&mut error, mark);
                    pending = Some(match pending {
                        None => error,
                        Some(first) => first.with_cleanup(error),
                    });
                }
                Err(fatal) => return Err(fatal),
            }
        }
        match pending {
            Some(error) => Err(error),
            None => Ok(control),
        }
    }

    fn exec_block(&mut self, statements: &'p [Stmt], scope: &Rc<Scope>) -> Result<Control> {
        let inner = Scope::child(scope);
        self.exec_stmts(statements, &inner)
    }

    fn store(&mut self, name: &str, value: Value, scope: &Rc<Scope>, pos: Position) -> Result<()> {
        let Resolved::Variable(holder) = scope.resolve(name) else {
            return Err(ArgonError::new(
                ErrorKind::UndefinedVariable,
                format!("undefined variable '{name}'"),
            )
            .at(pos));
        };
        if let Some(declared) = holder.declared_type(name) {
            ops::type_assertion(&value, declared).map_err(|e| e.at(pos))?;
        }
        holder.set(name, value);
        Ok(())
    }

    fn exec_stmt(&mut self, statement: &'p Stmt, scope: &Rc<Scope>) -> Result<Control> {
        match statement {
            Stmt::Let {
                name,
                ty,
                init,
                pos,
            } => {
                let declared = ty.filter(|t| *t != Type::Any);
                let predeclared = matches!(init, Some(crate::ast::Expr::Function { .. }));
                if predeclared {
                    scope.define_uninitialized(name, declared);
                }
                let (value, value_pos) = match init {
                    Some(expr) => (self.eval_hint(expr, scope, declared)?, expr.position()),
                    None => (Value::Null, *pos),
                };
                if let Some(declared) = declared {
                    ops::type_assertion(&value, declared).map_err(|e| e.at(value_pos))?;
                }
                if predeclared {
                    scope.set(name, value);
                } else {
                    scope.define_variable(name, declared, value);
                }
            }
            Stmt::Assign { name, value, pos } => {
                let declared = match scope.resolve(name) {
                    Resolved::Variable(holder) => holder.declared_type(name),
                    _ => None,
                };
                let result = self.eval_hint(value, scope, declared)?;
                self.store(name, result, scope, value.position()).map_err(|e| e.at(*pos))?;
            }
            Stmt::Out { args, pos } => self.output(args, scope, *pos, false)?,
            Stmt::Outln { args, pos } => self.output(args, scope, *pos, true)?,
            Stmt::Input { target, pos } => {
                let line = io::read_line(self.out, self.input).map_err(|e| e.at(*pos))?;
                if let Some(name) = target {
                    self.store(name, line, scope, *pos)?;
                }
            }
            Stmt::IndexAssign {
                target,
                index,
                value,
                pos,
            } => {
                let array = self.eval(target, scope)?;
                let index = self.eval(index, scope)?;
                let value = self.eval(value, scope)?;
                arrays::set(&array, &index, value).map_err(|e| e.at(*pos))?;
            }
            Stmt::Expr { expr, .. } => {
                self.eval(expr, scope)?;
            }
            Stmt::Function(decl) => {
                if self.analysis.late.contains(&decl.pos.key()) {
                    let id = self.intern(decl, scope);
                    if let Some(name) = &decl.name {
                        scope.set(name, self.function_value(id));
                    }
                }
            }
            Stmt::Return { value, pos } => {
                let decl = self.active.last().copied();
                let declared = decl.and_then(|d| d.return_type);
                let result = match value {
                    Some(expr) => self.eval_hint(expr, scope, declared.filter(|t| *t != Type::Any))?,
                    None => Value::Null,
                };
                let name = decl.and_then(|d| d.name.as_deref());
                calls::check_return(name, declared, &result).map_err(|e| e.at(*pos))?;
                return Ok(Control::Return(result));
            }
            Stmt::If {
                condition,
                then_branch,
                else_branch,
                pos,
            } => {
                let value = self.eval(condition, scope)?;
                if ops::expect_bool(&value, "condition").map_err(|e| e.at(*pos))? {
                    return self.exec_block(then_branch, scope);
                } else if let Some(branch) = else_branch {
                    return self.exec_block(branch, scope);
                }
            }
            Stmt::While {
                condition,
                body,
                pos,
            } => loop {
                let value = self.eval(condition, scope)?;
                if !ops::expect_bool(&value, "condition").map_err(|e| e.at(*pos))? {
                    break;
                }
                match self.exec_block(body, scope)? {
                    Control::Break => break,
                    Control::Return(value) => return Ok(Control::Return(value)),
                    Control::Next | Control::Continue => {}
                }
            },
            Stmt::Switch { node } => return self.exec_switch(node, scope),
            Stmt::Contain { node } => return self.exec_contain(node, scope),
            Stmt::Struct(_) | Stmt::Enum(_) | Stmt::Defer { .. } => {}
            Stmt::Block { body, .. } => return self.exec_block(body, scope),
            Stmt::FieldAssign {
                target,
                name,
                value,
                pos,
            } => {
                let target = self.eval(target, scope)?;
                let value = self.eval(value, scope)?;
                builtins::write_field(&target, name, value).map_err(|e| e.at(*pos))?;
            }
            Stmt::Raise {
                error_type,
                message,
                code,
                pos,
            } => return Err(self.raise(error_type.as_ref(), message, code.as_ref(), *pos, scope)),
            Stmt::For {
                var,
                index_var,
                kind,
                body,
                pos,
            } => return self.exec_for(var, index_var.as_deref(), kind, body, scope, *pos),
            Stmt::Break { .. } => return Ok(Control::Break),
            Stmt::Continue { .. } => return Ok(Control::Continue),
            Stmt::Import(_) | Stmt::Export(_) => return Err(unlinked(statement)),
        }
        Ok(Control::Next)
    }

    fn range_bound(&self, value: &Value, pos: Position) -> Result<i64> {
        ops::type_assertion(value, Type::Int).map_err(|e| e.at(pos))?;
        match value {
            Value::Int(n) => Ok(*n),
            _ => Ok(0),
        }
    }

    fn exec_for(
        &mut self,
        var: &str,
        index_var: Option<&str>,
        kind: &'p ForKind,
        body: &'p [Stmt],
        scope: &Rc<Scope>,
        pos: Position,
    ) -> Result<Control> {
        match kind {
            ForKind::Range {
                start,
                end,
                inclusive,
                step,
            } => {
                let value = self.eval(start, scope)?;
                let mut counter = self.range_bound(&value, start.position())?;
                let value = self.eval(end, scope)?;
                let limit = self.range_bound(&value, end.position())?;
                let (step_by, step_pos) = match step {
                    Some(expr) => {
                        let value = self.eval(expr, scope)?;
                        (self.range_bound(&value, expr.position())?, expr.position())
                    }
                    None => (1, pos),
                };
                ranges::check_step(step_by).map_err(|e| e.at(step_pos))?;
                while ranges::in_range(counter, limit, step_by, *inclusive) {
                    let frame = Scope::child(scope);
                    frame.define_variable(var, Some(Type::Int), Value::Int(counter));
                    match self.exec_block(body, &frame)? {
                        Control::Break => break,
                        Control::Return(value) => return Ok(Control::Return(value)),
                        Control::Next | Control::Continue => {}
                    }
                    match ranges::next_counter(counter, step_by) {
                        Some(next) => counter = next,
                        None => break,
                    }
                }
            }
            ForKind::Each { iterable } => {
                let target = self.eval(iterable, scope)?;
                let at = iterable.position();
                let stamp = maps::iteration_start(&target, index_var.is_some())
                    .map_err(|e| e.at(at))?;
                let mut index: i64 = 0;
                loop {
                    if !maps::iteration_has_next(&target, index, &stamp).map_err(|e| e.at(at))? {
                        break;
                    }
                    let (key, element) =
                        maps::iteration_entry(&target, index).map_err(|e| e.at(at))?;
                    let frame = Scope::child(scope);
                    if let Some(name) = index_var {
                        frame.define_variable(name, None, key);
                    }
                    frame.define_variable(var, None, element);
                    match self.exec_block(body, &frame)? {
                        Control::Break => break,
                        Control::Return(value) => return Ok(Control::Return(value)),
                        Control::Next | Control::Continue => {}
                    }
                    index += 1;
                }
            }
        }
        Ok(Control::Next)
    }

    fn output(
        &mut self,
        args: &'p [crate::ast::Expr],
        scope: &Rc<Scope>,
        pos: Position,
        newline: bool,
    ) -> Result<()> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval(arg, scope)?);
        }
        io::write_output(self.out, &values, newline).map_err(|e| e.at(pos))
    }

    fn call(&mut self, callee: &Value, args: Vec<Value>, pos: Position) -> Result<Value> {
        self.call_with(callee, args, pos, true)
    }

    fn call_with(&mut self, callee: &Value, args: Vec<Value>, pos: Position, spawn: bool) -> Result<Value> {
        let Value::Function(closure) = callee else {
            return Err(calls::not_callable(callee).at(pos));
        };
        let Some(def) = self.funcs.get(closure.id) else {
            return Err(ArgonError::new(
                ErrorKind::InvalidCall,
                "call of an unknown function",
            )
            .at(pos));
        };
        let (decl, parent, limit) = (def.decl, Rc::clone(&def.parent), def.limit);
        let depth = calls::depth_limit(self.current.is_some());
        if self.active.len() >= depth {
            return Err(calls::call_depth_exceeded(depth).at(pos));
        }
        let bound = calls::bind_arguments(decl.name.as_deref(), &decl.params, args)
            .map_err(|e| e.at(pos))?;
        if spawn && decl.is_async {
            return self.spawn_async(callee.clone(), bound, decl.name.as_deref());
        }

        let frame = Scope::function_root(parent, limit);
        for (param, value) in decl.params.iter().zip(bound) {
            frame.define_variable(&param.name, param.ty.filter(|t| *t != Type::Any), value);
        }
        self.active.push(decl);
        self.call_sites.push(pos);
        for param in &decl.params {
            let Some(expected) = param.ty.filter(|ty| ty.is_map()) else {
                continue;
            };
            if let Some(value) = frame.get(&param.name) {
                maps::assert_type(&value, expected.runtime_form()).map_err(|e| e.at(param.pos))?;
            }
        }
        let outcome = self.exec_stmts(&decl.body, &frame);
        let outcome = outcome?;
        self.active.pop();
        self.call_sites.pop();

        match outcome {
            Control::Return(value) => Ok(value),
            _ => {
                let value = Value::Null;
                calls::check_return(decl.name.as_deref(), decl.return_type, &value)
                    .map_err(|e| e.at(decl.pos))?;
                Ok(value)
            }
        }
    }
}

#[inline(never)]
fn unlinked(statement: &Stmt) -> ArgonError {
    match statement {
        Stmt::Import(decl) => crate::modules::unlinked_statement("import", decl.pos),
        Stmt::Export(decl) => crate::modules::unlinked_statement("export", decl.pos),
        _ => ArgonError::new(ErrorKind::ModuleInit, "not a module statement"),
    }
}
