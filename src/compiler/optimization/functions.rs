//! Whole-program passes: unused function removal and inlining of small functions.

use super::analysis::{self, kind_of_type, State, Val};
use super::ir::{Inst, Unit};
use crate::ast::Type;
use crate::builtins::ErrorField;
use crate::compiler::bytecode::FunctionProto;
use crate::compiler::{Constant, ConstantPool, Instruction};

/// Code bodies larger than this stop receiving inlined code.
const MAX_GROWN_BODY: usize = 20_000;

fn referenced(op: Instruction) -> Option<u32> {
    match op {
        Instruction::MakeFunction(f) => Some(f),
        Instruction::MakeClosure(o) => Some(o >> 8),
        _ => None,
    }
}

/// Drops functions nothing can reach. `units[0]` is the main code, `units[i + 1]` belongs to
/// `functions[i]`. Methods are always kept: they are looked up by name at run time.
pub fn remove_unused(units: &mut Vec<Unit>, functions: &mut Vec<FunctionProto>) -> bool {
    let mut keep = vec![false; functions.len()];
    let mut work: Vec<usize> = vec![0];
    for (index, function) in functions.iter().enumerate() {
        if function.name.as_deref().map_or(false, |n| n.contains('.')) {
            keep[index] = true;
            work.push(index + 1);
        }
    }
    while let Some(unit) = work.pop() {
        for f in units[unit].instructions().filter_map(|i| referenced(i.op)) {
            if !std::mem::replace(&mut keep[f as usize], true) {
                work.push(f as usize + 1);
            }
        }
    }
    if keep.iter().all(|&k| k) {
        return false;
    }
    let mut next = 0;
    let map: Vec<u32> = keep
        .iter()
        .map(|&k| {
            let index = next;
            next += u32::from(k);
            index
        })
        .collect();
    for inst in units.iter_mut().flat_map(|u| u.blocks.iter_mut()).flatten() {
        match inst.op {
            Instruction::MakeFunction(f) => inst.op = Instruction::MakeFunction(map[f as usize]),
            Instruction::MakeClosure(o) => {
                inst.op = Instruction::MakeClosure((map[(o >> 8) as usize] << 8) | (o & 0xFF))
            }
            _ => {}
        }
    }
    let mut index = 0;
    functions.retain(|_| {
        index += 1;
        keep[index - 1]
    });
    let mut index = 0;
    units.retain(|_| {
        index += 1;
        index == 1 || keep[index - 2]
    });
    true
}

/// Inlining removes a frame from stack traces, so it is off for programs that can read them.
pub fn reads_stack_trace(units: &[Unit], pool: &ConstantPool) -> bool {
    let named = |c: u32| matches!(pool.get(c), Some(Constant::Str(s)) if s == "stack_trace");
    units.iter().flat_map(|u| u.instructions()).any(|i| match i.op {
        Instruction::ErrorField(id) => ErrorField::from_id(id) == Some(ErrorField::StackTrace),
        Instruction::GetField(c) => named(c),
        Instruction::CallMethodDyn(o) => named(o >> 8),
        _ => false,
    })
}

struct Body {
    params: Vec<Option<Type>>,
    return_type: Option<Type>,
    local_count: u32,
    /// The straight-line instructions before RETURN.
    code: Vec<Inst>,
}

/// A function qualifies if it is one straight line of simple instructions: no calls, jumps,
/// captures or handlers.
fn candidate(unit: &Unit, function: &FunctionProto, limit: usize) -> Option<Body> {
    use Instruction::*;
    if function.is_async || function.name.as_deref().map_or(false, |n| n.contains('.')) {
        return None;
    }
    let mut live = unit.order.iter().filter(|&&b| !unit.blocks[b].is_empty());
    let (&block, None) = (live.next()?, live.next()) else { return None };
    let insts = &unit.blocks[block];
    let (last, code) = insts.split_last()?;
    if last.op != Return || code.len() > limit {
        return None;
    }
    let mut depth = 0i32;
    let mut defined: Vec<bool> = (0..unit.local_count as usize).map(|s| s < unit.params.len()).collect();
    for inst in code {
        let (pops, pushes) = match inst.op {
            Constant(_) | Null => (0, 1),
            LoadLocal(s) if defined[s as usize] => (0, 1),
            StoreLocal(s) => {
                defined[s as usize] = true;
                (1, 0)
            }
            Pop => (1, 0),
            Dup => (1, 2),
            Not | Negate | GetField(_) | ArrayLength => (1, 1),
            GetIndex => (2, 1),
            op if analysis::is_binary(op) => (2, 1),
            _ => return None,
        };
        if depth < pops {
            return None;
        }
        depth += pushes - pops;
    }
    (depth == 1).then(|| Body {
        params: unit.params.clone(),
        return_type: function.return_type,
        local_count: unit.local_count,
        code: code.to_vec(),
    })
}

