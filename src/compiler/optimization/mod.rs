//! Bytecode optimizer behind `-1` .. `-4`. It runs after type checking, so compile errors are
//! the same at every level.

mod analysis;
mod bytecode;
mod constants;
mod control_flow;
mod functions;
mod instructions;
mod ir;
mod levels;
mod loops;
mod manager;
mod variables;

pub use levels::OptLevel;
pub use manager::optimize;
