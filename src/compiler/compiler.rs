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

use super::bytecode::{Chunk, FunctionProto};
use super::constants::{Constant, ConstantPool};
use super::instructions::{pack_call, Instruction};
use super::Analysis;
use crate::ast::{
    BaseType, BinaryOp, Expr, ForKind, FunctionDecl, Literal, Param, Program, Stmt, SwitchBody, Type,
    UnaryOp,
};
use crate::builtin_modules as native;
use crate::builtins::Builtin;
use crate::errors::{describe_function, ArgonError, ErrorKind, Position, Result};
use std::collections::{HashMap, HashSet};

pub fn compile(program: &Program) -> Result<Chunk> {
    crate::stack::on_large_stack("argon-compiler", || Compiler::new().compile_program(program))
}

#[derive(Clone)]
struct Variable {
    slot: u32,
    declared: Option<Type>,
    known: Type,
    readonly: bool,
    opaque: bool,
    boxed: bool,
    key: Option<DeclKey>,
}

type DeclKey = (String, (u32, usize, usize));

#[derive(Clone, Copy)]
enum CaptureSource {
    Local(u32),
    Capture(u32),
}

#[derive(Default)]
struct FnCtx {
    captures: Vec<CaptureSource>,
    lookup: HashMap<(usize, usize), usize>,
}

enum Target {
    Local(usize),
    Capture { index: usize, declared: Option<Type> },
}

struct LoopContext {
    start: Option<usize>,
    breaks: Vec<usize>,
    continues: Vec<usize>,
    handlers_open: usize,
    ensure_open: usize,
}

#[derive(Clone, Copy)]
enum Binding {
    Variable(usize),
    Function(usize),
}

enum Resolved {
    Variable(usize),
    Function(usize),
    Capture {
        index: usize,
        declared: Option<Type>,
        readonly: bool,
    },
    Outer,
    Missing,
}

enum Located {
    Local(usize),
    Function(usize),
    Outer { level: usize, var: usize },
    Missing,
}

const MAX_PASSES: usize = 256;

struct FnInfo {
    name: Option<String>,
    params: Vec<Param>,
    required: usize,
    return_type: Type,
    generics: Vec<crate::ast::GenericParam>,
    generic_return: Option<Type>,
}

struct FnState {
    name: Option<String>,
    generic: bool,
    declared_return: Option<Type>,
    returns: Vec<(Type, Position)>,
    is_async: bool,
}

pub(super) enum Assign {
    Direct,
    Checked,
    Invalid,
}

pub(super) fn assignability(target: Type, actual: Type) -> Assign {
    if target == actual || target == Type::Any {
        Assign::Direct
    } else if actual == Type::Any {
        Assign::Checked
    } else {
        match (target, actual) {
            (Type::Nullable(base), a) if a == Type::Null || a == base.to_type() => Assign::Direct,
            (Type::Named(_), Type::Named(_)) if target.is_map() || actual.is_map() => {
                match (target.map_parts(), actual.map_parts()) {
                    (Some(expected), Some(found)) => maps::map_assignability(expected, found),
                    _ => Assign::Invalid,
                }
            }
            (Type::Named(expected), Type::Named(found)) if generics::named_assignable(expected, found) => {
                Assign::Direct
            }
            (Type::Array, Type::ArrayOf(_)) => Assign::Direct,
            (Type::ArrayOf(_), Type::Array) => Assign::Checked,
            _ => Assign::Invalid,
        }
    }
}

mod contain;
mod defer;
mod generics;
pub(super) mod maps;
mod switch;

pub struct Compiler {
    pub(super) chunk: Chunk,
    constants: ConstantPool,
    variables: Vec<Variable>,
    scopes: Vec<HashMap<String, Binding>>,
    loops: Vec<LoopContext>,
    handlers_open: usize,
    ensure_open: usize,
    functions: Vec<FunctionProto>,
    infos: Vec<FnInfo>,
    enclosing: Vec<Vec<HashMap<String, Binding>>>,
    current_fn: Option<FnState>,
    structs: Vec<generics::StructInfo>,
    enums: Vec<generics::EnumInfo>,
    type_kinds: HashMap<String, generics::TypeKind>,
    defer_scopes: Vec<defer::DeferScope>,
    pub(super) variant_hint: Option<Type>,
    map_types: Vec<Type>,
    pub(super) facts: Analysis,
    safe_counter: usize,
    enclosing_vars: Vec<Vec<Variable>>,
    fn_ctx: Vec<FnCtx>,
    last_captures: Vec<CaptureSource>,
    boxed_keys: HashSet<DeclKey>,
    found_boxed: HashSet<DeclKey>,
    late_fns: HashSet<DeclKey>,
    found_late: HashSet<DeclKey>,
    dirty: bool,
    pending_names: Vec<(HashSet<String>, usize)>,
    hoisting: Vec<(DeclKey, usize)>,
}

impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}

impl Compiler {
    pub fn new() -> Self {
        Compiler {
            chunk: Chunk::new(),
            constants: ConstantPool::new(),
            variables: Vec::new(),
            scopes: vec![HashMap::new()],
            loops: Vec::new(),
            handlers_open: 0,
            ensure_open: 0,
            functions: Vec::new(),
            infos: Vec::new(),
            enclosing: Vec::new(),
            current_fn: None,
            structs: Vec::new(),
            enums: Vec::new(),
            type_kinds: HashMap::new(),
            defer_scopes: Vec::new(),
            variant_hint: None,
            map_types: Vec::new(),
            facts: Analysis::default(),
            safe_counter: 0,
            enclosing_vars: Vec::new(),
            fn_ctx: vec![FnCtx::default()],
            last_captures: Vec::new(),
            boxed_keys: HashSet::new(),
            found_boxed: HashSet::new(),
            late_fns: HashSet::new(),
            found_late: HashSet::new(),
            dirty: false,
            pending_names: Vec::new(),
            hoisting: Vec::new(),
        }
    }

    pub fn compile_program(self, program: &Program) -> Result<Chunk> {
        self.compile_analyzed(program).map(|(chunk, _)| chunk)
    }

    pub(super) fn compile_analyzed(self, program: &Program) -> Result<(Chunk, Analysis)> {
        let mut boxed: HashSet<DeclKey> = HashSet::new();
        let mut late: HashSet<DeclKey> = HashSet::new();
        for _ in 0..MAX_PASSES {
            let mut pass = Compiler::new();
            pass.boxed_keys = boxed.clone();
            pass.late_fns = late.clone();
            let result = pass.compile_once(program);
            if !pass.dirty {
                return result;
            }
            let known = (boxed.len(), late.len());
            boxed.extend(pass.found_boxed.drain());
            late.extend(pass.found_late.drain());
            if (boxed.len(), late.len()) == known {
                return result;
            }
        }
        Err(ArgonError::new(
            ErrorKind::InvalidOperation,
            "internal error: the compiler did not settle on how to capture variables",
        ))
    }

