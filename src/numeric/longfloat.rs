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

use super::decimal::{BigDecimal, Rounding};
use std::cmp::Ordering;
use std::fmt;

pub const LONG_FLOAT_DIGITS: usize = 30;

#[derive(Clone, Copy, Debug)]
pub struct LongFloat {
    hi: f64,
    lo: f64,
}

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let virtual_b = sum - a;
    let error = (a - (sum - virtual_b)) + (b - virtual_b);
    (sum, error)
}

fn quick_two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    (sum, b - (sum - a))
}

fn two_product(a: f64, b: f64) -> (f64, f64) {
    let product = a * b;
    (product, a.mul_add(b, -product))
}

impl LongFloat {
    pub const ZERO: LongFloat = LongFloat { hi: 0.0, lo: 0.0 };
    pub const ONE: LongFloat = LongFloat { hi: 1.0, lo: 0.0 };

    pub fn from_f64(value: f64) -> LongFloat {
        LongFloat { hi: value, lo: 0.0 }
    }

    pub fn from_i64(value: i64) -> LongFloat {
        let hi = value as f64;
        let lo = (i128::from(value) - hi as i128) as f64;
        LongFloat { hi, lo }
    }

    pub fn hi(&self) -> f64 {
        self.hi
    }

    pub fn lo(&self) -> f64 {
        self.lo
    }

    pub fn is_finite(&self) -> bool {
        self.hi.is_finite() && self.lo.is_finite()
    }

    pub fn is_zero(&self) -> bool {
        self.hi == 0.0
    }

    pub fn signum(&self) -> i32 {
        if self.hi > 0.0 {
            1
        } else if self.hi < 0.0 {
            -1
        } else {
            0
        }
    }

    pub fn negated(&self) -> LongFloat {
        LongFloat { hi: -self.hi, lo: -self.lo }
    }

    pub fn abs(&self) -> LongFloat {
        if self.hi < 0.0 {
            self.negated()
        } else {
            *self
        }
    }

    pub fn add(&self, other: &LongFloat) -> LongFloat {
        let (sum, error) = two_sum(self.hi, other.hi);
        let (low_sum, low_error) = two_sum(self.lo, other.lo);
        let (sum, error) = quick_two_sum(sum, error + low_sum);
        let (hi, lo) = quick_two_sum(sum, error + low_error);
        LongFloat { hi, lo }
    }

    pub fn sub(&self, other: &LongFloat) -> LongFloat {
        self.add(&other.negated())
    }

    pub fn mul(&self, other: &LongFloat) -> LongFloat {
        let (product, error) = two_product(self.hi, other.hi);
        let error = error + (self.hi * other.lo + self.lo * other.hi);
        let (hi, lo) = quick_two_sum(product, error);
        LongFloat { hi, lo }
    }

    pub fn div(&self, other: &LongFloat) -> LongFloat {
        let first = self.hi / other.hi;
        let remainder = self.sub(&other.mul(&LongFloat::from_f64(first)));
        let second = remainder.hi / other.hi;
        let remainder = remainder.sub(&other.mul(&LongFloat::from_f64(second)));
        let third = remainder.hi / other.hi;
        let (hi, lo) = quick_two_sum(first, second);
        LongFloat { hi, lo }.add(&LongFloat::from_f64(third))
    }

    pub fn sqrt(&self) -> Option<LongFloat> {
        if self.hi < 0.0 {
            return None;
        }
        if self.hi == 0.0 {
            return Some(LongFloat::ZERO);
        }
        let guess = LongFloat::from_f64(self.hi.sqrt());
        let correction = self.sub(&guess.mul(&guess)).div(&LongFloat::from_f64(2.0 * guess.hi));
        Some(guess.add(&correction))
    }

    pub fn powi(&self, exponent: i64) -> LongFloat {
        let mut result = LongFloat::ONE;
        let mut base = *self;
        let mut remaining = exponent.unsigned_abs();
        while remaining > 0 {
            if remaining & 1 == 1 {
                result = result.mul(&base);
            }
            remaining >>= 1;
            if remaining > 0 {
                base = base.mul(&base);
            }
        }
        if exponent < 0 {
            LongFloat::ONE.div(&result)
        } else {
            result
        }
    }

    pub fn to_decimal(&self) -> BigDecimal {
        let hi = BigDecimal::from_f64_exact(self.hi).unwrap_or_else(BigDecimal::zero);
        let lo = BigDecimal::from_f64_exact(self.lo).unwrap_or_else(BigDecimal::zero);
        hi.add(&lo)
    }

