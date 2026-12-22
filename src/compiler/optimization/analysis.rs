//! Forward data-flow analysis (what each local and stack entry is known to hold) and the small
//! facts about instructions that the transformation passes share.

use super::ir::{Inst, Unit};
use crate::ast::Type;
use crate::compiler::{Constant, ConstantPool, Instruction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Int,
    Float,
    Bool,
    Str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Val {
    /// Not assigned on any path seen so far.
    Undef,
    /// Exactly this pool constant.
    Const(u32),
    Null,
    /// The non-capturing function with this index.
    Func(u32),
    /// Some value of a scalar type.
    Of(Kind),
    Any,
}

impl Val {
    pub fn kind(self, pool: &ConstantPool) -> Option<Kind> {
        match self {
            Val::Of(kind) => Some(kind),
            Val::Const(index) => match pool.get(index)? {
                Constant::Int(_) => Some(Kind::Int),
                Constant::Float(_) => Some(Kind::Float),
                Constant::Bool(_) => Some(Kind::Bool),
                Constant::Str(_) => Some(Kind::Str),
                Constant::Num(..) => None,
            },
            _ => None,
        }
    }

    /// True when the value holds no reference to a container.
    pub fn is_scalar(self) -> bool {
        matches!(self, Val::Undef | Val::Const(_) | Val::Null | Val::Of(_))
    }

    fn join(self, other: Val, pool: &ConstantPool) -> Val {
        match (self, other) {
            (a, b) if a == b => a,
            (Val::Undef, x) | (x, Val::Undef) => x,
            (a, b) => match (a.kind(pool), b.kind(pool)) {
                (Some(x), Some(y)) if x == y => Val::Of(x),
                _ => Val::Any,
            },
        }
    }
}

pub fn kind_of_type(ty: Type) -> Option<Kind> {
    match ty {
        Type::Int => Some(Kind::Int),
        Type::Float => Some(Kind::Float),
        Type::Bool => Some(Kind::Bool),
        Type::String => Some(Kind::Str),
        _ => None,
    }
}

pub fn is_binary(op: Instruction) -> bool {
    use Instruction::*;
    matches!(
        op,
        Add | Sub | Mul | Div | Mod | Equal | NotEqual | Greater | Less | GreaterEqual
            | LessEqual | And | Or
    )
}

/// Type of a binary operation's result, given that it did not raise.
pub fn binary_kind(op: Instruction, a: Option<Kind>, b: Option<Kind>) -> Option<Kind> {
    use Instruction::*;
    match op {
        Equal | NotEqual | Greater | Less | GreaterEqual | LessEqual | And | Or => Some(Kind::Bool),
        Add | Sub | Mul | Div | Mod => match (a?, b?) {
            (Kind::Int, Kind::Int) => Some(Kind::Int),
            (Kind::Float, Kind::Float) | (Kind::Int, Kind::Float) | (Kind::Float, Kind::Int) => {
                Some(Kind::Float)
            }
            (Kind::Str, Kind::Str) if op == Add => Some(Kind::Str),
            _ => None,
        },
        _ => None,
    }
}

/// First slot of the three-slot group a loop instruction works on.
pub fn loop_slot(op: Instruction) -> Option<u32> {
    use Instruction::*;
    match op {
        ForInit(s) | ForNext(s) | IterTest(s) | IterEntry(s) => Some(s),
        ForTest(o) | IterInit(o) => Some(o >> 1),
        _ => None,
    }
}

/// Local slots an instruction may assign.
pub fn written_slots(op: Instruction) -> Vec<u32> {
    use Instruction::*;
    match op {
        StoreLocal(s) | NewCell(s) | NewEmptyCell(s) | BoxLocal(s) => vec![s],
        ForInit(s) | ForNext(s) => vec![s, s + 1, s + 2],
        IterInit(o) => vec![o >> 1, (o >> 1) + 1, (o >> 1) + 2],
        _ => Vec::new(),
    }
}

/// Local slots an instruction reads.
pub fn read_slots(op: Instruction) -> Vec<u32> {
    use Instruction::*;
    match op {
        LoadLocal(s) | BoxLocal(s) | LoadCell(s) | StoreCell(s) | PushCell(s) => vec![s],
        _ => loop_slot(op).map_or_else(Vec::new, |s| vec![s, s + 1, s + 2]),
    }
}

/// Abstract machine state at one point inside a block. `stack` holds only the entries pushed
/// since the block began (or since the last instruction the analysis does not model).
pub struct State {
    pub locals: Vec<Val>,
    pub stack: Vec<Val>,
}

impl State {
    pub fn pop(&mut self) -> Val {
        self.stack.pop().unwrap_or(Val::Any)
    }

    pub fn step(&mut self, inst: &Inst, pool: &ConstantPool) {
        use Instruction::*;
        match inst.op {
            Constant(c) => self.stack.push(Val::Const(c)),
            Null => self.stack.push(Val::Null),
            MakeFunction(f) => self.stack.push(Val::Func(f)),
            LoadLocal(s) => self.stack.push(match self.locals[s as usize] {
                Val::Undef => Val::Any,
                value => value,
            }),
            StoreLocal(s) => self.locals[s as usize] = self.pop(),
            Dup => {
                let top = self.pop();
                self.stack.push(top);
                self.stack.push(top);
            }
            Pop | JumpIfFalse(_) => {
                self.pop();
            }
            op if is_binary(op) => {
                let b = self.pop().kind(pool);
                let a = self.pop().kind(pool);
                self.stack.push(binary_kind(op, a, b).map_or(Val::Any, Val::Of));
            }
            Not => {
                self.pop();
                self.stack.push(Val::Of(Kind::Bool));
            }
            Negate => {
                let value = match self.pop().kind(pool) {
                    Some(k @ (Kind::Int | Kind::Float)) => Val::Of(k),
                    _ => Val::Any,
                };
                self.stack.push(value);
            }
            AssertType(ty) => {
                let top = self.pop();
                let value = match kind_of_type(ty) {
                    Some(kind) if top.kind(pool) != Some(kind) => Val::Of(kind),
                    _ => top,
                };
                self.stack.push(value);
            }
            ForTest(_) => self.stack.push(Val::Of(Kind::Bool)),
            op => {
                for slot in written_slots(op) {
                    let counter = matches!(op, ForInit(_) | ForNext(_));
                    self.locals[slot as usize] =
                        if counter { Val::Of(Kind::Int) } else { Val::Any };
                }
                self.stack.clear();
            }
        }
    }
}

/// State of the locals on entry to every block; `None` marks blocks control never reaches.
pub fn entry_states(unit: &Unit, pool: &ConstantPool) -> Vec<Option<Vec<Val>>> {
    let count = unit.local_count as usize;
    let mut states: Vec<Option<Vec<Val>>> = vec![None; unit.blocks.len()];
    let mut entry = vec![Val::Undef; count];
    for (slot, ty) in unit.params.iter().enumerate() {
        entry[slot] = ty.and_then(kind_of_type).map_or(Val::Any, Val::Of);
    }
    let layout = unit.layout();
    states[unit.order[0]] = Some(entry);
    // A handler can be entered from anywhere inside its region: assume nothing there.
    let mut work: Vec<usize> = vec![unit.order[0]];
    for inst in unit.instructions() {
        if let (Instruction::TryEnter(_), Some(handler)) = (inst.op, inst.target) {
            states[handler] = Some(vec![Val::Any; count]);
            work.push(handler);
        }
    }
    let handlers: Vec<usize> = work[1..].to_vec();
    while let Some(block) = work.pop() {
        let Some(locals) = states[block].clone() else { continue };
        let mut state = State { locals, stack: Vec::new() };
        for inst in &unit.blocks[block] {
            state.step(inst, pool);
        }
        for next in unit.successors(layout[block]) {
            if handlers.contains(&next) {
                continue;
            }
            let joined: Vec<Val> = match &states[next] {
                None => state.locals.clone(),
                Some(old) => old.iter().zip(&state.locals).map(|(a, b)| a.join(*b, pool)).collect(),
            };
            if states[next].as_ref() != Some(&joined) {
                states[next] = Some(joined);
                work.push(next);
            }
        }
    }
    states
}