    fn compile_once(&mut self, program: &Program) -> Result<(Chunk, Analysis)> {
        self.register_types(&program.statements)?;
        self.compile_stmts(&program.statements)?;
        self.chunk.emit(Instruction::Halt, Position::UNKNOWN);
        let mut chunk = std::mem::take(&mut self.chunk);
        chunk.local_count = u32::try_from(self.variables.len())
            .map_err(|_| ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables"))?;
        chunk.constants = std::mem::replace(&mut self.constants, ConstantPool::new());
        chunk.functions = std::mem::take(&mut self.functions);
        chunk.map_types = std::mem::take(&mut self.map_types);
        chunk.struct_defs = self
            .structs
            .iter()
            .map(|info| crate::compiler::StructDef {
                name: info.name.clone(),
                fields: info.fields.iter().map(|f| f.name.clone()).collect(),
            })
            .collect();
        chunk.enum_defs = self
            .enums
            .iter()
            .map(|info| crate::compiler::EnumDef {
                name: info.name.clone(),
                variants: info
                    .variants
                    .iter()
                    .map(|v| crate::compiler::VariantDef {
                        name: v.name.clone(),
                        arity: v.payload.len() as u32,
                    })
                    .collect(),
            })
            .collect();
        Ok((chunk, std::mem::take(&mut self.facts)))
    }

    fn compile_stmts(&mut self, statements: &[Stmt]) -> Result<()> {
        let names: HashSet<String> = statements
            .iter()
            .filter_map(|statement| match statement {
                Stmt::Let { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        self.pending_names.push((names, self.hoisting.len()));
        let result = self.compile_stmts_in_scope(statements);
        self.pending_names.pop();
        result
    }

    fn compile_stmts_in_scope(&mut self, statements: &[Stmt]) -> Result<()> {
        if statements
            .iter()
            .any(|statement| matches!(statement, Stmt::Defer { .. }))
        {
            return self.compile_deferring_stmts(statements);
        }
        self.hoist_functions(statements)?;
        for statement in statements {
            self.compile_stmt(statement)?;
        }
        Ok(())
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<()> {
        self.predeclare_input_targets(stmt)?;
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                pos,
            } => self.compile_let(name, *ty, init.as_ref(), *pos),
            Stmt::Assign { name, value, pos } => self.compile_assign(name, value, *pos),
            Stmt::Out { args, pos } => self.compile_output(args, *pos, false),
            Stmt::Outln { args, pos } => self.compile_output(args, *pos, true),
            Stmt::Input { target, pos } => {
                self.compile_input(target.as_deref(), *pos, false)?;
                Ok(())
            }
            Stmt::IndexAssign {
                target,
                index,
                value,
                pos,
            } => self.compile_index_assign(target, index, value, *pos),
            Stmt::Expr { expr, .. } => {
                self.compile_expr(expr)?;
                self.chunk.emit(Instruction::Pop, expr.position());
                Ok(())
            }
            Stmt::Function(decl) => self.compile_late_function(decl),
            Stmt::Return { value, pos } => self.compile_return(value.as_ref(), *pos),
            Stmt::If {
                condition,
                then_branch,
                else_branch,
                pos,
            } => self.compile_if(condition, then_branch, else_branch.as_deref(), *pos),
            Stmt::While {
                condition,
                body,
                pos,
            } => self.compile_while(condition, body, *pos),
            Stmt::Switch { node } => self.compile_switch(node).map(|_| ()),
            Stmt::Contain { node } => self.compile_contain(node),
            Stmt::Struct(decl) => self.require_top_level("struct", decl.pos),
            Stmt::Enum(decl) => self.require_top_level("enum", decl.pos),
            Stmt::Defer { body, pos } => self.compile_defer(body, *pos),
            Stmt::Block { body, .. } => self.compile_block(body),
            Stmt::FieldAssign {
                target,
                name,
                value,
                pos,
            } => self.compile_field_assign(target, name, value, *pos),
            Stmt::Raise {
                error_type,
                message,
                code,
                pos,
            } => self.compile_raise(error_type.as_ref(), message, code.as_ref(), *pos),
            Stmt::For {
                var,
                index_var,
                kind,
                body,
                pos,
            } => self.compile_for(var, index_var.as_deref(), kind, body, *pos),
            Stmt::Break { pos } => {
                if self.loops.is_empty() {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "'break' outside of a loop",
                    )
                    .at(*pos));
                }
                self.leave_boundaries_for_loop(*pos, "break")?;
                let jump = self.chunk.emit(Instruction::Jump(0), *pos);
                if let Some(context) = self.loops.last_mut() {
                    context.breaks.push(jump);
                }
                Ok(())
            }
            Stmt::Import(_) | Stmt::Export(_) => Err(unlinked(stmt)),
            Stmt::Continue { pos } => {
                let Some(start) = self.loops.last().map(|l| l.start) else {
                    return Err(ArgonError::new(
                        ErrorKind::UnexpectedSyntax,
                        "'continue' outside of a loop",
                    )
                    .at(*pos));
                };
                self.leave_boundaries_for_loop(*pos, "continue")?;
                match start {
                    Some(start) => self.emit_loop(start, *pos),
                    None => {
                        let jump = self.chunk.emit(Instruction::Jump(0), *pos);
                        if let Some(context) = self.loops.last_mut() {
                            context.continues.push(jump);
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    fn predeclare_input_targets(&mut self, stmt: &Stmt) -> Result<()> {
        for (name, at) in crate::ast::input_targets(stmt) {
            if matches!(self.probe(&name), Resolved::Missing) {
                let slot = self.declare(&name, None, Type::Null, at)?;
                self.chunk.emit(Instruction::Null, at);
                self.store_var(slot, true, at);
            }
        }
        Ok(())
    }

    fn compile_let(
        &mut self,
        name: &str,
        ty: Option<Type>,
        init: Option<&Expr>,
        pos: Position,
    ) -> Result<()> {
        let duplicate = self
            .scopes
            .last()
            .map_or(false, |scope| scope.contains_key(name));
        if duplicate {
            return Err(ArgonError::new(
                ErrorKind::DuplicateDeclaration,
                format!("'{name}' is already declared in this scope"),
            )
            .at(pos));
        }

        let declared = match ty {
            Some(Type::Any) | None => None,
            Some(t) => {
                self.validate_type(t, pos)?;
                match generics::subst(t, &[]) {
                    Type::Any => None,
                    erased => Some(erased),
                }
            }
        };
        let predeclared = if matches!(init, Some(Expr::Function { .. })) {
            let slot = self.declare(name, declared, declared.unwrap_or(Type::Any), pos)?;
            if self.variables[slot as usize].boxed {
                self.chunk.emit(Instruction::NewEmptyCell(slot), pos);
            }
            Some(slot)
        } else {
            None
        };
        let (init_type, init_pos) = match init {
            Some(expr) => (self.compile_expr_hint(expr, declared)?, expr.position()),
            None => {
                self.chunk.emit(Instruction::Null, pos);
                (Type::Null, pos)
            }
        };
        if let Some(target) = declared {
            if !self.coerce(target, init_type, init_pos) {
                let message = if init.is_none() && target.is_map() {
                    format!(
                        "variable '{name}' of type {target} cannot be left uninitialized: null is not a map (initialize it with {{}} for an empty mapping)"
                    )
                } else if init.is_none() && target.is_array() {
                    format!(
                        "variable '{name}' of type {target} cannot be left uninitialized: null is not an array (initialize it with [] for an empty array)"
                    )
                } else if init.is_none() {
                    format!(
                        "variable '{name}' of type {target} cannot be left uninitialized: null is not a valid {target} (declare it as {target}? to allow null)"
                    )
                } else {
                    format!(
                        "cannot initialize '{name}' of type {target} with a value of type {init_type}"
                    )
                };
                return Err(ArgonError::new(ErrorKind::TypeMismatch, message).at(init_pos));
            }
        }

        let opaque = declared.is_none() && ty.is_some();
        let known = if opaque {
            Type::Any
        } else {
            declared.unwrap_or(init_type)
        };
        if let Some(slot) = predeclared {
            let variable = &mut self.variables[slot as usize];
            variable.opaque = opaque || variable.boxed;
            if !variable.boxed {
                variable.known = known;
            }
            self.store_var(slot, false, pos);
            return Ok(());
        }
        let slot = self.declare(name, declared, known, pos)?;
        if let Some(variable) = self.variables.last_mut() {
            variable.opaque = opaque || variable.boxed;
        }
        self.store_var(slot, true, pos);
        Ok(())
    }

    fn compile_assign(&mut self, name: &str, value: &Expr, pos: Position) -> Result<()> {
        let index = match self.assign_target(name, pos)? {
            Target::Local(index) => index,
            Target::Capture { index, declared } => {
                let value_type = self.compile_expr_hint(value, declared)?;
                if let Some(target) = declared {
                    if !self.coerce(target, value_type, value.position()) {
                        return Err(ArgonError::new(
                            ErrorKind::TypeMismatch,
                            format!(
                                "cannot assign a value of type {value_type} to variable '{name}' of type {target}"
                            ),
                        )
                        .at(value.position()));
                    }
                }
                self.chunk.emit(Instruction::StoreCapture(index as u32), pos);
                return Ok(());
            }
        };
        let declared = self.variables[index].declared;
        let value_type = self.compile_expr_hint(value, declared)?;
        match declared {
            Some(target) => {
                if !self.coerce(target, value_type, value.position()) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!(
                            "cannot assign a value of type {value_type} to variable '{name}' of type {target}"
                        ),
                    )
                    .at(value.position()));
                }
            }
            None if self.variables[index].opaque => {}
            None => self.variables[index].known = value_type,
        }
        let slot = self.variables[index].slot;
        self.store_var(slot, false, pos);
        Ok(())
    }

    fn assign_target(&mut self, name: &str, pos: Position) -> Result<Target> {
        let loop_variable = |name: &str| {
            ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("cannot assign to '{name}': it is a loop variable (copy it into another variable to change it)"),
            )
            .at(pos)
        };
        match self.resolve(name) {
            Resolved::Variable(index) if self.variables[index].readonly => Err(loop_variable(name)),
            Resolved::Variable(index) => Ok(Target::Local(index)),
            Resolved::Capture { readonly: true, .. } => Err(loop_variable(name)),
            Resolved::Capture { index, declared, .. } => Ok(Target::Capture { index, declared }),
            Resolved::Function(_) => Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                format!("cannot assign to function '{name}'"),
            )
            .at(pos)),
            Resolved::Outer | Resolved::Missing => Err(self.undefined(name, pos)),
        }
    }

    fn undefined(&mut self, name: &str, pos: Position) -> ArgonError {
        self.note_missing(name);
        if let Some(native) = native::lookup_function(name) {
            return ArgonError::new(
                ErrorKind::InvalidCall,
                format!(
                    "'{}' is a function of a built-in module and can only be called, not used as a value",
                    native.display_name()
                ),
            )
            .at(pos);
        }
        undefined_variable(name, pos)
    }

    fn compile_output(&mut self, args: &[Expr], pos: Position, newline: bool) -> Result<()> {
        for arg in args {
            self.compile_expr(arg)?;
        }
        let count = u32::try_from(args.len()).map_err(|_| {
            ArgonError::new(ErrorKind::UnexpectedSyntax, "too many arguments to output call")
                .at(pos)
        })?;
        let instruction = if newline {
            Instruction::PrintLine(count)
        } else {
            Instruction::Print(count)
        };
        self.chunk.emit(instruction, pos);
        Ok(())
    }

    fn compile_input(&mut self, target: Option<&str>, pos: Position, keep_value: bool) -> Result<Type> {
        let Some(name) = target else {
            self.chunk.emit(Instruction::ReadInput, pos);
            if !keep_value {
                self.chunk.emit(Instruction::Pop, pos);
            }
            return Ok(Type::String);
        };

        let index = match self.assign_target(name, pos)? {
            Target::Local(index) => index,
            Target::Capture { index, declared } => {
                if let Some(declared) = declared {
                    if matches!(assignability(declared, Type::String), Assign::Invalid) {
                        return Err(ArgonError::new(
                            ErrorKind::TypeMismatch,
                            format!(
                                "cannot read input into variable '{name}' of type {declared}: input is a String and is never converted"
                            ),
                        )
                        .at(pos));
                    }
                }
                self.chunk.emit(Instruction::ReadInput, pos);
                if keep_value {
                    self.chunk.emit(Instruction::Dup, pos);
                }
                self.chunk.emit(Instruction::StoreCapture(index as u32), pos);
                return Ok(Type::String);
            }
        };
        if let Some(declared) = self.variables[index].declared {
            if matches!(assignability(declared, Type::String), Assign::Invalid) {
                return Err(ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!(
                        "cannot read input into variable '{name}' of type {declared}: input is a String and is never converted"
                    ),
                )
                .at(pos));
            }
        } else if !self.variables[index].opaque {
            self.variables[index].known = Type::String;
        }

        let slot = self.variables[index].slot;
        self.chunk.emit(Instruction::ReadInput, pos);
        if keep_value {
            self.chunk.emit(Instruction::Dup, pos);
        }
        self.store_var(slot, false, pos);
        Ok(Type::String)
    }