    pub fn from_decimal(value: &BigDecimal) -> Option<LongFloat> {
        let hi = value.to_f64();
        if !hi.is_finite() {
            return None;
        }
        let rest = value.sub(&BigDecimal::from_f64_exact(hi)?);
        let lo = rest.to_f64();
        if !lo.is_finite() {
            return None;
        }
        let (hi, lo) = quick_two_sum(hi, lo);
        Some(LongFloat { hi, lo })
    }

    pub fn parse(text: &str) -> Result<LongFloat, &'static str> {
        let decimal = BigDecimal::parse(text)?;
        LongFloat::from_decimal(&decimal).ok_or("it is out of range")
    }

    pub fn remainder(&self, other: &LongFloat) -> Option<LongFloat> {
        let remainder = self.to_decimal().rem(&other.to_decimal())?;
        LongFloat::from_decimal(&remainder)
    }

    pub fn to_integer(&self, mode: Rounding) -> super::bigint::BigInt {
        self.to_decimal().to_integer(mode)
    }
}

impl PartialEq for LongFloat {
    fn eq(&self, other: &Self) -> bool {
        self.hi == other.hi && self.lo == other.lo
    }
}

impl PartialOrd for LongFloat {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match self.hi.partial_cmp(&other.hi)? {
            Ordering::Equal => self.lo.partial_cmp(&other.lo),
            other => Some(other),
        }
    }
}

impl fmt::Display for LongFloat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rounded = self.to_decimal().round_significant(LONG_FLOAT_DIGITS).normalized();
        if rounded.scale() == 0 {
            write!(f, "{rounded}.0")
        } else {
            write!(f, "{rounded}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> LongFloat {
        LongFloat::parse(text).unwrap()
    }

    #[test]
    fn display_trims_to_the_working_precision() {
        assert_eq!(parse("0.1").to_string(), "0.1");
        assert_eq!(parse("3").to_string(), "3.0");
        assert_eq!(parse("-2.5").to_string(), "-2.5");
        assert_eq!(parse("0").to_string(), "0.0");
        assert_eq!(parse("1e30").to_string(), "1000000000000000000000000000000.0");
    }

    #[test]
    fn precision_exceeds_a_double() {
        let a = parse("1.00000000000000000000000000001");
        assert_ne!(a, LongFloat::ONE);
        assert_eq!(a.to_string(), "1.00000000000000000000000000001");
        let sum = parse("0.1").add(&parse("0.2"));
        assert_eq!(sum.to_string(), "0.3");
    }

    #[test]
    fn arithmetic_is_accurate_to_about_thirty_digits() {
        let third = LongFloat::ONE.div(&LongFloat::from_i64(3));
        assert_eq!(third.to_string(), "0.333333333333333333333333333333");
        assert_eq!(third.mul(&LongFloat::from_i64(3)).to_string(), "1.0");
        let root = LongFloat::from_i64(2).sqrt().unwrap();
        assert_eq!(root.to_string(), "1.41421356237309504880168872421");
        assert!(root.mul(&root).sub(&LongFloat::from_i64(2)).abs().hi() < 1e-30);
        assert!(LongFloat::from_i64(-1).sqrt().is_none());
    }

    #[test]
    fn integers_convert_exactly() {
        assert_eq!(LongFloat::from_i64(i64::MAX).to_string(), "9223372036854775807.0");
        assert_eq!(LongFloat::from_i64(i64::MIN).to_string(), "-9223372036854775808.0");
    }

    #[test]
    fn powers_remainders_and_rounding() {
        assert_eq!(LongFloat::from_i64(3).powi(40).to_string(), "12157665459056928801.0");
        assert_eq!(LongFloat::from_i64(2).powi(-3).to_string(), "0.125");
        assert_eq!(parse("7.5").remainder(&parse("2")).unwrap().to_string(), "1.5");
        assert_eq!(parse("2.5").to_integer(Rounding::HalfUp).to_string(), "3");
        assert!(parse("1").remainder(&LongFloat::ZERO).is_none());
    }

    #[test]
    fn ordering_uses_both_halves() {
        let one = LongFloat::ONE;
        let above = parse("1.00000000000000000000000000001");
        assert!(above > one);
        assert!(one < above);
        assert!(parse("-1") < one);
        assert_eq!(parse("2.5"), parse("2.50"));
    }

    #[test]
    fn out_of_range_text_is_rejected() {
        assert!(LongFloat::parse("1e400").is_err());
        assert!(LongFloat::parse("abc").is_err());
    }
}
