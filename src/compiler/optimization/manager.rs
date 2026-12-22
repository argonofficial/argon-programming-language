//! Chooses the passes for a level, runs them in dependency order until nothing changes, and
//! only ever hands back bytecode that passes the VM's validation.

use super::ir::Unit;
use super::{bytecode, constants, control_flow, functions, instructions, loops, variables};
use super::levels::OptLevel;
use crate::compiler::Chunk;

/// Optimizes `chunk` in place. `-0` leaves it untouched.
pub fn optimize(chunk: &mut Chunk, level: OptLevel) {
    // The passes rely on the invariants validation checks; leave a bad chunk for the VM to report.
    if level == OptLevel::O0 || chunk.validate().is_err() {
        return;
    }
    let mut units = vec![Unit::decode(&chunk.code, &chunk.positions, chunk.local_count, Vec::new(), true)];
    units.extend(chunk.functions.iter().map(|f| {
        let params = f.params.iter().map(|p| p.ty).collect();
        Unit::decode(&f.code, &f.positions, f.local_count, params, false)
    }));
    let mut work = chunk.clone();
    let mut inline_temps: Vec<Vec<u32>> = vec![Vec::new(); units.len()];
    let mut last_good = None;

    for _ in 0..level.max_rounds() {
        let mut changed = false;
        for unit in &mut units {
            // Data flow first: constants expose branches, branches expose dead code.
            changed |= constants::propagate(unit, &work.constants);
            changed |= constants::fold(unit, &mut work.constants);
            changed |= constants::simplify(unit, &work.constants);
            changed |= control_flow::fold_branches(unit, &work.constants);
            changed |= control_flow::thread_jumps(unit);
            changed |= control_flow::remove_unreachable(unit);
            changed |= variables::remove_unused(unit);
            if level >= OptLevel::O2 {
                changed |= variables::remove_dead_stores(unit, &work.constants);
            }
            changed |= instructions::peephole(unit);
            if level >= OptLevel::O2 {
                changed |= instructions::common_subexpressions(unit, &work.constants);
                changed |= loops::hoist(unit, &work.constants);
            }
        }
        if level.inline_limit() > 0 {
            changed |= functions::inline(
                &mut units,
                &work.functions,
                &mut inline_temps,
                &work.constants,
                level.inline_limit(),
            );
        }
        if level >= OptLevel::O2 {
            let before = units.len();
            if functions::remove_unused(&mut units, &mut work.functions) {
                changed = true;
                // Temporaries are tracked per unit, so a shorter list starts over.
                inline_temps = vec![Vec::new(); units.len()];
                debug_assert!(units.len() < before);
            }
        }
        match assemble(&units, &work) {
            Some(valid) => last_good = Some(valid),
            None => {
                debug_assert!(false, "an optimization pass produced invalid bytecode");
                break;
            }
        }
        if !changed {
            break;
        }
    }

    // Layout-only steps, applied to the stable result.
    if last_good.is_some() {
        if level >= OptLevel::O2 {
            units.iter_mut().for_each(variables::compact);
        }
        let mut last = work.clone();
        last.constants = bytecode::compact_constants(&mut units, &work.constants);
        if level >= OptLevel::O3 {
            units.iter_mut().for_each(bytecode::fuse);
        }
        if let Some(valid) = assemble(&units, &last) {
            last_good = Some(valid);
        }
    }
    if let Some(optimized) = last_good {
        *chunk = optimized;
    }
}

fn assemble(units: &[Unit], template: &Chunk) -> Option<Chunk> {
    let mut chunk = template.clone();
    let (code, positions) = units[0].encode()?;
    chunk.code = code;
    chunk.positions = positions;
    chunk.local_count = units[0].local_count;
    for (function, unit) in chunk.functions.iter_mut().zip(&units[1..]) {
        let (code, positions) = unit.encode()?;
        function.code = code;
        function.positions = positions;
        function.local_count = unit.local_count;
    }
    chunk.validate().ok()?;
    Some(chunk)
}