    fn compile_if(
        &mut self,
        condition: &Expr,
        then_branch: &[Stmt],
        else_branch: Option<&[Stmt]>,
        pos: Position,
    ) -> Result<()> {
        let condition_type = self.compile_expr(condition)?;
        expect_bool(condition_type, "condition of 'if'", condition.position())?;
        let to_else = self.chunk.emit(Instruction::JumpIfFalse(0), pos);

        let mut assigned = HashSet::new();
        collect_assigned(then_branch, &mut assigned);
        if let Some(branch) = else_branch {
            collect_assigned(branch, &mut assigned);
        }

        self.forget(&assigned);
        self.compile_block(then_branch)?;
        match else_branch {
            Some(branch) => {
                let to_end = self.chunk.emit(Instruction::Jump(0), pos);
                self.patch_jump(to_else)?;
                self.forget(&assigned);
                self.compile_block(branch)?;
                self.patch_jump(to_end)?;
            }
            None => self.patch_jump(to_else)?,
        }
        self.forget(&assigned);
        Ok(())
    }

    fn compile_while(&mut self, condition: &Expr, body: &[Stmt], pos: Position) -> Result<()> {
        let mut assigned = HashSet::new();
        collect_assigned_expr(condition, &mut assigned);
        collect_assigned(body, &mut assigned);
        self.forget(&assigned);

        let start = self.chunk.code.len();
        let condition_type = self.compile_expr(condition)?;
        expect_bool(condition_type, "condition of 'while'", condition.position())?;
        let exit = self.chunk.emit(Instruction::JumpIfFalse(0), pos);

        self.loops.push(LoopContext {
            start: Some(start),
            breaks: Vec::new(),
            continues: Vec::new(),
            handlers_open: self.handlers_open,
            ensure_open: self.ensure_open,
        });
        self.compile_block(body)?;
        self.emit_loop(start, pos)?;
        self.patch_jump(exit)?;
        if let Some(context) = self.loops.pop() {
            for jump in context.breaks {
                self.patch_jump(jump)?;
            }
        }
        self.forget(&assigned);
        Ok(())
    }

    fn compile_for(
        &mut self,
        var: &str,
        index_var: Option<&str>,
        kind: &ForKind,
        body: &[Stmt],
        pos: Position,
    ) -> Result<()> {
        let mut assigned = HashSet::new();
        match kind {
            ForKind::Range {
                start, end, step, ..
            } => {
                collect_assigned_expr(start, &mut assigned);
                collect_assigned_expr(end, &mut assigned);
                if let Some(step) = step {
                    collect_assigned_expr(step, &mut assigned);
                }
            }
            ForKind::Each { iterable } => collect_assigned_expr(iterable, &mut assigned),
        }
        collect_assigned(body, &mut assigned);
        self.forget(&assigned);
        match kind {
            ForKind::Range {
                start,
                end,
                inclusive,
                step,
            } => self.compile_range_loop(var, start, end, *inclusive, step.as_ref(), body, pos)?,
            ForKind::Each { iterable } => {
                self.compile_each_loop(var, index_var, iterable, body, pos)?
            }
        }
        self.forget(&assigned);
        Ok(())
    }

    fn int_operand(&mut self, ty: Type, what: &str, pos: Position) -> Result<()> {
        match ty {
            Type::Int => Ok(()),
            Type::Any | Type::Nullable(BaseType::Int) => {
                self.chunk.emit(Instruction::AssertType(Type::Int), pos);
                Ok(())
            }
            other => Err(ArgonError::new(
                ErrorKind::TypeMismatch,
                format!("{what} must be an Int, found {other}"),
            )
            .at(pos)),
        }
    }

