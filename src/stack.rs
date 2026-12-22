/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

const STAGE_STACK_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn on_large_stack<T: Send>(name: &str, stage: impl FnOnce() -> T + Send) -> T {
    let mut stage = Some(stage);
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(STAGE_STACK_BYTES)
            .spawn_scoped(scope, || (stage.take().expect("the stage runs once"))());
        match worker {
            Ok(handle) => match handle.join() {
                Ok(value) => Some(value),
                Err(panic) => std::panic::resume_unwind(panic),
            },
            Err(_) => None,
        }
    })
    .unwrap_or_else(|| (stage.take().expect("the stage did not run"))())
}
