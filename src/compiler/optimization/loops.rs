//! Loop-invariant code motion for loop conditions.
//!
//! Only expressions the loop header evaluates before anything observable are moved: the
//! header runs at least once, so an expression that raises still raises, with the same
//! handler and source position, when it is computed just before the loop.

use super::analysis::{self, binary_kind, is_binary, Kind, State};
use super::ir::{Inst, Unit};
use crate::compiler::{ConstantPool, Instruction};
use std::collections::HashSet;

/// Comparisons of proven scalars never raise.
fn cannot_raise(op: Instruction) -> bool {
    use Instruction::*;
    matches!(op, Equal | NotEqual | Greater | Less | GreaterEqual | LessEqual)
}

pub fn hoist(unit: &mut Unit, pool: &ConstantPool) -> bool {
    let states = analysis::entry_states(unit, pool);
    let layout = unit.layout();
    // (header, last block of the loop), taken from the back edges.
    let loops: Vec<(usize, usize)> = unit
        .order
        .iter()
        .filter_map(|&block| {
            let last = unit.blocks[block].last()?;
            let header = last.target.filter(|_| last.is_unconditional_jump())?;
            (layout[header] <= layout[block]).then_some((header, block))
        })
        .collect();
    let mut plans: Vec<(usize, usize, usize)> = Vec::new();
    for (header, latch) in loops {
        let (first, last) = (layout[header], layout[latch]);
        if first == 0 || plans.iter().any(|p| p.0 == header) {
            continue;
        }
        let body = &unit.order[first..=last];
        // Entry must be by falling into the header from the block before the loop.
        let entered_elsewhere = unit.order.iter().enumerate().any(|(at, &b)| {
            (at < first || at > last)
                && unit.blocks[b].iter().any(|i| i.target.map_or(false, |t| body.contains(&t)))
        });
        let before = &unit.blocks[unit.order[first - 1]];
        if entered_elsewhere || before.last().map_or(false, |i| i.ends_flow()) {
            continue;
        }
        let written: HashSet<u32> = body
            .iter()
            .flat_map(|&b| unit.blocks[b].iter())
            .flat_map(|i| analysis::written_slots(i.op))
            .collect();
        let Some(locals) = states[header].clone() else { continue };
        if let Some((start, end)) = invariant_prefix(&unit.blocks[header], locals, &written, pool) {
            plans.push((header, start, end));
        }
    }
    let changed = !plans.is_empty();
    for (header, start, end) in plans {
        let temp = unit.new_local();
        let pos = unit.blocks[header][end].pos;
        let mut preheader: Vec<Inst> = unit.blocks[header]
            .splice(start..=end, [Inst::new(Instruction::LoadLocal(temp), pos)])
            .collect();
        preheader.push(Inst::new(Instruction::StoreLocal(temp), pos));
        let id = unit.blocks.len();
        unit.blocks.push(preheader);
        let at = unit.order.iter().position(|&b| b == header).expect("header is in the layout");
        unit.order.insert(at, id);
    }
    changed
}

/// The longest invariant operator expression in the side-effect-free start of the header.
fn invariant_prefix(
    header: &[Inst],
    locals: Vec<analysis::Val>,
    written: &HashSet<u32>,
    pool: &ConstantPool,
) -> Option<(usize, usize)> {
    let mut state = State { locals, stack: Vec::new() };
    // (start, kind, invariant) per stack entry.
    let mut stack: Vec<(usize, Kind, bool)> = Vec::new();
    let mut best: Option<(usize, usize)> = None;
    // Index of the first operator that could raise.
    let mut may_raise: Option<usize> = None;
    for (index, inst) in header.iter().enumerate() {
        match inst.op {
            Instruction::Constant(_) | Instruction::LoadLocal(_) => {
                let invariant = match inst.op {
                    Instruction::LoadLocal(s) => !written.contains(&s),
                    _ => true,
                };
                state.step(inst, pool);
                let Some(kind) = state.stack.last().and_then(|v| v.kind(pool)) else { break };
                stack.push((index, kind, invariant));
                continue;
            }
            op if is_binary(op) => {
                let (Some(b), Some(a)) = (stack.pop(), stack.pop()) else { break };
                let Some(kind) = binary_kind(op, Some(a.1), Some(b.1)) else { break };
                let invariant = a.2 && b.2;
                // Moving past an earlier operator that may raise would reorder two errors.
                let reordered = may_raise.map_or(false, |first| first < a.0);
                if invariant && !reordered && best.map_or(true, |(s, e)| index - a.0 > e - s) {
                    best = Some((a.0, index));
                }
                if !cannot_raise(op) && may_raise.is_none() {
                    may_raise = Some(index);
                }
                stack.push((a.0, kind, invariant));
            }
            _ => break,
        }
        state.step(inst, pool);
    }
    best
}