    fn declare_hidden(&mut self, declared: Option<Type>, known: Type, pos: Position) -> Result<u32> {
        let slot = u32::try_from(self.variables.len()).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables").at(pos)
        })?;
        self.variables.push(Variable {
            slot,
            declared,
            known,
            readonly: true,
            opaque: false,
            boxed: false,
            key: None,
        });
        Ok(slot)
    }

    fn declare_loop_variable(
        &mut self,
        name: &str,
        declared: Option<Type>,
        known: Type,
        pos: Position,
    ) -> Result<u32> {
        let slot = self.declare(name, declared, known, pos)?;
        if let Some(variable) = self.variables.last_mut() {
            variable.readonly = true;
        }
        Ok(slot)
    }

    fn int_constant(&mut self, value: i64, pos: Position) -> Result<()> {
        let index = self.constants.add(Constant::Int(value)).map_err(|e| e.at(pos))?;
        self.chunk.emit(Instruction::Constant(index), pos);
        Ok(())
    }

    fn compile_loop_body(&mut self, body: &[Stmt]) -> Result<LoopContext> {
        self.loops.push(LoopContext {
            start: None,
            breaks: Vec::new(),
            continues: Vec::new(),
            handlers_open: self.handlers_open,
            ensure_open: self.ensure_open,
        });
        self.compile_block(body)?;
        self.loops.pop().ok_or_else(|| {
            ArgonError::new(
                ErrorKind::InvalidBytecode,
                "internal compiler error: loop context lost",
            )
        })
    }

    fn finish_loop(&mut self, context: LoopContext, top: usize, exit: usize, pos: Position) -> Result<()> {
        self.emit_loop(top, pos)?;
        self.patch_jump(exit)?;
        for jump in context.breaks {
            self.patch_jump(jump)?;
        }
        self.scopes.pop();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn compile_range_loop(
        &mut self,
        var: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        step: Option<&Expr>,
        body: &[Stmt],
        pos: Position,
    ) -> Result<()> {
        let start_type = self.compile_expr(start)?;
        self.int_operand(start_type, "the start of a range", start.position())?;
        let end_type = self.compile_expr(end)?;
        self.int_operand(end_type, "the end of a range", end.position())?;
        let step_pos = match step {
            Some(expr) => {
                let ty = self.compile_expr(expr)?;
                self.int_operand(ty, "the step of a range", expr.position())?;
                expr.position()
            }
            None => {
                self.int_constant(1, pos)?;
                pos
            }
        };
        let base = self.declare_hidden(Some(Type::Int), Type::Int, pos)?;
        self.declare_hidden(Some(Type::Int), Type::Int, pos)?;
        self.declare_hidden(Some(Type::Int), Type::Int, pos)?;
        self.chunk.emit(Instruction::ForInit(base), step_pos);

        let test = base
            .checked_mul(2)
            .map(|doubled| doubled | u32::from(inclusive))
            .ok_or_else(|| {
                ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables").at(pos)
            })?;
        let top = self.chunk.code.len();
        self.chunk.emit(Instruction::ForTest(test), pos);
        let exit = self.chunk.emit(Instruction::JumpIfFalse(0), pos);

        self.scopes.push(HashMap::new());
        let slot = self.declare_loop_variable(var, Some(Type::Int), Type::Int, pos)?;
        self.chunk.emit(Instruction::LoadLocal(base), pos);
        self.store_var(slot, true, pos);

        let context = self.compile_loop_body(body)?;
        for jump in &context.continues {
            self.patch_jump(*jump)?;
        }
        self.chunk.emit(Instruction::ForNext(base), pos);
        self.finish_loop(context, top, exit, pos)
    }

    fn compile_each_loop(
        &mut self,
        var: &str,
        index_var: Option<&str>,
        iterable: &Expr,
        body: &[Stmt],
        pos: Position,
    ) -> Result<()> {
        let iterable_type = self.compile_expr(iterable)?;
        let iterable_pos = iterable.position();
        let duplicate_variable = || {
            ArgonError::new(
                ErrorKind::DuplicateDeclaration,
                format!("'{var}' is used for both loop variables"),
            )
            .at(pos)
        };
        if iterable_type == Type::Any || iterable_type.is_map() {
            if index_var == Some(var) {
                return Err(duplicate_variable());
            }
            return self.compile_entry_loop(var, index_var, iterable_type, iterable_pos, body, pos);
        }
        let element_type = match iterable_type.strip_nullable() {
            Type::String => Type::String,
            array if array.is_array() => array.element_type().unwrap_or(Type::Any),
            other => {
                return Err(ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!("cannot loop over a value of type {other}: expected an array, a String or a map"),
                )
                .at(iterable_pos))
            }
        };
        if index_var == Some(var) {
            return Err(duplicate_variable());
        }
        let array_slot = self.declare_hidden(None, Type::Any, pos)?;
        self.chunk.emit(Instruction::StoreLocal(array_slot), iterable_pos);
        let index_slot = self.declare_hidden(Some(Type::Int), Type::Int, pos)?;
        self.int_constant(0, pos)?;
        self.chunk.emit(Instruction::StoreLocal(index_slot), pos);

        let top = self.chunk.code.len();
        self.chunk.emit(Instruction::LoadLocal(index_slot), pos);
        self.chunk.emit(Instruction::LoadLocal(array_slot), pos);
        self.chunk.emit(Instruction::ArrayLength, iterable_pos);
        self.chunk.emit(Instruction::Less, pos);
        let exit = self.chunk.emit(Instruction::JumpIfFalse(0), pos);

        self.scopes.push(HashMap::new());
        let declared = if element_type == Type::Any {
            None
        } else {
            Some(element_type)
        };
        let element_slot = self.declare_loop_variable(var, declared, element_type, pos)?;
        if let Some(name) = index_var {
            let slot = self.declare_loop_variable(name, Some(Type::Int), Type::Int, pos)?;
            self.chunk.emit(Instruction::LoadLocal(index_slot), pos);
            self.store_var(slot, true, pos);
        }
        self.chunk.emit(Instruction::LoadLocal(array_slot), pos);
        self.chunk.emit(Instruction::LoadLocal(index_slot), pos);
        self.chunk.emit(Instruction::GetIndex, iterable_pos);
        self.store_var(element_slot, true, pos);

        let context = self.compile_loop_body(body)?;
        for jump in &context.continues {
            self.patch_jump(*jump)?;
        }
        self.chunk.emit(Instruction::LoadLocal(index_slot), pos);
        self.int_constant(1, pos)?;
        self.chunk.emit(Instruction::Add, pos);
        self.chunk.emit(Instruction::StoreLocal(index_slot), pos);
        self.finish_loop(context, top, exit, pos)
    }

    fn compile_builtin_call(
        &mut self,
        builtin: Builtin,
        args: &[Expr],
        name_pos: Position,
        pos: Position,
    ) -> Result<Type> {
        let (least, most) = builtin.arity_range();
        if args.len() < least || args.len() > most {
            return Err(
                ArgonError::wrong_argument_count(Some(builtin.name()), least, most, args.len())
                    .at(pos),
            );
        }
        let mut types = Vec::with_capacity(args.len());
        for arg in args {
            types.push(self.compile_expr(arg)?);
        }
        if let Err((index, message)) = builtin.check_args(&types) {
            return Err(ArgonError::new(ErrorKind::TypeMismatch, message).at(args[index].position()));
        }
        let operand = pack_call(builtin.id(), u32::try_from(args.len()).unwrap_or(u32::MAX));
        self.chunk.emit(Instruction::CallBuiltin(operand), name_pos);
        Ok(builtin.result_type(&types))
    }

    fn compile_native_call(
        &mut self,
        function: &native::NativeRef,
        args: &[Expr],
        name_pos: Position,
        pos: Position,
    ) -> Result<Type> {
        let mut types = Vec::with_capacity(args.len());
        for arg in args {
            types.push(self.compile_expr(arg)?);
        }
        if let Err((index, error)) = native::check_call(function, &types) {
            let at = index.map_or(pos, |index| args[index].position());
            return Err(error.at(at));
        }
        let operand = pack_call(function.id.0, u32::try_from(args.len()).unwrap_or(u32::MAX));
        self.chunk.emit(Instruction::CallNative(operand), name_pos);
        Ok(native::result_type(function, &types))
    }

    fn compile_block(&mut self, statements: &[Stmt]) -> Result<()> {
        self.scopes.push(HashMap::new());
        let result = self.compile_stmts(statements);
        self.scopes.pop();
        result
    }

    fn hoist_functions(&mut self, statements: &[Stmt]) -> Result<()> {
        let mut pending: Vec<(usize, &FunctionDecl, DeclKey)> = Vec::new();
        for statement in statements {
            let Stmt::Function(decl) = statement else {
                continue;
            };
            let name = decl.name.clone().unwrap_or_default();
            let duplicate = self
                .scopes
                .last()
                .map_or(false, |scope| scope.contains_key(&name));
            if duplicate {
                return Err(ArgonError::new(
                    ErrorKind::DuplicateDeclaration,
                    format!("'{name}' is already declared in this scope"),
                )
                .at(decl.pos));
            }
            let key: DeclKey = (name.clone(), decl.pos.key());
            if self.late_fns.contains(&key) {
                let slot = self.declare(&name, None, Type::Any, decl.pos)?;
                let variable = &mut self.variables[slot as usize];
                variable.boxed = true;
                variable.opaque = true;
                self.chunk.emit(Instruction::NewEmptyCell(slot), decl.pos);
                self.facts.late.insert(decl.pos.key());
                continue;
            }
            let index = self.declare_function(decl)?;
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(name, Binding::Function(index));
            }
            pending.push((index, decl, key));
        }
        for (index, decl, key) in pending {
            self.hoisting.push((key.clone(), self.fn_ctx.len() - 1));
            let result = self.compile_function_body(index, decl);
            self.hoisting.pop();
            result?;
            if !self.last_captures.is_empty() {
                self.found_late.insert(key);
                self.dirty = true;
            }
        }
        Ok(())
    }

    fn compile_late_function(&mut self, decl: &FunctionDecl) -> Result<()> {
        let name = decl.name.clone().unwrap_or_default();
        let key: DeclKey = (name.clone(), decl.pos.key());
        if !self.late_fns.contains(&key) {
            return Ok(());
        }
        let Some(Binding::Variable(var)) = self.scopes.last().and_then(|scope| scope.get(&name)).copied() else {
            return Ok(());
        };
        if name.contains('.') {
            return Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                format!(
                    "the method '{name}' uses variables of the code around the impl block: a method can only use its parameters (pass the value in, or use a plain function)"
                ),
            )
            .at(decl.pos));
        }
        let slot = self.variables[var].slot;
        let index = self.declare_function(decl)?;
        self.compile_function_body(index, decl)?;
        self.emit_make_function(index, decl.pos)?;
        self.store_var(slot, false, decl.pos);
        Ok(())
    }

    fn emit_make_function(&mut self, index: usize, pos: Position) -> Result<()> {
        let captures = std::mem::take(&mut self.last_captures);
        let function = u32::try_from(index)
            .ok()
            .filter(|f| *f < (1 << 24))
            .ok_or_else(|| ArgonError::new(ErrorKind::InvalidBytecode, "too many functions").at(pos))?;
        if captures.is_empty() {
            self.chunk.emit(Instruction::MakeFunction(function), pos);
            return Ok(());
        }
        if captures.len() > 255 {
            return Err(ArgonError::new(
                ErrorKind::InvalidOperation,
                "a function can use at most 255 variables of its surroundings",
            )
            .at(pos));
        }
        for source in &captures {
            match *source {
                CaptureSource::Local(slot) => self.chunk.emit(Instruction::PushCell(slot), pos),
                CaptureSource::Capture(i) => self.chunk.emit(Instruction::PushCapture(i), pos),
            };
        }
        self.chunk
            .emit(Instruction::MakeClosure((function << 8) | captures.len() as u32), pos);
        Ok(())
    }

    fn declare_function(&mut self, decl: &FunctionDecl) -> Result<usize> {
        self.check_function_generics(&decl.generics)?;
        for param in &decl.params {
            if let Some(ty) = param.ty {
                self.validate_type(ty, param.pos)?;
            }
        }
        if let Some(ty) = decl.return_type {
            self.validate_type(ty, decl.pos)?;
        }
        let mut seen = HashSet::new();
        let mut required = 0;
        let mut seen_default = false;
        for param in &decl.params {
            if !seen.insert(param.name.as_str()) {
                return Err(ArgonError::new(
                    ErrorKind::DuplicateDeclaration,
                    format!("duplicate parameter name '{}'", param.name),
                )
                .at(param.pos));
            }
            match &param.default {
                Some(default) => {
                    seen_default = true;
                    let default_type = literal_type(default);
                    if let Some(declared) = param.ty.filter(|t| *t != Type::Any) {
                        if matches!(assignability(declared, default_type), Assign::Invalid) {
                            return Err(ArgonError::new(
                                ErrorKind::TypeMismatch,
                                format!(
                                    "default value of type {default_type} does not match parameter '{}' of type {declared}",
                                    param.name
                                ),
                            )
                            .at(param.pos));
                        }
                    }
                }
                None => {
                    if seen_default {
                        return Err(ArgonError::new(
                            ErrorKind::UnexpectedSyntax,
                            format!(
                                "required parameter '{}' cannot follow a parameter with a default value",
                                param.name
                            ),
                        )
                        .at(param.pos));
                    }
                    required += 1;
                }
            }
        }
        self.infos.push(FnInfo {
            name: decl.name.clone(),
            params: decl.params.clone(),
            required,
            return_type: if decl.is_async {
                Type::Task
            } else {
                decl.return_type.map_or(Type::Any, |t| generics::subst(t, &[]))
            },
            generics: decl.generics.clone(),
            generic_return: decl.return_type,
        });
        let runtime_params = decl
            .params
            .iter()
            .map(|param| Param {
                ty: param.ty.map(Type::erased),
                ..param.clone()
            })
            .collect();
        self.functions.push(FunctionProto {
            name: decl.name.clone(),
            params: runtime_params,
            return_type: decl.return_type.map(Type::erased),
            local_count: 0,
            code: Vec::new(),
            positions: Vec::new(),
            is_async: decl.is_async,
        });
        Ok(self.infos.len() - 1)
    }

    fn compile_function_body(&mut self, index: usize, decl: &FunctionDecl) -> Result<()> {
        let saved_chunk = std::mem::take(&mut self.chunk);
        let saved_variables = std::mem::take(&mut self.variables);
        self.enclosing_vars.push(saved_variables);
        self.fn_ctx.push(FnCtx::default());
        let saved_scopes = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        let saved_loops = std::mem::take(&mut self.loops);
        let saved_handlers = std::mem::take(&mut self.handlers_open);
        let saved_ensures = std::mem::take(&mut self.ensure_open);
        let saved_defers = std::mem::take(&mut self.defer_scopes);
        let saved_state = self.current_fn.replace(FnState {
            name: decl.name.clone(),
            generic: !decl.generics.is_empty(),
            declared_return: decl.return_type.map(|t| generics::subst(t, &[])),
            returns: Vec::new(),
            is_async: decl.is_async,
        });
        self.enclosing.push(saved_scopes);

        let result = self.compile_function_inner(decl);

        let body = std::mem::replace(&mut self.chunk, saved_chunk);
        let local_count = self.variables.len();
        self.variables = self.enclosing_vars.pop().unwrap_or_default();
        let ctx = self.fn_ctx.pop().unwrap_or_default();
        self.last_captures = ctx.captures;
        if !self.last_captures.is_empty() {
            self.facts.closures.insert(decl.pos.key());
        }
        self.scopes = self.enclosing.pop().unwrap_or_default();
        self.loops = saved_loops;
        self.handlers_open = saved_handlers;
        self.ensure_open = saved_ensures;
        self.defer_scopes = saved_defers;
        self.current_fn = saved_state;

        let return_type = result?;
        let local_count = u32::try_from(local_count)
            .map_err(|_| ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables").at(decl.pos))?;
        self.infos[index].return_type = if decl.is_async { Type::Task } else { return_type };
        let proto = &mut self.functions[index];
        proto.code = body.code;
        proto.positions = body.positions;
        proto.local_count = local_count;
        Ok(())
    }

    fn compile_function_inner(&mut self, decl: &FunctionDecl) -> Result<Type> {
        for param in &decl.params {
            let declared = param
                .ty
                .map(|t| generics::subst(t, &[]))
                .filter(|t| *t != Type::Any);
            let slot = self.declare(&param.name, declared, declared.unwrap_or(Type::Any), param.pos)?;
            if let Some(expected) = declared.filter(|t| t.is_map()) {
                self.chunk.emit(Instruction::LoadLocal(slot), param.pos);
                self.emit_map_assert(expected, param.pos);
                self.chunk.emit(Instruction::Pop, param.pos);
            }
            if self.variables[slot as usize].boxed {
                self.chunk.emit(Instruction::BoxLocal(slot), param.pos);
            }
        }
        self.compile_stmts(&decl.body)?;

        let falls_through = !block_returns(&decl.body);
        let name = decl.name.as_deref();
        if falls_through {
            if let Some(declared) = decl
                .return_type
                .map(|t| generics::subst(t, &[]))
                .filter(|t| *t != Type::Any)
            {
                if matches!(assignability(declared, Type::Null), Assign::Invalid) {
                    return Err(ArgonError::new(
                        ErrorKind::TypeMismatch,
                        format!(
                            "{} must return a value of type {declared} on every path",
                            describe_function(name)
                        ),
                    )
                    .at(decl.pos));
                }
            }
        }
        self.chunk.emit(Instruction::Null, decl.pos);
        self.chunk.emit(Instruction::Return, decl.pos);

        if let Some(declared) = decl.return_type {
            return Ok(declared);
        }
        let mut paths = self
            .current_fn
            .as_ref()
            .map(|state| state.returns.clone())
            .unwrap_or_default();
        if falls_through {
            paths.push((Type::Null, decl.pos));
        }
        let mut inferred = paths.first().map_or(Type::Any, |(ty, _)| *ty);
        for (ty, pos) in paths.iter().skip(1) {
            inferred = merge_return_types(inferred, *ty).ok_or_else(|| {
                ArgonError::new(
                    ErrorKind::TypeMismatch,
                    format!(
                        "the return paths of {} have incompatible types: {inferred} and {ty} (add a '->' return type annotation to choose one)",
                        describe_function(name)
                    ),
                )
                .at(*pos)
            })?;
        }
        Ok(inferred)
    }

    fn compile_return(&mut self, value: Option<&Expr>, pos: Position) -> Result<()> {
        if self.ensure_open > 0 {
            return Err(ArgonError::new(
                ErrorKind::InvalidErrorHandling,
                "'return' cannot leave a 'contain' that has an 'ensure' clause: the cleanup could not run on every path; return after the 'contain' statement instead",
            )
            .at(pos));
        }
        let Some(state) = self.current_fn.as_ref() else {
            return Err(ArgonError::new(
                ErrorKind::UnexpectedSyntax,
                "'return' outside of a function",
            )
            .at(pos));
        };
        let declared = state.declared_return;
        let name = state.name.clone();
        let (ty, ty_pos) = match value {
            Some(expr) => (
                self.compile_expr_hint(expr, declared.filter(|t| *t != Type::Any))?,
                expr.position(),
            ),
            None => {
                self.chunk.emit(Instruction::Null, pos);
                (Type::Null, pos)
            }
        };
        match declared {
            Some(declared) => {
                if declared != Type::Any && matches!(assignability(declared, ty), Assign::Invalid) {
                    let message = if value.is_none() {
                        format!(
                            "{} must return a value of type {declared}",
                            describe_function(name.as_deref())
                        )
                    } else {
                        format!(
                            "cannot return a value of type {ty} from {}: its declared return type is {declared}",
                            describe_function(name.as_deref())
                        )
                    };
                    return Err(ArgonError::new(ErrorKind::TypeMismatch, message).at(ty_pos));
                }
                if declared.is_map() && matches!(assignability(declared, ty), Assign::Checked) {
                    self.emit_map_check(declared, ty_pos);
                }
            }
            None => {
                if let Some(state) = self.current_fn.as_mut() {
                    state.returns.push((ty, ty_pos));
                }
            }
        }
        if !self.defer_scopes.is_empty() {
            self.unwind_handlers_to(0, pos)?;
        }
        self.chunk.emit(Instruction::Return, pos);
        Ok(())
    }

    fn compile_call(&mut self, callee: &Expr, args: &[Expr], pos: Position) -> Result<Type> {
        if let Expr::Variable { name, pos: name_pos } = callee {
            match self.resolve(name) {
                Resolved::Function(index) => {
                    return self.compile_direct_call(index, args, *name_pos, pos, &[])
                }
                Resolved::Missing => {
                    if let Some(generics::TypeKind::Struct(index)) = self.type_kinds.get(name.as_str()).copied() {
                        return self.compile_construct(index, &[], args, *name_pos, pos);
                    }
                    if let Some(function) = native::lookup_function(name) {
                        return self.compile_native_call(&function, args, *name_pos, pos);
                    }
                    if let Some(builtin) = Builtin::from_name(name) {
                        return self.compile_builtin_call(builtin, args, *name_pos, pos);
                    }
                    self.note_missing(name);
                    return Err(ArgonError::new(
                        ErrorKind::UndefinedFunction,
                        format!("undefined function '{name}'"),
                    )
                    .at(*name_pos))
                }
                Resolved::Variable(_) | Resolved::Capture { .. } | Resolved::Outer => {}
            }
        }
        let callee_type = self.compile_expr(callee)?;
        if !matches!(callee_type, Type::Function | Type::Any) {
            return Err(ArgonError::new(
                ErrorKind::InvalidCall,
                format!("cannot call a value of type {callee_type}: it is not a function"),
            )
            .at(pos));
        }
        for arg in args {
            self.compile_expr(arg)?;
        }
        let count = self.argument_count(args, pos)?;
        self.chunk.emit(Instruction::Call(count), pos);
        Ok(Type::Any)
    }

    pub(in crate::compiler) fn compile_direct_call(
        &mut self,
        index: usize,
        args: &[Expr],
        name_pos: Position,
        pos: Position,
        explicit: &[Type],
    ) -> Result<Type> {
        let info = &self.infos[index];
        let (name, params, required, return_type, generics, generic_return) = (
            info.name.clone(),
            info.params.clone(),
            info.required,
            info.return_type,
            info.generics.clone(),
            info.generic_return,
        );
        if args.len() < required || args.len() > params.len() {
            return Err(
                ArgonError::wrong_argument_count(name.as_deref(), required, params.len(), args.len())
                    .at(pos),
            );
        }
        let shown = name.as_deref().unwrap_or("function");
        if generics.is_empty() && !explicit.is_empty() {
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                format!("'{shown}' is not generic and takes no type arguments"),
            )
            .at(name_pos));
        }
        if !generics.is_empty() && !explicit.is_empty() && explicit.len() != generics.len() {
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                format!(
                    "expected {} generic argument{}, found {}",
                    generics.len(),
                    if generics.len() == 1 { "" } else { "s" },
                    explicit.len()
                ),
            )
            .at(name_pos));
        }
        let function = u32::try_from(index).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "too many functions").at(pos)
        })?;
        self.chunk.emit(Instruction::MakeFunction(function), name_pos);
        let mut actuals = Vec::with_capacity(args.len());
        for (position, (arg, param)) in args.iter().zip(&params).enumerate() {
            let mut hint = param.ty.filter(|t| *t != Type::Any);
            if !generics.is_empty() {
                hint = match (hint, explicit.is_empty()) {
                    (Some(t), false) => Some(generics::subst(t, explicit)).filter(|t| *t != Type::Any),
                    (Some(t), true) if !generics::mentions_param(t) => Some(t),
                    _ => None,
                };
            }
            let arg_type = self.compile_expr_hint(arg, hint)?;
            if generics.is_empty() {
                if let Some(expected) = hint {
                    if matches!(assignability(expected, arg_type), Assign::Invalid) {
                        return Err(ArgonError::argument_type(
                            name.as_deref(),
                            position + 1,
                            &param.name,
                            expected,
                            arg_type,
                        )
                        .at(arg.position()));
                    }
                }
            } else {
                actuals.push(arg_type);
            }
        }
        let mut result = return_type;
        if !generics.is_empty() {
            let param_types: Vec<Option<Type>> = params.iter().map(|p| p.ty).collect();
            let positions: Vec<Position> = args.iter().map(|a| a.position()).collect();
            let bindings = self.bind_generics(
                &generics,
                &param_types,
                &actuals,
                &positions,
                explicit,
                shown,
                pos,
            )?;
            for (position, (actual, param)) in actuals.iter().zip(&params).enumerate() {
                let Some(declared) = param.ty else { continue };
                let expected = generics::subst(declared, &bindings);
                if expected != Type::Any && matches!(assignability(expected, *actual), Assign::Invalid) {
                    return Err(ArgonError::argument_type(
                        name.as_deref(),
                        position + 1,
                        &param.name,
                        expected,
                        *actual,
                    )
                    .at(args[position].position()));
                }
            }
            if let Some(declared) = generic_return {
                result = generics::subst(declared, &bindings);
                if declared.generic_array_element().is_some() {
                    result = Type::Array;
                }
            }
        }
        let count = self.argument_count(args, pos)?;
        self.chunk.emit(Instruction::Call(count), pos);
        if !generics.is_empty()
            && generic_return.map_or(false, generics::mentions_param)
            && result.is_map()
        {
            self.emit_map_check(result, pos);
        }
        Ok(result)
    }

    fn require_top_level(&self, what: &str, pos: Position) -> Result<()> {
        if self.scopes.len() > 1 || self.current_fn.is_some() {
            return Err(ArgonError::new(
                ErrorKind::InvalidGeneric,
                format!("a {what} can only be declared at the top level of a program"),
            )
            .at(pos));
        }
        Ok(())
    }

    pub(super) fn argument_count(&self, args: &[Expr], pos: Position) -> Result<u32> {
        u32::try_from(args.len()).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidCall, "too many arguments in call").at(pos)
        })
    }

    pub(super) fn compile_expr(&mut self, expr: &Expr) -> Result<Type> {
        self.compile_expr_hint(expr, None)
    }

    pub(super) fn compile_expr_hint(&mut self, expr: &Expr, hint: Option<Type>) -> Result<Type> {
        match expr {
            Expr::Literal { value, pos } => {
                let (constant, ty) = match value {
                    Literal::Null => {
                        self.chunk.emit(Instruction::Null, *pos);
                        return Ok(Type::Null);
                    }
                    Literal::Int(n) => (Constant::Int(*n), Type::Int),
                    Literal::Float(n) => (Constant::Float(*n), Type::Float),
                    Literal::Num(kind, text) => (Constant::Num(*kind, text.clone()), kind.to_type()),
                    Literal::Str(s) => (Constant::Str(s.clone()), Type::String),
                    Literal::Bool(b) => (Constant::Bool(*b), Type::Bool),
                };
                let index = self.constants.add(constant).map_err(|e| e.at(*pos))?;
                self.chunk.emit(Instruction::Constant(index), *pos);
                Ok(ty)
            }
            Expr::Variable { name, pos } => match self.resolve(name) {
                Resolved::Variable(index) => {
                    let variable = &self.variables[index];
                    let (slot, ty) = (variable.slot, variable.declared.unwrap_or(variable.known));
                    self.load_var(slot, *pos);
                    Ok(ty)
                }
                Resolved::Capture { index, declared, .. } => {
                    self.chunk.emit(Instruction::LoadCapture(index as u32), *pos);
                    Ok(declared.unwrap_or(Type::Any))
                }
                Resolved::Function(index) => {
                    let function = u32::try_from(index).map_err(|_| {
                        ArgonError::new(ErrorKind::InvalidBytecode, "too many functions").at(*pos)
                    })?;
                    self.chunk.emit(Instruction::MakeFunction(function), *pos);
                    Ok(Type::Function)
                }
                Resolved::Outer | Resolved::Missing => Err(self.undefined(name, *pos)),
            },
            Expr::Function { decl } => {
                let index = self.declare_function(decl)?;
                self.compile_function_body(index, decl)?;
                self.emit_make_function(index, decl.pos)?;
                Ok(Type::Function)
            }
            Expr::Switch { node } => self.compile_switch(node),
            Expr::GenericCall {
                name,
                type_args,
                args,
                name_pos,
                pos,
            } => self.compile_generic_call(name, type_args, args, *name_pos, *pos),
            Expr::GenericVariant {
                name,
                type_args,
                variant,
                args,
                name_pos,
                pos,
            } => match self.is_enum_name(name) {
                Some(index) => self.compile_variant(
                    index,
                    variant,
                    type_args,
                    args.as_deref(),
                    hint,
                    *name_pos,
                    *pos,
                ),
                None => Err(ArgonError::new(
                    ErrorKind::InvalidGeneric,
                    format!("'{name}' is not a declared enum"),
                )
                .at(*name_pos)),
            },
            Expr::Call { callee, args, pos } => self.compile_call(callee, args, *pos),
            Expr::Input { target, pos } => self.compile_input(target.as_deref(), *pos, true),
            Expr::Array { elements, pos } => self.compile_array_literal(elements, hint, *pos),
            Expr::Map {
                entries,
                explicit,
                pos,
            } => self.compile_map_literal(entries, *explicit, hint, *pos),
            Expr::Index { target, index, pos } => self.compile_index(target, index, *pos),
            Expr::Method {
                target,
                name,
                args,
                pos,
            } => {
                self.variant_hint = hint;
                self.compile_method(target, name, args, *pos)
            }
            Expr::Property { target, name, pos } => {
                self.variant_hint = hint;
                self.compile_property(target, name, *pos)
            }
            Expr::Unary { op, operand, pos } => {
                let operand_type = self.compile_expr(operand)?;
                match op {
                    UnaryOp::Negate => {
                        let base = operand_type.strip_nullable();
                        if !(base.is_any_number() || base == Type::Any) {
                            return Err(ArgonError::invalid_operand("-", operand_type).at(*pos));
                        }
                        self.chunk.emit(Instruction::Negate, *pos);
                        Ok(base)
                    }
                    UnaryOp::Not => {
                        expect_bool(operand_type, "operand of '!'", *pos)?;
                        self.chunk.emit(Instruction::Not, *pos);
                        Ok(Type::Bool)
                    }
                }
            }
            Expr::Await { operand, pos } => {
                if let Some(state) = &self.current_fn {
                    if !state.is_async {
                        let name = state.name.as_deref().map_or_else(
                            || "an anonymous function".to_string(),
                            |name| format!("function '{name}'"),
                        );
                        return Err(ArgonError::new(
                            ErrorKind::InvalidAwait,
                            format!("'await' can only be used in an 'async fn' or at the top level, but {name} is not async"),
                        )
                        .with_help("declare it 'async fn', or call the async function without 'await' to get a Task")
                        .at(*pos));
                    }
                }
                let operand_type = self.compile_expr(operand)?;
                if !matches!(operand_type, Type::Task | Type::Any) {
                    return Err(ArgonError::new(
                        ErrorKind::InvalidAwait,
                        format!("'await' expects a Task (the result of calling an 'async fn'), found {operand_type}"),
                    )
                    .at(*pos));
                }
                self.chunk.emit(Instruction::Await, *pos);
                Ok(Type::Any)
            }
            Expr::If {
                condition,
                then_value,
                else_value,
                pos,
            } => self.compile_if_expression(condition, then_value, else_value, *pos),
            Expr::SafeAccess {
                target,
                name,
                args,
                pos,
            } => self.compile_safe_access(target, name, args.as_deref(), *pos),
            Expr::Binary {
                op,
                left,
                right,
                pos,
            } => {
                if op.is_logical() {
                    return self.compile_logical(*op, left, right, *pos);
                }
                if *op == BinaryOp::Coalesce {
                    return self.compile_coalesce(left, right, *pos);
                }
                let left_type = self.compile_expr(left)?;
                let right_type = self.compile_expr(right)?;
                let result = binary_result_type(*op, left_type, right_type).map_err(|e| e.at(*pos))?;
                let instruction = match op {
                    BinaryOp::Add => Instruction::Add,
                    BinaryOp::Sub => Instruction::Sub,
                    BinaryOp::Mul => Instruction::Mul,
                    BinaryOp::Div => Instruction::Div,
                    BinaryOp::Mod => Instruction::Mod,
                    BinaryOp::Equal => Instruction::Equal,
                    BinaryOp::NotEqual => Instruction::NotEqual,
                    BinaryOp::Greater => Instruction::Greater,
                    BinaryOp::Less => Instruction::Less,
                    BinaryOp::GreaterEqual => Instruction::GreaterEqual,
                    BinaryOp::LessEqual => Instruction::LessEqual,
                    BinaryOp::And | BinaryOp::Or | BinaryOp::Coalesce => {
                        return Err(ArgonError::new(
                            ErrorKind::InvalidBytecode,
                            "internal compiler error: logical operator reached binary lowering",
                        )
                        .at(*pos))
                    }
                };
                let instruction = if *op == BinaryOp::Add
                    && left_type.is_array()
                    && right_type.is_array()
                {
                    Instruction::ArrayConcat
                } else {
                    instruction
                };
                self.chunk.emit(instruction, *pos);
                Ok(result)
            }
        }
    }

    fn compile_if_expression(
        &mut self,
        condition: &Expr,
        then_value: &Expr,
        else_value: &Expr,
        pos: Position,
    ) -> Result<Type> {
        let condition_type = self.compile_expr(condition)?;
        expect_bool(condition_type, "condition of 'if'", condition.position())?;
        let to_else = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
        let mut assigned = HashSet::new();
        collect_assigned_expr(then_value, &mut assigned);
        collect_assigned_expr(else_value, &mut assigned);
        self.forget(&assigned);
        let then_type = self.compile_expr(then_value)?;
        let to_end = self.chunk.emit(Instruction::Jump(0), pos);
        self.patch_jump(to_else)?;
        self.forget(&assigned);
        let else_type = self.compile_expr(else_value)?;
        self.patch_jump(to_end)?;
        self.forget(&assigned);
        Ok(if then_type == else_type { then_type } else { Type::Any })
    }

    fn compile_coalesce(&mut self, left: &Expr, right: &Expr, pos: Position) -> Result<Type> {
        let left_type = self.compile_expr(left)?;
        self.chunk.emit(Instruction::Dup, pos);
        self.chunk.emit(Instruction::Null, pos);
        self.chunk.emit(Instruction::Equal, pos);
        let end = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
        self.chunk.emit(Instruction::Pop, pos);
        let right_type = self.compile_expr(right)?;
        self.patch_jump(end)?;
        let mut assigned = HashSet::new();
        collect_assigned_expr(right, &mut assigned);
        self.forget(&assigned);
        let base = left_type.strip_nullable();
        Ok(if left_type == Type::Null {
            right_type
        } else if base == right_type {
            base
        } else if base == right_type.strip_nullable() {
            right_type
        } else {
            Type::Any
        })
    }

    fn compile_safe_access(
        &mut self,
        target: &Expr,
        name: &str,
        args: Option<&[Expr]>,
        pos: Position,
    ) -> Result<Type> {
        let target_type = self.compile_expr(target)?;
        self.chunk.emit(Instruction::Dup, pos);
        self.chunk.emit(Instruction::Null, pos);
        self.chunk.emit(Instruction::Equal, pos);
        let to_access = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
        let to_end = self.chunk.emit(Instruction::Jump(0), pos);
        self.patch_jump(to_access)?;
        self.safe_counter += 1;
        let hidden = format!("?safe{}", self.safe_counter);
        let slot = self.declare(&hidden, None, target_type.strip_nullable(), pos)?;
        self.chunk.emit(Instruction::StoreLocal(slot), pos);
        let value = Expr::Variable {
            name: hidden,
            pos,
        };
        let access = match args {
            None => Expr::Property {
                target: Box::new(value),
                name: name.to_string(),
                pos,
            },
            Some(args) => Expr::Method {
                target: Box::new(value),
                name: name.to_string(),
                args: args.to_vec(),
                pos,
            },
        };
        let access_type = self.compile_expr(&access)?;
        self.patch_jump(to_end)?;
        Ok(access_type.make_nullable().unwrap_or(Type::Any))
    }

    fn compile_logical(&mut self, op: BinaryOp, left: &Expr, right: &Expr, pos: Position) -> Result<Type> {
        let what = format!("operand of '{}'", op.symbol());
        let left_type = self.compile_expr(left)?;
        expect_bool(left_type, &what, left.position())?;
        self.chunk.emit(Instruction::Dup, pos);
        if op == BinaryOp::Or {
            self.chunk.emit(Instruction::Not, pos);
        }
        let end = self.chunk.emit(Instruction::JumpIfFalse(0), pos);
        self.chunk.emit(Instruction::Pop, pos);
        let right_type = self.compile_expr(right)?;
        expect_bool(right_type, &what, right.position())?;
        if right_type == Type::Any || right_type == Type::Nullable(BaseType::Bool) {
            self.chunk.emit(Instruction::AssertType(Type::Bool), right.position());
        }
        self.patch_jump(end)?;
        let mut assigned = HashSet::new();
        collect_assigned_expr(right, &mut assigned);
        self.forget(&assigned);
        Ok(Type::Bool)
    }

    fn coerce(&mut self, target: Type, actual: Type, pos: Position) -> bool {
        match assignability(target, actual) {
            Assign::Direct => true,
            Assign::Checked => {
                if target.is_map() {
                    self.emit_map_check(target, pos);
                } else if !matches!(target, Type::Named(_) | Type::Param(_)) {
                    self.chunk.emit(Instruction::AssertType(target), pos);
                }
                true
            }
            Assign::Invalid => false,
        }
    }

    fn declare(&mut self, name: &str, declared: Option<Type>, known: Type, pos: Position) -> Result<u32> {
        let slot = u32::try_from(self.variables.len()).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "too many local variables").at(pos)
        })?;
        let key: DeclKey = (name.to_string(), pos.key());
        let boxed = self.boxed_keys.contains(&key);
        self.variables.push(Variable {
            slot,
            declared,
            known: if boxed { declared.unwrap_or(Type::Any) } else { known },
            readonly: false,
            opaque: boxed,
            boxed,
            key: Some(key),
        });
        let index = self.variables.len() - 1;
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Binding::Variable(index));
        }
        Ok(slot)
    }

    fn store_var(&mut self, slot: u32, declaring: bool, pos: Position) {
        let boxed = self.variables.get(slot as usize).map_or(false, |v| v.boxed);
        let instruction = match (boxed, declaring) {
            (false, _) => Instruction::StoreLocal(slot),
            (true, true) => Instruction::NewCell(slot),
            (true, false) => Instruction::StoreCell(slot),
        };
        self.chunk.emit(instruction, pos);
    }

    fn load_var(&mut self, slot: u32, pos: Position) {
        let boxed = self.variables.get(slot as usize).map_or(false, |v| v.boxed);
        self.chunk.emit(
            if boxed { Instruction::LoadCell(slot) } else { Instruction::LoadLocal(slot) },
            pos,
        );
    }

    pub(in crate::compiler) fn static_method(&self, variable: &str, name: &str) -> Option<usize> {
        let Resolved::Variable(index) = self.probe(variable) else {
            return None;
        };
        let variable = &self.variables[index];
        let Type::Named(id) = variable.declared.unwrap_or(variable.known) else {
            return None;
        };
        let owner = crate::ast::generic_types::lookup(id)?.name;
        match self.probe(&format!("{owner}.{name}")) {
            Resolved::Function(function) => Some(function),
            _ => None,
        }
    }

    pub(in crate::compiler) fn has_method(&self, owner: Type, name: &str) -> bool {
        let Type::Named(id) = owner else {
            return false;
        };
        !owner.is_map()
            && crate::ast::generic_types::lookup(id).map_or(false, |reference| {
                matches!(self.probe(&format!("{}.{name}", reference.name)), Resolved::Function(_))
            })
    }

    fn locate(&self, name: &str) -> Located {
        if let Some(binding) = self.scopes.iter().rev().find_map(|scope| scope.get(name)) {
            return match *binding {
                Binding::Variable(index) => Located::Local(index),
                Binding::Function(index) => Located::Function(index),
            };
        }
        for (level, scopes) in self.enclosing.iter().enumerate().rev() {
            if let Some(binding) = scopes.iter().rev().find_map(|scope| scope.get(name)) {
                return match *binding {
                    Binding::Function(index) => Located::Function(index),
                    Binding::Variable(var) => Located::Outer { level, var },
                };
            }
        }
        Located::Missing
    }

    fn probe(&self, name: &str) -> Resolved {
        match self.locate(name) {
            Located::Local(index) => Resolved::Variable(index),
            Located::Function(index) => Resolved::Function(index),
            Located::Outer { .. } => Resolved::Outer,
            Located::Missing => Resolved::Missing,
        }
    }

    fn resolve(&mut self, name: &str) -> Resolved {
        match self.locate(name) {
            Located::Local(index) => Resolved::Variable(index),
            Located::Function(index) => Resolved::Function(index),
            Located::Missing => Resolved::Missing,
            Located::Outer { level, var } => {
                let (declared, readonly, boxed, key) = {
                    let variable = &self.enclosing_vars[level][var];
                    (variable.declared, variable.readonly, variable.boxed, variable.key.clone())
                };
                if !boxed {
                    if let Some(key) = key {
                        self.found_boxed.insert(key);
                    }
                    self.dirty = true;
                }
                for index in 0..self.hoisting.len() {
                    let (key, depth) = self.hoisting[index].clone();
                    if depth >= level && !self.late_fns.contains(&key) {
                        self.found_late.insert(key);
                        self.dirty = true;
                    }
                }
                let current = self.fn_ctx.len() - 1;
                let index = self.capture_index(current, level, var);
                Resolved::Capture { index, declared, readonly }
            }
        }
    }

    fn capture_index(&mut self, level: usize, owner: usize, var: usize) -> usize {
        if let Some(&index) = self.fn_ctx[level].lookup.get(&(owner, var)) {
            return index;
        }
        let source = if level == owner + 1 {
            CaptureSource::Local(self.enclosing_vars[owner][var].slot)
        } else {
            CaptureSource::Capture(self.capture_index(level - 1, owner, var) as u32)
        };
        let ctx = &mut self.fn_ctx[level];
        let index = ctx.captures.len();
        ctx.captures.push(source);
        ctx.lookup.insert((owner, var), index);
        index
    }

    fn note_missing(&mut self, name: &str) {
        if self.current_fn.is_none() {
            return;
        }
        let Some(mark) = self
            .pending_names
            .iter()
            .rev()
            .find(|(names, _)| names.contains(name))
            .map(|(_, mark)| *mark)
        else {
            return;
        };
        for index in mark..self.hoisting.len() {
            let key = self.hoisting[index].0.clone();
            if !self.late_fns.contains(&key) {
                self.found_late.insert(key);
                self.dirty = true;
            }
        }
    }

    fn forget(&mut self, names: &HashSet<String>) {
        for name in names {
            if let Resolved::Variable(index) = self.probe(name) {
                if self.variables[index].declared.is_none() {
                    self.variables[index].known = Type::Any;
                }
            }
        }
    }

    fn patch_jump(&mut self, at: usize) -> Result<()> {
        let distance = self.chunk.code.len() - (at + 1);
        let offset = u32::try_from(distance).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "jump distance too large")
                .at(self.chunk.position_at(at))
        })?;
        self.chunk.code[at] = match self.chunk.code[at] {
            Instruction::Jump(_) => Instruction::Jump(offset),
            Instruction::JumpIfFalse(_) => Instruction::JumpIfFalse(offset),
            Instruction::TryEnter(_) => Instruction::TryEnter(offset),
            _ => {
                return Err(ArgonError::new(
                    ErrorKind::InvalidBytecode,
                    "internal compiler error: patching a non-jump instruction",
                ))
            }
        };
        Ok(())
    }

    fn emit_loop(&mut self, target: usize, pos: Position) -> Result<()> {
        let distance = self.chunk.code.len() + 1 - target;
        let offset = u32::try_from(distance).map_err(|_| {
            ArgonError::new(ErrorKind::InvalidBytecode, "loop body too large").at(pos)
        })?;
        self.chunk.emit(Instruction::Loop(offset), pos);
        Ok(())
    }
}

