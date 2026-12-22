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

use crate::ast::Type;
use crate::vm::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    static NEXT_SEQ: Cell<u64> = const { Cell::new(1) };
}

fn take_seq() -> u64 {
    NEXT_SEQ.with(|next| {
        let seq = next.get();
        next.set(seq + 1);
        seq
    })
}

pub(super) fn current_seq() -> u64 {
    NEXT_SEQ.with(Cell::get)
}

pub(super) struct Variable {
    pub declared: Option<Type>,
    pub value: Value,
    pub init: bool,
    pub seq: u64,
}

pub(super) struct Scope {
    vars: RefCell<HashMap<String, Variable>>,
    funcs: RefCell<HashMap<String, usize>>,
    parent: Option<Rc<Scope>>,
    boundary: bool,
    limit: u64,
}

pub(super) enum Resolved {
    Variable(Rc<Scope>),
    Function(usize),
    Missing,
}

impl Scope {
    fn make(parent: Option<Rc<Scope>>, boundary: bool, limit: u64) -> Rc<Scope> {
        Rc::new(Scope {
            vars: RefCell::new(HashMap::new()),
            funcs: RefCell::new(HashMap::new()),
            parent,
            boundary,
            limit,
        })
    }

    pub fn root() -> Rc<Scope> {
        Scope::make(None, false, 0)
    }

    pub fn child(parent: &Rc<Scope>) -> Rc<Scope> {
        Scope::make(Some(Rc::clone(parent)), false, 0)
    }

    pub fn function_root(parent: Rc<Scope>, limit: u64) -> Rc<Scope> {
        Scope::make(Some(parent), true, limit)
    }

    pub fn define_variable(&self, name: &str, declared: Option<Type>, value: Value) {
        self.vars.borrow_mut().insert(
            name.to_string(),
            Variable {
                declared,
                value,
                init: true,
                seq: take_seq(),
            },
        );
    }

    pub fn define_uninitialized(&self, name: &str, declared: Option<Type>) {
        self.vars.borrow_mut().insert(
            name.to_string(),
            Variable {
                declared,
                value: Value::Null,
                init: false,
                seq: take_seq(),
            },
        );
    }

    pub fn is_initialized(&self, name: &str) -> bool {
        self.vars.borrow().get(name).map_or(false, |v| v.init)
    }

    pub fn define_function(&self, name: &str, id: usize) {
        self.funcs.borrow_mut().insert(name.to_string(), id);
    }

    pub fn resolve(self: &Rc<Scope>, name: &str) -> Resolved {
        let mut current = Some(Rc::clone(self));
        let mut limit = u64::MAX;
        while let Some(scope) = current {
            let visible = scope.vars.borrow().get(name).map_or(false, |v| v.seq < limit);
            if visible {
                return Resolved::Variable(scope);
            }
            if let Some(&id) = scope.funcs.borrow().get(name) {
                return Resolved::Function(id);
            }
            if scope.boundary {
                limit = limit.min(scope.limit);
            }
            current = scope.parent.clone();
        }
        Resolved::Missing
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        self.vars.borrow().get(name).map(|v| v.value.clone())
    }

    pub fn declared_type(&self, name: &str) -> Option<Type> {
        self.vars.borrow().get(name).and_then(|v| v.declared)
    }

    pub fn set(&self, name: &str, value: Value) {
        if let Some(variable) = self.vars.borrow_mut().get_mut(name) {
            variable.value = value;
            variable.init = true;
        }
    }
}
