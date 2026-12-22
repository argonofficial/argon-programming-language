//! Constant propagation, constant folding and type-aware algebraic simplification.

use super::analysis::{self, is_binary, Kind, State, Val};
use super::ir::{Inst, Unit};
use crate::compiler::{Constant, ConstantPool, Instruction};
use crate::numeric::Num;
use crate::vm::{operations as ops, Value};

/// Folded strings longer than this would only bloat the artifact.
const MAX_FOLDED_STRING: usize = 4096;

/// Replaces loads of locals that are known to hold a constant with the constant itself.
pub fn propagate(unit: &mut Unit, pool: &ConstantPool) -> bool {
    let states = analysis::entry_states(unit, pool);
    let mut changed = false;
    for (block, insts) in unit.blocks.iter_mut().enumerate() {
        let Some(locals) = states[block].clone() else { continue };
        let mut state = State { locals, stack: Vec::new() };
        for inst in insts.iter_mut() {
            if let Instruction::LoadLocal(slot) = inst.op {
                let known = match state.locals[slot as usize] {
                    Val::Const(c) => Some(Instruction::Constant(c)),
                    Val::Null => Some(Instruction::Null),
                    _ => None,
                };
                if let Some(op) = known {
                    inst.op = op;
                    changed = true;
                }
            }
            state.step(inst, pool);
        }
    }
    changed
}

fn literal(inst: &Inst, pool: &ConstantPool) -> Option<Value> {
    match inst.op {
        Instruction::Constant(c) => pool.get(c).map(Value::from),
        Instruction::Null => Some(Value::Null),
        _ => None,
    }
}

/// Turns a computed value back into the instruction that pushes it, if that is exact.
fn emit_value(value: &Value, pool: &mut ConstantPool) -> Option<Instruction> {
    let constant = match value {
        Value::Null => return Some(Instruction::Null),
        Value::Int(n) => Constant::Int(*n),
        Value::Float(n) => Constant::Float(*n),
        Value::Bool(b) => Constant::Bool(*b),
        Value::Str(s) if s.len() <= MAX_FOLDED_STRING => Constant::Str(s.to_string()),
        Value::Num(num) => {
            let text = num.to_string();
            let again = Num::parse(num.kind(), &text).ok()?;
            if text.len() > MAX_FOLDED_STRING || format!("{again:?}") != format!("{:?}", **num) {
                return None;
            }
            Constant::Num(num.kind(), text)
        }
        _ => return None,
    };
    pool.add(constant).ok().map(Instruction::Constant)
}

/// Evaluates with the VM's own operators; anything that would raise is left for run time.
fn evaluate(op: Instruction, a: &Value, b: &Value) -> Option<Value> {
    use Instruction::*;
    match op {
        Add => ops::add(a, b).ok(),
        Sub => ops::sub(a, b).ok(),
        Mul => ops::mul(a, b).ok(),
        Div => ops::div(a, b).ok(),
        Mod => ops::rem(a, b).ok(),
        Equal => Some(ops::equal(a, b)),
        NotEqual => Some(ops::not_equal(a, b)),
        Greater => ops::greater(a, b).ok(),
        Less => ops::less(a, b).ok(),
        GreaterEqual => ops::greater_equal(a, b).ok(),
        LessEqual => ops::less_equal(a, b).ok(),
        And => ops::and(a, b).ok(),
        Or => ops::or(a, b).ok(),
        _ => None,
    }
}

pub fn fold(unit: &mut Unit, pool: &mut ConstantPool) -> bool {
    let mut changed = false;
    for insts in &mut unit.blocks {
        let mut out: Vec<Inst> = Vec::with_capacity(insts.len());
        for &inst in insts.iter() {
            let n = out.len();
            let folded = if is_binary(inst.op) && n >= 2 {
                literal(&out[n - 2], pool)
                    .zip(literal(&out[n - 1], pool))
                    .and_then(|(a, b)| evaluate(inst.op, &a, &b))
                    .map(|v| (2, v))
            } else if n >= 1 && matches!(inst.op, Instruction::Not | Instruction::Negate) {
                literal(&out[n - 1], pool)
                    .and_then(|v| match inst.op {
                        Instruction::Not => ops::not(&v).ok(),
                        _ => ops::negate(&v).ok(),
                    })
                    .map(|v| (1, v))
            } else {
                None
            };
            if let Some((used, value)) = folded {
                if let Some(op) = emit_value(&value, pool) {
                    out.truncate(n - used);
                    out.push(Inst::new(op, inst.pos));
                    changed = true;
                    continue;
                }
            }
            // A type assertion on a constant of that very type does nothing.
            if let Instruction::AssertType(ty) = inst.op {
                if let Some(value) = out.last().and_then(|p| literal(p, pool)) {
                    if value.type_of() == ty {
                        changed = true;
                        continue;
                    }
                }
            }
            out.push(inst);
        }
        *insts = out;
    }
    changed
}

/// `x + 0`, `x * 1`, `x - 0`, `x / 1`, `!!b` and redundant type assertions, only where the
/// type of `x` is proven.
pub fn simplify(unit: &mut Unit, pool: &ConstantPool) -> bool {
    use Instruction::*;
    let states = analysis::entry_states(unit, pool);
    let mut changed = false;
    for (block, insts) in unit.blocks.iter_mut().enumerate() {
        let Some(locals) = states[block].clone() else { continue };
        let mut state = State { locals, stack: Vec::new() };
        let mut out: Vec<Inst> = Vec::with_capacity(insts.len());
        for &inst in insts.iter() {
            let depth = state.stack.len();
            let top = state.stack.last().and_then(|v| v.kind(pool));
            if let AssertType(ty) = inst.op {
                if top.is_some() && top == analysis::kind_of_type(ty) {
                    changed = true;
                    continue;
                }
            }
            if inst.op == Not
                && out.last().map_or(false, |p| p.op == Not)
                && depth >= 1
                && out.len() >= 2
                && matches!(
                    out[out.len() - 2].op,
                    Equal | NotEqual | Greater | Less | GreaterEqual | LessEqual | And | Or
                )
            {
                out.pop();
                changed = true;
                continue;
            }
            // `x <op> identity`: the constant was pushed last, `x` sits below it.
            if depth >= 2 {
                if let Some(Constant(c)) = out.last().map(|p| p.op) {
                    let below = state.stack[depth - 2].kind(pool);
                    let identity = match (inst.op, below, pool.get(c)) {
                        (Add | Sub, Some(Kind::Int), Some(crate::compiler::Constant::Int(0))) => true,
                        (Mul | Div, Some(Kind::Int), Some(crate::compiler::Constant::Int(1))) => true,
                        (Mul | Div, Some(Kind::Float), Some(crate::compiler::Constant::Float(f))) => {
                            *f == 1.0
                        }
                        _ => false,
                    };
                    if identity {
                        out.pop();
                        state.stack.pop();
                        changed = true;
                        continue;
                    }
                }
            }
            state.step(&inst, pool);
            out.push(inst);
        }
        *insts = out;
    }
    changed
}