pub(super) fn undefined_variable(name: &str, pos: Position) -> ArgonError {
    ArgonError::new(
        ErrorKind::UndefinedVariable,
        format!("undefined variable '{name}'"),
    )
    .at(pos)
}

fn literal_type(literal: &Literal) -> Type {
    match literal {
        Literal::Null => Type::Null,
        Literal::Int(_) => Type::Int,
        Literal::Float(_) => Type::Float,
        Literal::Num(kind, _) => kind.to_type(),
        Literal::Str(_) => Type::String,
        Literal::Bool(_) => Type::Bool,
    }
}

fn expect_bool(ty: Type, what: &str, pos: Position) -> Result<()> {
    match ty.strip_nullable() {
        Type::Bool | Type::Any => Ok(()),
        _ => Err(ArgonError::new(
            ErrorKind::TypeMismatch,
            format!("{what} must be Bool, found {ty}"),
        )
        .at(pos)),
    }
}

fn binary_result_type(op: BinaryOp, original_left: Type, original_right: Type) -> Result<Type> {
    if op.is_equality() {
        return Ok(Type::Bool);
    }
    let invalid = || ArgonError::invalid_operands(op.symbol(), original_left, original_right);
    let left = original_left.strip_nullable();
    let right = original_right.strip_nullable();
    let can_be = |ty: Type| match op {
        _ if op.is_arithmetic() && op != BinaryOp::Add => ty.is_any_number(),
        BinaryOp::Add => ty.is_any_number() || ty == Type::String || ty.is_array(),
        _ => ty.is_any_number() || ty == Type::String,
    };
    match (left, right) {
        (l, r) if l.is_array() && r.is_array() => match (op, l, r) {
            (BinaryOp::Add, Type::ArrayOf(a), Type::ArrayOf(b)) if a != b => Err(invalid()),
            (BinaryOp::Add, Type::ArrayOf(a), _) | (BinaryOp::Add, _, Type::ArrayOf(a)) => {
                Ok(Type::ArrayOf(a))
            }
            (BinaryOp::Add, _, _) => Ok(Type::Array),
            _ => Err(invalid()),
        },
        (Type::Any, Type::Any) => Ok(if op.is_ordering() { Type::Bool } else { Type::Any }),
        (Type::Any, known) => {
            if can_be(known) || (op == BinaryOp::Add && known == Type::Bool) {
                Ok(if op.is_ordering() { Type::Bool } else { Type::Any })
            } else {
                Err(invalid())
            }
        }
        (known, Type::Any) => {
            if can_be(known) {
                Ok(if op.is_ordering() { Type::Bool } else { Type::Any })
            } else {
                Err(invalid())
            }
        }
        (Type::String, Type::String) if op == BinaryOp::Add => Ok(Type::String),
        (Type::String, Type::Int | Type::Float | Type::Bool) if op == BinaryOp::Add => {
            Ok(Type::String)
        }
        (Type::String, long) if op == BinaryOp::Add && long.is_long_number() => Ok(Type::String),
        (l, r) if l.is_any_number() && r.is_any_number() && (l.is_long_number() || r.is_long_number()) => {
            if op.is_ordering() {
                Ok(Type::Bool)
            } else {
                crate::numeric::promote_types(l, r)
                    .ok_or_else(|| crate::numeric::mixing_error(op.symbol(), l, r))
            }
        }
        (Type::String, Type::String) if op.is_ordering() => Ok(Type::Bool),
        (l, r) if l.is_numeric() && r.is_numeric() => {
            if op.is_ordering() {
                Ok(Type::Bool)
            } else if l == Type::Int && r == Type::Int {
                Ok(Type::Int)
            } else {
                Ok(Type::Float)
            }
        }
        _ => Err(invalid()),
    }
}

