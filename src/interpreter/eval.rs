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

use super::scope::{Resolved, Scope};
use super::Interpreter;
use crate::ast::{BinaryOp, Expr, Literal, Type, UnaryOp};
use crate::errors::{ArgonError, ErrorKind, Position, Result};
use super::{EnumRt, StructRt};
use crate::builtin_modules as native;
use crate::builtins::{Builtin, Method};
use crate::vm::operations as ops;
use crate::vm::{arrays, builtins, io, maps, Closure, Value};
use std::io::{BufRead, Write};
use std::rc::Rc;

impl<'p, 'io, W: Write, R: BufRead> Interpreter<'p, 'io, W, R> {
    pub(super) fn eval(&mut self, expr: &'p Expr, scope: &Rc<Scope>) -> Result<Value> {
        self.eval_hint(expr, scope, None)
    }

    pub(super) fn eval_hint(
        &mut self,
        expr: &'p Expr,
        scope: &Rc<Scope>,
        hint: Option<Type>,
    ) -> Result<Value> {
        let value = self.eval_node(expr, scope, hint)?;
        if let Some(expected) = self.analysis.map_checks.get(&expr.position().key()) {
            maps::assert_type(&value, *expected).map_err(|e| e.at(expr.position()))?;
        }
        Ok(value)
    }

