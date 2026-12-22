/// The five optimization levels selected with `-0` .. `-4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum OptLevel {
    /// `-0`: the compiler output is left exactly as it was.
    #[default]
    O0,
    O1,
    O2,
    O3,
    O4,
}

impl OptLevel {
    pub const ALL: [OptLevel; 5] = [OptLevel::O0, OptLevel::O1, OptLevel::O2, OptLevel::O3, OptLevel::O4];

    /// Parses `-0` .. `-4`.
    pub fn from_flag(flag: &str) -> Option<OptLevel> {
        match flag {
            "-0" => Some(OptLevel::O0),
            "-1" => Some(OptLevel::O1),
            "-2" => Some(OptLevel::O2),
            "-3" => Some(OptLevel::O3),
            "-4" => Some(OptLevel::O4),
            _ => None,
        }
    }

    /// Upper bound on rounds of the pass pipeline; it stops earlier once nothing changes.
    pub(super) fn max_rounds(self) -> usize {
        match self {
            OptLevel::O0 => 0,
            OptLevel::O1 => 3,
            OptLevel::O2 => 5,
            OptLevel::O3 => 8,
            OptLevel::O4 => 12,
        }
    }

    /// Largest function body (in instructions) that is inlined; 0 disables inlining.
    pub(super) fn inline_limit(self) -> usize {
        match self {
            OptLevel::O3 => 16,
            OptLevel::O4 => 40,
            _ => 0,
        }
    }
}