fn merge_return_types(a: Type, b: Type) -> Option<Type> {
    if a == b {
        return Some(a);
    }
    if a == Type::Any || b == Type::Any {
        return Some(Type::Any);
    }
    match (a, b) {
        (Type::Null, other) | (other, Type::Null) => Some(match other {
            Type::Nullable(_) => other,
            scalar => scalar.make_nullable().unwrap_or(Type::Any),
        }),
        (Type::Nullable(base), other) | (other, Type::Nullable(base)) if other == base.to_type() => {
            Some(Type::Nullable(base))
        }
        (x, y) if x.is_array() && y.is_array() => Some(Type::Array),
        (x, y) if x.is_map() && y.is_map() => {
            let ((key_x, value_x), (key_y, value_y)) = (x.map_parts()?, y.map_parts()?);
            let common = |a: Type, b: Type| if a == b { a } else { Type::Any };
            Some(Type::map_of(common(key_x, key_y), common(value_x, value_y)))
        }
        _ => None,
    }
}

fn block_returns(statements: &[Stmt]) -> bool {
    statements.iter().any(statement_returns)
}

fn statement_returns(statement: &Stmt) -> bool {
    match statement {
        Stmt::Return { .. } => true,
        Stmt::Raise { .. } => true,
        Stmt::Block { body, .. } => block_returns(body),
        Stmt::Contain { node } => contain::contain_returns(node),
        Stmt::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } => block_returns(then_branch) && block_returns(else_branch),
        Stmt::While {
            condition:
                Expr::Literal {
                    value: Literal::Bool(true),
                    ..
                },
            body,
            ..
        } => !contains_break(body),
        Stmt::Switch { node } => {
            node.default
                .as_ref()
                .map_or(false, |default| body_returns(&default.body))
                && node.arms.iter().all(|arm| body_returns(&arm.body))
        }
        _ => false,
    }
}

