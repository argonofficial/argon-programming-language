//! Final bytecode shrinking: a compact constant pool and fused operand instructions. Runs
//! after every other pass, since the analyses do not look inside fused instructions.

use super::ir::{Inst, Unit};
use crate::compiler::instructions::{pack_fused, BinaryOp, FUSED_LIMIT};
use crate::compiler::{ConstantPool, Instruction};

/// Rebuilds the pool with only the constants the code still uses.
pub fn compact_constants(units: &mut [Unit], pool: &ConstantPool) -> ConstantPool {
    let mut compact = ConstantPool::new();
    let mut moved = |c: u32| {
        let constant = pool.get(c).expect("validated constant index").clone();
        compact.add(constant).expect("the pool only shrinks")
    };
    for inst in units.iter_mut().flat_map(|u| u.blocks.iter_mut()).flatten() {
        use Instruction::*;
        inst.op = match inst.op {
            Constant(c) => Constant(moved(c)),
            GetField(c) => GetField(moved(c)),
            SetField(c) => SetField(moved(c)),
            CallMethodDyn(o) => CallMethodDyn((moved(o >> 8) << 8) | (o & 0xFF)),
            other => other,
        };
    }
    compact
}

/// `LOAD LOAD op`, `LOAD CONSTANT op` and `CONSTANT op` each become one instruction. The
/// result keeps the operator's source position, so errors point where they did before.
pub fn fuse(unit: &mut Unit) {
    use Instruction::*;
    let small = |n: u32| n < FUSED_LIMIT;
    for insts in &mut unit.blocks {
        let mut out: Vec<Inst> = Vec::with_capacity(insts.len());
        for &inst in insts.iter() {
            let Some(op) = BinaryOp::of(inst.op) else {
                out.push(inst);
                continue;
            };
            let n = out.len();
            let pair = (n >= 2).then(|| (out[n - 2].op, out[n - 1].op));
            let (used, fused) = match (pair, out.last().map(|p| p.op)) {
                (Some((LoadLocal(a), LoadLocal(b))), _) if small(a) && small(b) => {
                    (2, BinaryLocals(pack_fused(op, a, b)))
                }
                (Some((LoadLocal(a), Constant(c))), _) if small(a) && small(c) => {
                    (2, BinaryLocalConst(pack_fused(op, a, c)))
                }
                (_, Some(Constant(c))) if small(c) => (1, BinaryConst(pack_fused(op, 0, c))),
                _ => {
                    out.push(inst);
                    continue;
                }
            };
            out.truncate(n - used);
            out.push(Inst::new(fused, inst.pos));
        }
        *insts = out;
    }
}
