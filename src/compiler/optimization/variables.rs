//! Unused variables, dead stores and frame compaction.

use super::analysis::{self, kind_of_type, State};
use super::ir::Unit;
use crate::compiler::{ConstantPool, Instruction};
use std::collections::HashSet;

/// Stores into a local that nothing ever reads only discard the value.
pub fn remove_unused(unit: &mut Unit) -> bool {
    let read: HashSet<u32> = unit.instructions().flat_map(|i| analysis::read_slots(i.op)).collect();
    let mut changed = false;
    for inst in unit.blocks.iter_mut().flatten() {
        if let Instruction::StoreLocal(slot) = inst.op {
            if !read.contains(&slot) {
                inst.op = Instruction::Pop;
                changed = true;
            }
        }
    }
    changed
}

/// Removes assignments that are overwritten before being read. Only locals that always hold
/// scalars qualify: skipping a store into any other local could keep an old container alive.
pub fn remove_dead_stores(unit: &mut Unit, pool: &ConstantPool) -> bool {
    let states = analysis::entry_states(unit, pool);
    let mut holds_container: HashSet<u32> = (0..unit.params.len() as u32)
        .filter(|&s| unit.params[s as usize].and_then(kind_of_type).is_none())
        .collect();
    for (block, insts) in unit.blocks.iter().enumerate() {
        let Some(locals) = states[block].clone() else { continue };
        let mut state = State { locals, stack: Vec::new() };
        for inst in insts {
            if let Instruction::StoreLocal(slot) = inst.op {
                if !state.stack.last().map_or(false, |v| v.is_scalar()) {
                    holds_container.insert(slot);
                }
            } else {
                holds_container.extend(
                    analysis::written_slots(inst.op).into_iter().filter(|_| {
                        !matches!(inst.op, Instruction::ForInit(_) | Instruction::ForNext(_))
                    }),
                );
            }
            state.step(inst, pool);
        }
    }

    let layout = unit.layout();
    let transfer = |unit: &Unit, block: usize, live: &mut HashSet<u32>| {
        for inst in unit.blocks[block].iter().rev() {
            if let Instruction::StoreLocal(slot) = inst.op {
                live.remove(&slot);
            }
            live.extend(analysis::read_slots(inst.op));
        }
    };
    let mut live_in: Vec<HashSet<u32>> = vec![HashSet::new(); unit.blocks.len()];
    // Whatever a handler reads may be needed at any point of the protected region.
    let handlers: Vec<usize> = unit
        .instructions()
        .filter(|i| matches!(i.op, Instruction::TryEnter(_)))
        .filter_map(|i| i.target)
        .collect();
    loop {
        let mut grew = false;
        let protected: HashSet<u32> =
            handlers.iter().flat_map(|&h| live_in[h].iter().copied()).collect();
        for at in (0..unit.order.len()).rev() {
            let block = unit.order[at];
            let mut live: HashSet<u32> = protected.clone();
            for next in unit.successors(layout[block]) {
                live.extend(live_in[next].iter().copied());
            }
            transfer(unit, block, &mut live);
            if !live.is_subset(&live_in[block]) {
                live_in[block].extend(live);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }

    let protected: HashSet<u32> = handlers.iter().flat_map(|&h| live_in[h].iter().copied()).collect();
    let mut changed = false;
    for at in 0..unit.order.len() {
        let block = unit.order[at];
        let mut live = protected.clone();
        for next in unit.successors(at) {
            live.extend(live_in[next].iter().copied());
        }
        for inst in unit.blocks[block].iter_mut().rev() {
            if let Instruction::StoreLocal(slot) = inst.op {
                if !live.contains(&slot) && !holds_container.contains(&slot) {
                    inst.op = Instruction::Pop;
                    changed = true;
                    continue;
                }
                if !protected.contains(&slot) {
                    live.remove(&slot);
                }
            }
            live.extend(analysis::read_slots(inst.op));
        }
    }
    changed
}

/// Renumbers locals so that frames only have slots that are used. Parameters keep their place,
/// and the three slots of a loop stay next to each other because the order is preserved.
pub fn compact(unit: &mut Unit) {
    let mut used = vec![false; unit.local_count as usize];
    used[..unit.params.len()].iter_mut().for_each(|u| *u = true);
    for inst in unit.instructions() {
        for slot in analysis::read_slots(inst.op).into_iter().chain(analysis::written_slots(inst.op)) {
            used[slot as usize] = true;
        }
    }
    let mut next = 0;
    let map: Vec<u32> = used
        .iter()
        .map(|&u| {
            let slot = next;
            next += u32::from(u);
            slot
        })
        .collect();
    let at = |s: u32| map[s as usize];
    for inst in unit.blocks.iter_mut().flatten() {
        use Instruction::*;
        inst.op = match inst.op {
            LoadLocal(s) => LoadLocal(at(s)),
            StoreLocal(s) => StoreLocal(at(s)),
            NewCell(s) => NewCell(at(s)),
            NewEmptyCell(s) => NewEmptyCell(at(s)),
            BoxLocal(s) => BoxLocal(at(s)),
            LoadCell(s) => LoadCell(at(s)),
            StoreCell(s) => StoreCell(at(s)),
            PushCell(s) => PushCell(at(s)),
            ForInit(s) => ForInit(at(s)),
            ForNext(s) => ForNext(at(s)),
            IterTest(s) => IterTest(at(s)),
            IterEntry(s) => IterEntry(at(s)),
            ForTest(o) => ForTest((at(o >> 1) << 1) | (o & 1)),
            IterInit(o) => IterInit((at(o >> 1) << 1) | (o & 1)),
            other => other,
        };
    }
    unit.local_count = next;
}