fn contains_break(statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| match statement {
        Stmt::Break { .. } => true,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => contains_break(then_branch) || else_branch.as_deref().map_or(false, contains_break),
        Stmt::Block { body, .. } => contains_break(body),
        Stmt::Contain { node } => {
            contains_break(&node.body)
                || node.handlers.iter().any(|handler| contains_break(&handler.body))
        }
        Stmt::Switch { node } => {
            node.arms.iter().any(|arm| body_contains_break(&arm.body))
                || node
                    .default
                    .as_ref()
                    .map_or(false, |default| body_contains_break(&default.body))
        }
        _ => false,
    })
}

fn body_contains_break(body: &SwitchBody) -> bool {
    match body {
        SwitchBody::Block(statements) => contains_break(statements),
        SwitchBody::Stmt(statement) => contains_break(std::slice::from_ref(&**statement)),
        SwitchBody::Expr(_) => false,
    }
}

fn body_returns(body: &SwitchBody) -> bool {
    match body {
        SwitchBody::Block(statements) => block_returns(statements),
        SwitchBody::Stmt(statement) => statement_returns(statement),
        SwitchBody::Expr(_) => false,
    }
}

fn collect_assigned(statements: &[Stmt], out: &mut HashSet<String>) {
    for statement in statements {
        match statement {
            Stmt::Assign { name, value, .. } => {
                out.insert(name.clone());
                collect_assigned_expr(value, out);
            }
            Stmt::Let { init, .. } => {
                if let Some(init) = init {
                    collect_assigned_expr(init, out);
                }
            }
            Stmt::Out { args, .. } | Stmt::Outln { args, .. } => {
                for arg in args {
                    collect_assigned_expr(arg, out);
                }
            }
            Stmt::Input { target, .. } => {
                if let Some(name) = target {
                    out.insert(name.clone());
                }
            }
            Stmt::IndexAssign {
                target,
                index,
                value,
                ..
            } => {
                collect_assigned_expr(target, out);
                collect_assigned_expr(index, out);
                collect_assigned_expr(value, out);
            }
            Stmt::Expr { expr, .. } => collect_assigned_expr(expr, out),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    collect_assigned_expr(value, out);
                }
            }
            Stmt::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                collect_assigned_expr(condition, out);
                collect_assigned(then_branch, out);
                if let Some(branch) = else_branch {
                    collect_assigned(branch, out);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                collect_assigned_expr(condition, out);
                collect_assigned(body, out);
            }
            Stmt::Switch { node } => switch::collect_assigned_switch(node, out),
            Stmt::Contain { node } => contain::collect_assigned_contain(node, out),
            Stmt::FieldAssign { target, value, .. } => {
                collect_assigned_expr(target, out);
                collect_assigned_expr(value, out);
            }
            Stmt::Defer { body, .. } | Stmt::Block { body, .. } => collect_assigned(body, out),
            Stmt::Struct(_) | Stmt::Enum(_) => {}
            Stmt::Raise { message, code, .. } => {
                collect_assigned_expr(message, out);
                if let Some(code) = code {
                    collect_assigned_expr(code, out);
                }
            }
            Stmt::For { kind, body, .. } => {
                match kind {
                    ForKind::Range {
                        start, end, step, ..
                    } => {
                        collect_assigned_expr(start, out);
                        collect_assigned_expr(end, out);
                        if let Some(step) = step {
                            collect_assigned_expr(step, out);
                        }
                    }
                    ForKind::Each { iterable } => collect_assigned_expr(iterable, out),
                }
                collect_assigned(body, out);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Function(_) => {}
            Stmt::Import(_) | Stmt::Export(_) => {}
        }
    }
}