pub fn inline(
    units: &mut [Unit],
    functions: &[FunctionProto],
    temps: &mut [Vec<u32>],
    pool: &ConstantPool,
    limit: usize,
) -> bool {
    if limit == 0 || reads_stack_trace(units, pool) {
        return false;
    }
    let bodies: Vec<Option<Body>> = functions
        .iter()
        .enumerate()
        .map(|(i, f)| candidate(&units[i + 1], f, limit))
        .collect();
    let mut changed = false;
    for (unit, temps) in units.iter_mut().zip(temps) {
        let states = analysis::entry_states(unit, pool);
        let mut size = unit.instructions().count();
        for block in 0..unit.blocks.len() {
            let Some(locals) = states[block].clone() else { continue };
            let mut state = State { locals, stack: Vec::new() };
            let mut out: Vec<Inst> = Vec::new();
            // For each stack entry, the index in `out` of the instruction that pushed it.
            let mut origins: Vec<usize> = Vec::new();
            for inst in unit.blocks[block].clone() {
                if let Instruction::Call(argc) = inst.op {
                    if size < MAX_GROWN_BODY
                        && splice_call(unit, temps, &mut out, &state, &origins, argc, inst, &bodies, pool)
                    {
                        size = size.saturating_add(limit);
                        changed = true;
                        state.stack.clear();
                        origins.clear();
                        continue;
                    }
                }
                state.step(&inst, pool);
                out.push(inst);
                origins.resize(state.stack.len(), out.len() - 1);
                if let Some(top) = origins.last_mut() {
                    if !matches!(inst.op, Instruction::StoreLocal(_) | Instruction::Pop) {
                        *top = out.len() - 1;
                    }
                }
            }
            unit.blocks[block] = out;
        }
    }
    changed
}

#[allow(clippy::too_many_arguments)]
fn splice_call(
    unit: &mut Unit,
    temps: &mut Vec<u32>,
    out: &mut Vec<Inst>,
    state: &State,
    origins: &[usize],
    argc: u32,
    call: Inst,
    bodies: &[Option<Body>],
    pool: &ConstantPool,
) -> bool {
    let argc = argc as usize;
    let Some(at) = state.stack.len().checked_sub(argc + 1) else { return false };
    let Val::Func(f) = state.stack[at] else { return false };
    let Some(Some(body)) = bodies.get(f as usize) else { return false };
    let origin = origins[at];
    if body.params.len() != argc
        || !matches!(out[origin].op, Instruction::MakeFunction(_) | Instruction::LoadLocal(_))
    {
        return false;
    }
    let args = &state.stack[at + 1..];
    // Argument and return type checks may only be skipped when they are proven to pass.
    let proven = |value: Val, ty: Option<Type>| match ty {
        None | Some(Type::Any) => true,
        Some(ty) => kind_of_type(ty).is_some() && value.kind(pool) == kind_of_type(ty),
    };
    if !args.iter().zip(&body.params).all(|(&a, &ty)| proven(a, ty)) {
        return false;
    }
    let mut probe = State { locals: vec![Val::Any; body.local_count as usize], stack: Vec::new() };
    probe.locals[..argc].copy_from_slice(args);
    for inst in &body.code {
        probe.step(inst, pool);
    }
    if !proven(probe.pop(), body.return_type) {
        return false;
    }

    // Temporaries are shared by all sites: the arguments are all on the stack before any store.
    while temps.len() < body.local_count as usize {
        temps.push(unit.new_local());
    }
    out.remove(origin);
    for slot in (0..argc).rev() {
        out.push(Inst::new(Instruction::StoreLocal(temps[slot]), call.pos));
    }
    for inst in &body.code {
        let mut inst = *inst;
        match inst.op {
            Instruction::LoadLocal(s) => inst.op = Instruction::LoadLocal(temps[s as usize]),
            Instruction::StoreLocal(s) => inst.op = Instruction::StoreLocal(temps[s as usize]),
            _ => {}
        }
        out.push(inst);
    }
    // Do not keep containers alive longer than the call would have.
    for slot in 0..body.local_count as usize {
        let scalar = slot < argc && args[slot].is_scalar();
        if !scalar {
            out.push(Inst::new(Instruction::Null, call.pos));
            out.push(Inst::new(Instruction::StoreLocal(temps[slot]), call.pos));
        }
    }
    true
}
