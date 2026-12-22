//! Basic-block form of one code body. Jumps name blocks instead of offsets, so passes can add
//! and delete instructions freely; `encode` recomputes every offset.

use crate::ast::Type;
use crate::compiler::Instruction;
use crate::errors::Position;

#[derive(Debug, Clone, Copy)]
pub struct Inst {
    pub op: Instruction,
    pub pos: Position,
    /// Destination block of a jump or handler instruction.
    pub target: Option<usize>,
}

impl Inst {
    pub fn new(op: Instruction, pos: Position) -> Inst {
        Inst { op, pos, target: None }
    }

    pub fn is_unconditional_jump(&self) -> bool {
        matches!(self.op, Instruction::Jump(_) | Instruction::Loop(_))
    }

    pub fn ends_flow(&self) -> bool {
        self.is_unconditional_jump()
            || matches!(self.op, Instruction::Return | Instruction::Raise | Instruction::Halt)
    }
}

pub struct Unit {
    pub blocks: Vec<Vec<Inst>>,
    /// Layout order of block ids. The first entry is the entry block.
    pub order: Vec<usize>,
    pub local_count: u32,
    /// Declared parameter types (empty for the main code).
    pub params: Vec<Option<Type>>,
    pub is_main: bool,
}

impl Unit {
    pub fn decode(
        code: &[Instruction],
        positions: &[Position],
        local_count: u32,
        params: Vec<Option<Type>>,
        is_main: bool,
    ) -> Unit {
        let target_of = |index: usize| match code[index] {
            Instruction::Jump(o) | Instruction::JumpIfFalse(o) | Instruction::TryEnter(o) => {
                Some(index + 1 + o as usize)
            }
            Instruction::Loop(o) => Some(index + 1 - o as usize),
            _ => None,
        };
        let mut leader = vec![false; code.len() + 1];
        leader[0] = true;
        for index in 0..code.len() {
            let inst = Inst::new(code[index], positions[index]);
            if let Some(target) = target_of(index) {
                leader[target] = true;
                leader[index + 1] = true;
            }
            if inst.ends_flow() {
                leader[index + 1] = true;
            }
        }
        let mut block_of = vec![0usize; code.len() + 1];
        let mut count = 0;
        for index in 0..code.len() {
            if leader[index] {
                count += 1;
            }
            block_of[index] = count - 1;
        }
        let mut blocks: Vec<Vec<Inst>> = vec![Vec::new(); count];
        for index in 0..code.len() {
            blocks[block_of[index]].push(Inst {
                op: code[index],
                pos: positions[index],
                target: target_of(index).map(|t| block_of[t]),
            });
        }
        Unit { order: (0..count).collect(), blocks, local_count, params, is_main }
    }

    /// Returns `None` if the layout cannot be expressed (a conditional jump that would go back).
    pub fn encode(&self) -> Option<(Vec<Instruction>, Vec<Position>)> {
        let mut start = vec![0usize; self.blocks.len()];
        let mut length = 0;
        for &block in &self.order {
            start[block] = length;
            length += self.blocks[block].len();
        }
        let mut code = Vec::with_capacity(length + 1);
        let mut positions = Vec::with_capacity(length + 1);
        for &block in &self.order {
            for inst in &self.blocks[block] {
                let index = code.len();
                let op = match inst.target {
                    None => inst.op,
                    Some(target) => {
                        let target = start[target];
                        let forward = target.checked_sub(index + 1).map(|d| d as u32);
                        match inst.op {
                            Instruction::Jump(_) | Instruction::Loop(_) => match forward {
                                Some(d) => Instruction::Jump(d),
                                None => Instruction::Loop((index + 1 - target) as u32),
                            },
                            Instruction::JumpIfFalse(_) => Instruction::JumpIfFalse(forward?),
                            Instruction::TryEnter(_) => Instruction::TryEnter(forward?),
                            _ => return None,
                        }
                    }
                };
                code.push(op);
                positions.push(inst.pos);
            }
        }
        let terminator = if self.is_main { Instruction::Halt } else { Instruction::Return };
        if code.last() != Some(&terminator) {
            code.push(terminator);
            positions.push(Position::UNKNOWN);
        }
        Some((code, positions))
    }

    /// Successor blocks of the block at layout index `at`.
    pub fn successors(&self, at: usize) -> Vec<usize> {
        let block = &self.blocks[self.order[at]];
        let mut next = Vec::with_capacity(2);
        let falls = block.last().map_or(true, |last| !last.ends_flow());
        if falls {
            next.extend(self.order.get(at + 1).copied());
        }
        next.extend(block.last().and_then(|last| last.target));
        next
    }

    /// Layout index of every block id.
    pub fn layout(&self) -> Vec<usize> {
        let mut layout = vec![usize::MAX; self.blocks.len()];
        for (at, &block) in self.order.iter().enumerate() {
            layout[block] = at;
        }
        layout
    }

    pub fn instructions(&self) -> impl Iterator<Item = &Inst> {
        self.order.iter().flat_map(move |&block| self.blocks[block].iter())
    }

    /// Adds a temporary local and returns its slot.
    pub fn new_local(&mut self) -> u32 {
        self.local_count += 1;
        self.local_count - 1
    }
}