fn collect_assigned_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Input {
            target: Some(name), ..
        } => {
            out.insert(name.clone());
        }
        Expr::Unary { operand, .. } | Expr::Await { operand, .. } => collect_assigned_expr(operand, out),
        Expr::Binary { left, right, .. } => {
            collect_assigned_expr(left, out);
            collect_assigned_expr(right, out);
        }
        Expr::Array { elements, .. } => {
            for element in elements {
                collect_assigned_expr(element, out);
            }
        }
        Expr::Map { entries, .. } => {
            for entry in entries {
                collect_assigned_expr(&entry.key, out);
                collect_assigned_expr(&entry.value, out);
            }
        }
        Expr::Index { target, index, .. } => {
            collect_assigned_expr(target, out);
            collect_assigned_expr(index, out);
        }
        Expr::Method { target, args, .. } => {
            collect_assigned_expr(target, out);
            for arg in args {
                collect_assigned_expr(arg, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            collect_assigned_expr(callee, out);
            for arg in args {
                collect_assigned_expr(arg, out);
            }
        }
        Expr::Property { target, .. } => collect_assigned_expr(target, out),
        Expr::If {
            condition,
            then_value,
            else_value,
            ..
        } => {
            collect_assigned_expr(condition, out);
            collect_assigned_expr(then_value, out);
            collect_assigned_expr(else_value, out);
        }
        Expr::SafeAccess { target, args, .. } => {
            collect_assigned_expr(target, out);
            for arg in args.iter().flatten() {
                collect_assigned_expr(arg, out);
            }
        }
        Expr::Switch { node } => switch::collect_assigned_switch(node, out),
        Expr::GenericCall { args, .. } => {
            for arg in args {
                collect_assigned_expr(arg, out);
            }
        }
        Expr::GenericVariant { args, .. } => {
            for arg in args.iter().flatten() {
                collect_assigned_expr(arg, out);
            }
        }
        Expr::Function { .. }
        | Expr::Literal { .. }
        | Expr::Variable { .. }
        | Expr::Input { target: None, .. } => {}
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
