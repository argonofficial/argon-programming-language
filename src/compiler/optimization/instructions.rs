//! Peephole cleanup and local common-subexpression elimination.

use super::analysis::{self, binary_kind, is_binary, Kind, State};
use super::ir::{Inst, Unit};
use crate::compiler::{ConstantPool, Instruction};
use std::collections::HashMap;

fn read_counts(unit: &Unit) -> HashMap<u32, usize> {
    let mut reads = HashMap::new();
    for inst in unit.instructions() {
        for slot in analysis::read_slots(inst.op) {
            *reads.entry(slot).or_insert(0) += 1;
        }
    }
    reads
}

/// Removes values that are produced only to be thrown away, self-assignments and
/// single-use temporaries.
pub fn peephole(unit: &mut Unit) -> bool {
    use Instruction::*;
    let reads = read_counts(unit);
    let mut changed = false;
    for insts in &mut unit.blocks {
        let mut out: Vec<Inst> = Vec::with_capacity(insts.len());
        let mut pending: Vec<Inst> = insts.iter().rev().copied().collect();
        while let Some(inst) = pending.pop() {
            let previous = out.last().map(|p| p.op);
            match (previous, inst.op) {
                (Some(Constant(_) | Null | LoadLocal(_) | MakeFunction(_) | PushCell(_) | Dup), Pop) => {
                    out.pop();
                }
                // Equality cannot raise, so only the operands have to go.
                (Some(Equal | NotEqual), Pop) => {
                    out.pop();
                    pending.push(inst);
                    pending.push(inst);
                }
                // An unused array or closure is never allocated.
                (Some(BuildArray { count, elem: None }), Pop) => {
                    out.pop();
                    pending.extend((0..count).map(|_| inst));
                }
                (Some(MakeClosure(operand)), Pop) => {
                    out.pop();
                    pending.extend((0..operand & 0xFF).map(|_| inst));
                }
                (Some(LoadLocal(a)), StoreLocal(b)) if a == b => {
                    out.pop();
                }
                (Some(StoreLocal(a)), LoadLocal(b)) if a == b && reads.get(&a) == Some(&1) => {
                    out.pop();
                }
                _ => {
                    out.push(inst);
                    continue;
                }
            }
            changed = true;
        }
        *insts = out;
    }
    changed
}

/// A side-effect-free instruction range `start..=end` that leaves exactly one scalar value.
#[derive(Clone, Copy)]
struct Expr {
    start: usize,
    end: usize,
}

/// Finds the pure scalar expressions of a block, in order of their last instruction.
fn expressions(unit: &Unit, block: usize, locals: &[analysis::Val], pool: &ConstantPool) -> Vec<Expr> {
    let mut state = State { locals: locals.to_vec(), stack: Vec::new() };
    let mut stack: Vec<Option<(usize, Kind)>> = Vec::new();
    let mut found = Vec::new();
    for (index, inst) in unit.blocks[block].iter().enumerate() {
        match inst.op {
            Instruction::Constant(_) | Instruction::LoadLocal(_) => {
                state.step(inst, pool);
                let kind = state.stack.last().and_then(|v| v.kind(pool));
                stack.push(kind.map(|k| (index, k)));
                continue;
            }
            op if is_binary(op) => {
                let right = stack.pop().flatten();
                let left = stack.pop().flatten();
                let value = left.zip(right).and_then(|((start, a), (_, b))| {
                    binary_kind(op, Some(a), Some(b)).map(|kind| (start, kind))
                });
                if let Some((start, _)) = value {
                    found.push(Expr { start, end: index });
                }
                stack.push(value);
            }
            _ => stack.clear(),
        }
        state.step(inst, pool);
    }
    found
}

fn same_code(a: &[Inst], b: &[Inst]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.op == y.op)
}

/// Computes a repeated expression once. `e e` becomes `e DUP`; later repeats read a temporary.
pub fn common_subexpressions(unit: &mut Unit, pool: &ConstantPool) -> bool {
    let states = analysis::entry_states(unit, pool);
    let mut changed = false;
    for block in 0..unit.blocks.len() {
        let Some(locals) = states[block].as_ref() else { continue };
        let found = expressions(unit, block, locals, pool);
        // Longest first, one rewrite per block and round.
        let mut candidates = found.clone();
        candidates.sort_by_key(|e| std::cmp::Reverse(e.end - e.start));
        for first in candidates {
            let insts = &unit.blocks[block];
            let length = first.end - first.start + 1;
            let code = &insts[first.start..=first.end];
            let repeat = found.iter().find(|other| {
                other.start > first.end
                    && same_code(code, &insts[other.start..=other.end])
                    // No operand may be assigned in between.
                    && insts[first.end + 1..other.start].iter().all(|i| {
                        analysis::written_slots(i.op)
                            .iter()
                            .all(|slot| !code.iter().any(|c| c.op == Instruction::LoadLocal(*slot)))
                    })
            });
            let Some(&repeat) = repeat else { continue };
            let pos = insts[first.end].pos;
            if repeat.start == first.end + 1 {
                unit.blocks[block]
                    .splice(repeat.start..=repeat.end, [Inst::new(Instruction::Dup, pos)]);
            } else {
                // A temporary costs two extra instructions; short expressions are not worth it.
                if length < 5 {
                    continue;
                }
                let temp = unit.new_local();
                let insts = &mut unit.blocks[block];
                insts.splice(
                    repeat.start..=repeat.end,
                    [Inst::new(Instruction::LoadLocal(temp), pos)],
                );
                insts.splice(
                    first.end + 1..first.end + 1,
                    [Inst::new(Instruction::Dup, pos), Inst::new(Instruction::StoreLocal(temp), pos)],
                );
            }
            changed = true;
            break;
        }
    }
    changed
}