    fn eval_node(
        &mut self,
        expr: &'p Expr,
        scope: &Rc<Scope>,
        hint: Option<Type>,
    ) -> Result<Value> {
        match expr {
            Expr::Literal { value, .. } => Ok(match value {
                Literal::Null => Value::Null,
                Literal::Int(n) => Value::Int(*n),
                Literal::Float(n) => Value::Float(*n),
                Literal::Num(kind, text) => Value::from_literal_number(*kind, text),
                Literal::Str(s) => Value::Str(Rc::from(s.as_str())),
                Literal::Bool(b) => Value::Bool(*b),
            }),
            Expr::Variable { name, pos } => match scope.resolve(name) {
                Resolved::Variable(holder) => {
                    if !holder.is_initialized(name) {
                        return Err(uninitialized(*pos));
                    }
                    holder.get(name).ok_or_else(|| undefined(name, *pos))
                }
                Resolved::Function(id) => Ok(self.function_value(id)),
                Resolved::Missing => Err(undefined(name, *pos)),
            },
            Expr::Function { decl } => {
                let id = self.intern(decl, scope);
                Ok(self.function_value(id))
            }
            Expr::Call { callee, args, pos } => self.eval_call(callee, args, scope, *pos),
            Expr::Input { target, pos } => {
                let line = io::read_line(self.out, self.input).map_err(|e| e.at(*pos))?;
                if let Some(name) = target {
                    self.store(name, line.clone(), scope, *pos)?;
                }
                Ok(line)
            }
            Expr::Array { elements, pos } => {
                let mut items = Vec::with_capacity(elements.len());
                for element in elements {
                    items.push(self.eval(element, scope)?);
                }
                let elem = match self.analysis.literals.get(&pos.key()).copied().or(hint) {
                    Some(Type::ArrayOf(base)) => Some(base),
                    _ => None,
                };
                arrays::build(items, elem).map_err(|e| e.at(*pos))
            }
            Expr::Map { entries, pos, .. } => {
                let ty = self
                    .analysis
                    .literals
                    .get(&pos.key())
                    .copied()
                    .unwrap_or_else(|| Type::map_of(Type::ERASED, Type::ERASED));
                let map = maps::new(ty);
                for entry in entries {
                    let key = self.eval(&entry.key, scope)?;
                    let value = self.eval(&entry.value, scope)?;
                    arrays::set(&map, &key, value).map_err(|e| e.at(entry.pos))?;
                }
                Ok(map)
            }
            Expr::Index { target, index, pos } => {
                let array = self.eval(target, scope)?;
                let index = self.eval(index, scope)?;
                arrays::get(&array, &index).map_err(|e| e.at(*pos))
            }
            Expr::Method {
                target,
                name,
                args,
                pos,
            } => {
                if let Some(def) = self.enum_named(target, scope) {
                    return self.construct_variant(&def, name, &[], Some(args), scope);
                }
                let array = self.eval(target, scope)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, scope)?);
                }
                self.array_method(&array, name, values, scope, *pos)
            }
            Expr::Switch { node } => self.eval_switch(node, scope),
            Expr::If {
                condition,
                then_value,
                else_value,
                pos,
            } => {
                let value = self.eval(condition, scope)?;
                if ops::expect_bool(&value, "condition").map_err(|e| e.at(*pos))? {
                    self.eval(then_value, scope)
                } else {
                    self.eval(else_value, scope)
                }
            }
            Expr::SafeAccess {
                target,
                name,
                args,
                pos,
            } => {
                let value = self.eval(target, scope)?;
                if matches!(value, Value::Null) {
                    return Ok(Value::Null);
                }
                match args {
                    None => builtins::read_property(&value, name).map_err(|e| e.at(*pos)),
                    Some(args) => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval(arg, scope)?);
                        }
                        self.array_method(&value, name, values, scope, *pos)
                    }
                }
            }
            Expr::Property { target, name, pos } => {
                if let Some(def) = self.enum_named(target, scope) {
                    return self.construct_variant(&def, name, &[], None, scope);
                }
                let value = self.eval(target, scope)?;
                builtins::read_property(&value, name).map_err(|e| e.at(*pos))
            }
            Expr::GenericCall {
                name,
                type_args,
                args,
                name_pos,
                pos,
            } => self.eval_generic_call(name, type_args, args, scope, *name_pos, *pos),
            Expr::GenericVariant {
                name,
                type_args,
                variant,
                args,
                ..
            } => match self.enums.get(name.as_str()).cloned() {
                Some(def) => self.construct_variant(&def, variant, type_args, args.as_deref(), scope),
                None => Ok(Value::Null),
            },
            Expr::Await { operand, pos } => {
                let value = self.eval(operand, scope)?;
                self.await_value(value, *pos)
            }
            Expr::Unary { op, operand, pos } => {
                let value = self.eval(operand, scope)?;
                match op {
                    UnaryOp::Negate => ops::negate(&value),
                    UnaryOp::Not => ops::not(&value),
                }
                .map_err(|e| e.at(*pos))
            }
            Expr::Binary {
                op,
                left,
                right,
                pos,
            } => {
                if op.is_logical() {
                    return self.eval_logical(*op, left, right, scope, *pos);
                }
                if *op == BinaryOp::Coalesce {
                    let l = self.eval(left, scope)?;
                    if !matches!(l, Value::Null) {
                        return Ok(l);
                    }
                    return self.eval(right, scope);
                }
                let l = self.eval(left, scope)?;
                let r = self.eval(right, scope)?;
                let result = match op {
                    BinaryOp::Add => ops::add(&l, &r),
                    BinaryOp::Sub => ops::sub(&l, &r),
                    BinaryOp::Mul => ops::mul(&l, &r),
                    BinaryOp::Div => ops::div(&l, &r),
                    BinaryOp::Mod => ops::rem(&l, &r),
                    BinaryOp::Equal => Ok(ops::equal(&l, &r)),
                    BinaryOp::NotEqual => Ok(ops::not_equal(&l, &r)),
                    BinaryOp::Greater => ops::greater(&l, &r),
                    BinaryOp::Less => ops::less(&l, &r),
                    BinaryOp::GreaterEqual => ops::greater_equal(&l, &r),
                    BinaryOp::LessEqual => ops::less_equal(&l, &r),
                    BinaryOp::And | BinaryOp::Or | BinaryOp::Coalesce => unreachable_logical(),
                };
                result.map_err(|e| e.at(*pos))
            }
        }
    }

    pub(super) fn function_value(&self, id: usize) -> Value {
        let name = self.funcs[id].decl.name.as_deref();
        Value::Function(Closure::new_ref(id, name))
    }

    fn eval_logical(
        &mut self,
        op: BinaryOp,
        left: &'p Expr,
        right: &'p Expr,
        scope: &Rc<Scope>,
        pos: Position,
    ) -> Result<Value> {
        let l = self.eval(left, scope)?;
        let decisive = match op {
            BinaryOp::And => ops::expect_bool(&l, "condition").map(|b| !b),
            _ => ops::not(&l).and_then(|negated| ops::expect_bool(&negated, "condition").map(|b| !b)),
        }
        .map_err(|e| e.at(pos))?;
        if decisive {
            return Ok(l);
        }
        let r = self.eval(right, scope)?;
        ops::type_assertion(&r, Type::Bool).map_err(|e| e.at(right.position()))?;
        Ok(r)
    }

    fn array_method(
        &mut self,
        array: &Value,
        name: &str,
        args: Vec<Value>,
        scope: &Rc<Scope>,
        pos: Position,
    ) -> Result<Value> {
        if matches!(array, Value::Struct(_) | Value::Enum(_)) {
            return self.member_call(array, name, args, scope, pos);
        }
        let first = args.first().cloned().unwrap_or(Value::Null);
        let result = match name {
            "push" => arrays::push(array, first).map(|()| Value::Null),
            "pop" => arrays::pop(array),
            "remove" => arrays::remove(array, &first),
            "clear" => arrays::clear(array).map(|()| Value::Null),
            other => match Method::from_name(other) {
                Some(method) => builtins::call_method(method, array, args),
                None => {
                    let field = builtins::read_property(array, other).map_err(|e| e.at(pos))?;
                    return self.call(&field, args, pos);
                }
            },
        };
        result.map_err(|e| e.at(pos))
    }

    fn member_call(
        &mut self,
        receiver: &Value,
        name: &str,
        args: Vec<Value>,
        scope: &Rc<Scope>,
        pos: Position,
    ) -> Result<Value> {
        let owner = match receiver {
            Value::Struct(data) => {
                if let Some(index) = data.field_index(name) {
                    let field = data.fields.borrow()[index].clone();
                    return self.call(&field, args, pos);
                }
                data.name.to_string()
            }
            Value::Enum(data) => data.name.to_string(),
            _ => return Err(builtins::no_member(receiver, name).at(pos)),
        };
        let key = format!("{owner}.{name}");
        let method = match scope.resolve(&key) {
            Resolved::Function(id) => Some(self.function_value(id)),
            Resolved::Variable(holder) => holder.get(&key),
            Resolved::Missing => None,
        };
        let Some(method) = method else {
            return Err(builtins::no_member(receiver, name).at(pos));
        };
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(receiver.clone());
        all.extend(args);
        self.call(&method, all, pos)
    }

    fn enum_named(&self, target: &Expr, scope: &Rc<Scope>) -> Option<EnumRt> {
        let Expr::Variable { name, .. } = target else {
            return None;
        };
        if !matches!(scope.resolve(name), Resolved::Missing) {
            return None;
        }
        self.enums.get(name.as_str()).cloned()
    }

    fn assert_declared(declared: Type, explicit: &[Type], value: &Value, pos: Position) -> Result<()> {
        let ty = match declared {
            Type::Param(index) => explicit.get(index as usize).copied().unwrap_or(Type::Any),
            other => other,
        };
        if matches!(ty, Type::Int | Type::Float | Type::String | Type::Bool) {
            ops::type_assertion(value, ty).map_err(|e| e.at(pos))?;
        }
        Ok(())
    }

    fn construct_struct(
        &mut self,
        def: &StructRt,
        explicit: &[Type],
        args: &'p [Expr],
        scope: &Rc<Scope>,
    ) -> Result<Value> {
        let mut values = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            let declared = def.field_types.get(index).copied().unwrap_or(Type::Any);
            let hint = Some(declared).filter(|t| t.is_array());
            let value = self.eval_hint(arg, scope, hint)?;
            Self::assert_declared(declared, explicit, &value, arg.position())?;
            values.push(value);
        }
        Ok(builtins::new_struct(
            def.def,
            Rc::clone(&def.name),
            Rc::clone(&def.names),
            values,
        ))
    }

    fn construct_variant(
        &mut self,
        def: &EnumRt,
        variant: &str,
        explicit: &[Type],
        args: Option<&'p [Expr]>,
        scope: &Rc<Scope>,
    ) -> Result<Value> {
        let Some(index) = def.variants.iter().position(|(name, _)| &**name == variant) else {
            return Ok(Value::Null);
        };
        let payload_types = &def.variants[index].1;
        let mut payload = Vec::new();
        for (position, arg) in args.unwrap_or(&[]).iter().enumerate() {
            let declared = payload_types.get(position).copied().unwrap_or(Type::Any);
            let hint = Some(declared).filter(|t| t.is_array());
            let value = self.eval_hint(arg, scope, hint)?;
            Self::assert_declared(declared, explicit, &value, arg.position())?;
            payload.push(value);
        }
        Ok(builtins::new_variant(
            def.def,
            index as u32,
            Rc::clone(&def.name),
            Rc::clone(&def.variants[index].0),
            payload,
        ))
    }

    fn eval_generic_call(
        &mut self,
        name: &str,
        type_args: &[Type],
        args: &'p [Expr],
        scope: &Rc<Scope>,
        _name_pos: Position,
        pos: Position,
    ) -> Result<Value> {
        match scope.resolve(name) {
            Resolved::Function(id) => {
                let function = self.function_value(id);
                let decl = self.funcs[id].decl;
                let mut values = Vec::with_capacity(args.len());
                for (index, arg) in args.iter().enumerate() {
                    let hint = decl
                        .params
                        .get(index)
                        .and_then(|param| param.ty)
                        .filter(|t| *t != Type::Any && !matches!(t, Type::Param(_) | Type::Named(_)));
                    values.push(self.eval_hint(arg, scope, hint)?);
                }
                self.call(&function, values, pos)
            }
            _ => match self.structs.get(name).cloned() {
                Some(def) => self.construct_struct(&def, type_args, args, scope),
                None => Ok(Value::Null),
            },
        }
    }

    fn eval_call(
        &mut self,
        callee: &'p Expr,
        args: &'p [Expr],
        scope: &Rc<Scope>,
        pos: Position,
    ) -> Result<Value> {
        if let Expr::Variable { name, pos: name_pos } = callee {
            if matches!(scope.resolve(name), Resolved::Missing) {
                if let Some(def) = self.structs.get(name.as_str()).cloned() {
                    return self.construct_struct(&def, &[], args, scope);
                }
                if let Some(function) = native::lookup_function(name) {
                    let mut values = Vec::with_capacity(args.len());
                    for arg in args {
                        values.push(self.eval(arg, scope)?);
                    }
                    let mut context = native::NativeContext { out: &mut *self.out };
                    return native::call(function.id, &values, &mut context)
                        .map_err(|e| e.at(*name_pos));
                }
                if let Some(builtin) = Builtin::from_name(name) {
                    let mut values = Vec::with_capacity(args.len());
                    for arg in args {
                        values.push(self.eval(arg, scope)?);
                    }
                    if builtin == Builtin::Flush {
                        self.out.flush().map_err(|e| ArgonError::from(e).at(*name_pos))?;
                    }
                    return builtins::call_builtin(builtin, values).map_err(|e| e.at(*name_pos));
                }
            }
        }
        let direct = match callee {
            Expr::Variable { name, .. } => match scope.resolve(name) {
                Resolved::Function(id) => Some(id),
                _ => None,
            },
            _ => None,
        };
        let (function, decl) = match direct {
            Some(id) => (self.function_value(id), Some(self.funcs[id].decl)),
            None => (self.eval(callee, scope)?, None),
        };
        let mut values = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            let hint = decl
                .and_then(|d| d.params.get(index))
                .and_then(|param| param.ty)
                .filter(|t| *t != Type::Any);
            values.push(self.eval_hint(arg, scope, hint)?);
        }
        self.call(&function, values, pos)
    }
}

fn undefined(name: &str, pos: Position) -> ArgonError {
    ArgonError::new(
        ErrorKind::UndefinedVariable,
        format!("undefined variable '{name}'"),
    )
    .at(pos)
}

fn unreachable_logical() -> Result<Value> {
    Err(ArgonError::new(
        ErrorKind::InvalidOperation,
        "internal error: logical operator reached the arithmetic path",
    ))
}

fn uninitialized(pos: Position) -> ArgonError {
    ArgonError::new(
        ErrorKind::UndefinedVariable,
        "variable is used before it is initialized (a function that uses variables of its \
         surroundings can only be called after its declaration has run)",
    )
    .at(pos)
}
