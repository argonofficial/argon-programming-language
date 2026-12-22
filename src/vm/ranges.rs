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

use crate::errors::{ArgonError, ErrorKind, Result};

pub fn check_step(step: i64) -> Result<()> {
    if step == 0 {
        Err(ArgonError::new(
            ErrorKind::InvalidRange,
            "the step of a range cannot be 0",
        ))
    } else {
        Ok(())
    }
}

pub fn in_range(counter: i64, end: i64, step: i64, inclusive: bool) -> bool {
    if step > 0 {
        if inclusive {
            counter <= end
        } else {
            counter < end
        }
    } else if step < 0 {
        if inclusive {
            counter >= end
        } else {
            counter > end
        }
    } else {
        false
    }
}

pub fn next_counter(counter: i64, step: i64) -> Option<i64> {
    counter.checked_add(step)
}
