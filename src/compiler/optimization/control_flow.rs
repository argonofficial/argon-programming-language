//! Branches on constants, jumps to jumps, jumps to the next instruction and unreachable blocks.

use super::ir::Unit;
use crate::compiler::{Constant, ConstantPool, Instruction};

/// Resolves `if true` / `if false` (and `while false`) at compile time.
pub fn fold_branches(unit: &mut Unit, pool: &ConstantPool) -> bool {
    let mut changed = false;
    for insts in &mut unit.blocks {
        let n = insts.len();
        if n < 2 || !matches!(insts[n - 1].op, Instruction::JumpIfFalse(_)) {
            continue;
        }
        let Instruction::Constant(c) = insts[n - 2].op else { continue };
        match pool.get(c) {
            Some(Constant::Bool(true)) => insts.truncate(n - 2),
            Some(Constant::Bool(false)) => {
                let mut jump = insts.pop().expect("block has two instructions");
                jump.op = Instruction::Jump(0);
                insts[n - 2] = jump;
            }
            _ => continue,
        }
        changed = true;
    }
    changed
}

/// First non-empty block at or after `block` in layout order (empty blocks only fall through).
fn resolve(unit: &Unit, layout: &[usize], block: usize) -> usize {
    let at = layout[block];
    unit.order[at..]
        .iter()
        .copied()
        .find(|&b| !unit.blocks[b].is_empty())
        .unwrap_or(block)
}

pub fn thread_jumps(unit: &mut Unit) -> bool {
    let mut changed = false;
    let layout = unit.layout();
    for at in 0..unit.order.len() {
        let block = unit.order[at];
        let Some(last) = unit.blocks[block].last().copied() else { continue };
        let Some(first_target) = last.target else { continue };
        // Handler entry points are left alone.
        if matches!(last.op, Instruction::TryEnter(_)) {
            continue;
        }
        let mut target = first_target;
        for _ in 0..unit.blocks.len() {
            let here = resolve(unit, &layout, target);
            let Some(next) = unit.blocks[here].first().filter(|i| i.is_unconditional_jump()) else {
                break;
            };
            let Some(next) = next.target else { break };
            // A conditional jump can only go forward.
            if !last.is_unconditional_jump() && layout[next] <= at {
                break;
            }
            if next == target {
                break;
            }
            target = next;
        }
        if target != first_target {
            if let Some(last) = unit.blocks[block].last_mut() {
                last.target = Some(target);
                changed = true;
            }
        }
        // A jump to the very next instruction does nothing.
        if last.is_unconditional_jump() && layout[target] > at {
            let skipped = &unit.order[at + 1..layout[target]];
            if skipped.iter().all(|&b| unit.blocks[b].is_empty()) {
                unit.blocks[block].pop();
                changed = true;
            }
        }
    }
    changed
}

pub fn remove_unreachable(unit: &mut Unit) -> bool {
    let layout = unit.layout();
    let mut reached = vec![false; unit.blocks.len()];
    let mut work = vec![unit.order[0]];
    while let Some(block) = work.pop() {
        if !std::mem::replace(&mut reached[block], true) {
            work.extend(unit.successors(layout[block]));
        }
    }
    let mut changed = false;
    for block in 0..unit.blocks.len() {
        if !reached[block] && !unit.blocks[block].is_empty() {
            unit.blocks[block].clear();
            changed = true;
        }
    }
    changed
}
