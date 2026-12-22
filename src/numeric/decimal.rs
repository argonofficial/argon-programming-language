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

use super::bigint::BigInt;
use std::cmp::Ordering;
use std::fmt;

pub const MAX_SCALE: u32 = 10_000;
pub const DECIMAL_DIGITS: usize = 34;
pub const LONG_DIVISION_DIGITS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    HalfUp,
    HalfEven,
    Down,
    Up,
    Floor,
    Ceiling,
}

impl Rounding {
    pub fn from_name(name: &str) -> Option<Rounding> {
        match name {
            "half_up" => Some(Rounding::HalfUp),
            "half_even" => Some(Rounding::HalfEven),
            "down" => Some(Rounding::Down),
            "up" => Some(Rounding::Up),
            "floor" => Some(Rounding::Floor),
            "ceiling" => Some(Rounding::Ceiling),
            _ => None,
        }
    }

    pub const NAMES: &'static str = "half_up, half_even, down, up, floor or ceiling";
}

#[derive(Clone, Debug)]
pub struct BigDecimal {
    int: BigInt,
    scale: u32,
}

impl BigDecimal {
    pub fn zero() -> BigDecimal {
        BigDecimal { int: BigInt::zero(), scale: 0 }
    }

    pub fn from_bigint(int: BigInt) -> BigDecimal {
        BigDecimal { int, scale: 0 }
    }

    pub fn from_i64(value: i64) -> BigDecimal {
        BigDecimal::from_bigint(BigInt::from_i64(value))
    }

    pub fn from_parts(int: BigInt, scale: u32) -> BigDecimal {
        BigDecimal { int, scale }
    }

    pub fn unscaled(&self) -> &BigInt {
        &self.int
    }

    pub fn scale(&self) -> u32 {
        self.scale
    }

    pub fn is_zero(&self) -> bool {
        self.int.is_zero()
    }

    pub fn is_negative(&self) -> bool {
        self.int.is_negative()
    }

    pub fn signum(&self) -> i32 {
        self.int.signum()
    }

    pub fn negated(&self) -> BigDecimal {
        BigDecimal { int: self.int.negated(), scale: self.scale }
    }

    pub fn abs(&self) -> BigDecimal {
        BigDecimal { int: self.int.abs(), scale: self.scale }
    }

    pub fn digit_count(&self) -> usize {
        self.int.digit_count()
    }

    pub fn parse(text: &str) -> Result<BigDecimal, &'static str> {
        let text = text.trim();
        let (negative, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exponent) = match rest.find(['e', 'E']) {
            Some(position) => (&rest[..position], Some(&rest[position + 1..])),
            None => (rest, None),
        };
        let (whole, fraction) = match mantissa.find('.') {
            Some(position) => (&mantissa[..position], &mantissa[position + 1..]),
            None => (mantissa, ""),
        };
        if whole.is_empty() && fraction.is_empty() {
            return Err("it has no digits");
        }
        if !whole.bytes().chain(fraction.bytes()).all(|byte| byte.is_ascii_digit()) {
            return Err("it contains a character that is not a digit");
        }
        let exponent: i64 = match exponent {
            None => 0,
            Some(text) => {
                let parsed: i64 = text.parse().map_err(|_| "its exponent is not a valid integer")?;
                if parsed.unsigned_abs() > u64::from(MAX_SCALE) {
                    return Err("its exponent is out of range");
                }
                parsed
            }
        };
        let digits = format!("{whole}{fraction}");
        let mut int = BigInt::parse(&digits).ok_or("it has no digits")?;
        let scale = fraction.len() as i64 - exponent;
        let scale = if scale < 0 {
            int = int.mul(&BigInt::pow10(scale.unsigned_abs() as u32));
            0
        } else if scale > i64::from(MAX_SCALE) {
            return Err("it has too many decimal places");
        } else {
            scale as u32
        };
        if negative {
            int = int.negated();
        }
        Ok(BigDecimal { int, scale })
    }

    pub fn from_f64_exact(value: f64) -> Option<BigDecimal> {
        if !value.is_finite() {
            return None;
        }
        let bits = value.to_bits();
        let negative = bits >> 63 == 1;
        let exponent = ((bits >> 52) & 0x7FF) as i64;
        let fraction = bits & ((1u64 << 52) - 1);
        let (mantissa, exponent) = if exponent == 0 {
            (fraction, -1074)
        } else {
            (fraction | (1u64 << 52), exponent - 1075)
        };
        let mantissa = BigInt::from_u64(mantissa);
        let mut result = if exponent >= 0 {
            BigDecimal::from_bigint(mantissa.shift_left(exponent as u64))
        } else {
            let places = exponent.unsigned_abs() as u32;
            BigDecimal { int: mantissa.mul(&BigInt::from_u64(5).pow(u64::from(places))), scale: places }
        };
        if negative {
            result = result.negated();
        }
        Some(result.normalized())
    }

    pub fn from_f64_shortest(value: f64) -> Option<BigDecimal> {
        if !value.is_finite() {
            return None;
        }
        BigDecimal::parse(&format!("{value:?}")).ok()
    }

    pub fn to_f64(&self) -> f64 {
        format!("{}e-{}", self.int, self.scale).parse().unwrap_or(f64::NAN)
    }

    pub fn normalized(&self) -> BigDecimal {
        let mut int = self.int.clone();
        let mut scale = self.scale;
        let ten = BigInt::from_u64(10);
        while scale > 0 {
            match int.divrem(&ten) {
                Some((quotient, remainder)) if remainder.is_zero() => {
                    int = quotient;
                    scale -= 1;
                }
                _ => break,
            }
        }
        BigDecimal { int, scale }
    }

    fn strip_to(mut self, minimum_scale: u32) -> BigDecimal {
        let ten = BigInt::from_u64(10);
        while self.scale > minimum_scale {
            match self.int.divrem(&ten) {
                Some((quotient, remainder)) if remainder.is_zero() => {
                    self.int = quotient;
                    self.scale -= 1;
                }
                _ => break,
            }
        }
        self
    }

    fn aligned(&self, other: &BigDecimal) -> (BigInt, BigInt, u32) {
        match self.scale.cmp(&other.scale) {
            Ordering::Equal => (self.int.clone(), other.int.clone(), self.scale),
            Ordering::Less => (
                self.int.mul(&BigInt::pow10(other.scale - self.scale)),
                other.int.clone(),
                other.scale,
            ),
            Ordering::Greater => (
                self.int.clone(),
                other.int.mul(&BigInt::pow10(self.scale - other.scale)),
                self.scale,
            ),
        }
    }

    pub fn add(&self, other: &BigDecimal) -> BigDecimal {
        let (a, b, scale) = self.aligned(other);
        BigDecimal { int: a.add(&b), scale }
    }

    pub fn sub(&self, other: &BigDecimal) -> BigDecimal {
        let (a, b, scale) = self.aligned(other);
        BigDecimal { int: a.sub(&b), scale }
    }

    pub fn mul(&self, other: &BigDecimal) -> BigDecimal {
        BigDecimal { int: self.int.mul(&other.int), scale: self.scale + other.scale }
    }

    pub fn rem(&self, other: &BigDecimal) -> Option<BigDecimal> {
        let (a, b, scale) = self.aligned(other);
        let (_, remainder) = a.divrem(&b)?;
        Some(BigDecimal { int: remainder, scale })
    }

    pub fn div(&self, other: &BigDecimal, digits: usize) -> Option<BigDecimal> {
        if other.is_zero() {
            return None;
        }
        if self.is_zero() {
            return Some(BigDecimal::zero());
        }
        let ideal_scale = (i64::from(self.scale) - i64::from(other.scale)).max(0) as u32;
        let extra = (digits as i64 + 2 + other.digit_count() as i64 - self.digit_count() as i64).max(0);
        let numerator = self.int.mul(&BigInt::pow10(extra as u32));
        let (quotient, remainder) = numerator.divrem(&other.int)?;
        let exact = remainder.is_zero();
        let mut scale = extra + i64::from(self.scale) - i64::from(other.scale);
        let mut int = quotient;
        if !exact {
            let sticky = BigInt::from_i64(i64::from(self.int.signum() * other.int.signum()));
            int = int.mul(&BigInt::from_u64(10)).add(&sticky);
            scale += 1;
        }
        let value = if scale < 0 {
            BigDecimal { int: int.mul(&BigInt::pow10(scale.unsigned_abs() as u32)), scale: 0 }
        } else {
            BigDecimal { int, scale: scale as u32 }
        };
        Some(value.round_significant(digits).strip_to(ideal_scale))
    }

    pub fn round_significant(&self, digits: usize) -> BigDecimal {
        let total = self.digit_count();
        if total <= digits {
            return self.clone();
        }
        let dropped = (total - digits) as u32;
        let rounded = round_division(&self.int, &BigInt::pow10(dropped), Rounding::HalfEven);
        if self.scale >= dropped {
            BigDecimal { int: rounded, scale: self.scale - dropped }
        } else {
            BigDecimal { int: rounded.mul(&BigInt::pow10(dropped - self.scale)), scale: 0 }
        }
    }

    pub fn round_to_scale(&self, places: u32, mode: Rounding) -> BigDecimal {
        match self.scale.cmp(&places) {
            Ordering::Equal => self.clone(),
            Ordering::Less => BigDecimal {
                int: self.int.mul(&BigInt::pow10(places - self.scale)),
                scale: places,
            },
            Ordering::Greater => BigDecimal {
                int: round_division(&self.int, &BigInt::pow10(self.scale - places), mode),
                scale: places,
            },
        }
    }

    pub fn to_integer(&self, mode: Rounding) -> BigInt {
        self.round_to_scale(0, mode).int
    }
}

fn round_division(numerator: &BigInt, divisor: &BigInt, mode: Rounding) -> BigInt {
    let Some((quotient, remainder)) = numerator.divrem(divisor) else {
        return BigInt::zero();
    };
    if remainder.is_zero() {
        return quotient;
    }
    let negative = numerator.is_negative();
    let away = if negative { BigInt::from_i64(-1) } else { BigInt::one() };
    let twice = remainder.abs().add(&remainder.abs());
    let round_away = match mode {
        Rounding::Down => false,
        Rounding::Up => true,
        Rounding::Floor => negative,
        Rounding::Ceiling => !negative,
        Rounding::HalfUp => twice.cmp(divisor) != Ordering::Less,
        Rounding::HalfEven => match twice.cmp(divisor) {
            Ordering::Greater => true,
            Ordering::Equal => !quotient.is_even(),
            Ordering::Less => false,
        },
    };
    if round_away {
        quotient.add(&away)
    } else {
        quotient
    }
}

impl PartialEq for BigDecimal {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for BigDecimal {}

impl PartialOrd for BigDecimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BigDecimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b, _) = self.aligned(other);
        a.cmp(&b)
    }
}

impl fmt::Display for BigDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.int.abs().to_string();
        let sign = if self.int.is_negative() { "-" } else { "" };
        let scale = self.scale as usize;
        if scale == 0 {
            return write!(f, "{sign}{digits}");
        }
        let padded = if digits.len() <= scale {
            format!("{}{digits}", "0".repeat(scale - digits.len() + 1))
        } else {
            digits
        };
        let split = padded.len() - scale;
        write!(f, "{sign}{}.{}", &padded[..split], &padded[split..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> BigDecimal {
        BigDecimal::parse(text).unwrap()
    }

    #[test]
    fn parsing_and_display_keep_the_written_scale() {
        assert_eq!(dec("1.10").to_string(), "1.10");
        assert_eq!(dec("-0.005").to_string(), "-0.005");
        assert_eq!(dec("12").to_string(), "12");
        assert_eq!(dec("1.5e3").to_string(), "1500");
        assert_eq!(dec("15e-3").to_string(), "0.015");
        assert_eq!(dec(".5").to_string(), "0.5");
        assert_eq!(dec("7.").to_string(), "7");
        assert!(BigDecimal::parse("").is_err());
        assert!(BigDecimal::parse("1.2.3").is_err());
        assert!(BigDecimal::parse("abc").is_err());
        assert!(BigDecimal::parse("1e999999").is_err());
    }

    #[test]
    fn exact_addition_has_no_binary_error() {
        assert_eq!(dec("0.1").add(&dec("0.2")), dec("0.3"));
        assert_eq!(dec("0.1").add(&dec("0.2")).to_string(), "0.3");
        assert_eq!(dec("1.10").add(&dec("1.20")).to_string(), "2.30");
        assert_eq!(dec("5").sub(&dec("0.25")).to_string(), "4.75");
        assert_eq!(dec("1.5").mul(&dec("1.5")).to_string(), "2.25");
    }

    #[test]
    fn comparison_ignores_trailing_zeros() {
        assert_eq!(dec("2.50"), dec("2.5"));
        assert!(dec("2.5") < dec("2.51"));
        assert!(dec("-3") < dec("-2.9999"));
    }

    #[test]
    fn division_rounds_to_the_requested_digits() {
        assert_eq!(dec("1").div(&dec("4"), 34).unwrap().to_string(), "0.25");
        assert_eq!(dec("1").div(&dec("3"), 10).unwrap().to_string(), "0.3333333333");
        assert_eq!(dec("2").div(&dec("3"), 10).unwrap().to_string(), "0.6666666667");
        assert_eq!(dec("100").div(&dec("4"), 34).unwrap().to_string(), "25");
        assert_eq!(dec("-7").div(&dec("2"), 34).unwrap().to_string(), "-3.5");
        assert_eq!(dec("1.00").div(&dec("8"), 34).unwrap().to_string(), "0.125");
        assert_eq!(dec("0").div(&dec("3"), 10).unwrap().to_string(), "0");
        assert!(dec("1").div(&dec("0"), 10).is_none());
        let third = dec("1").div(&dec("3"), 34).unwrap();
        assert_eq!(third.to_string(), format!("0.{}", "3".repeat(34)));
    }

    #[test]
    fn remainder_keeps_the_dividend_sign() {
        assert_eq!(dec("7.5").rem(&dec("2")).unwrap().to_string(), "1.5");
        assert_eq!(dec("-7.5").rem(&dec("2")).unwrap().to_string(), "-1.5");
        assert!(dec("1").rem(&dec("0")).is_none());
    }

    #[test]
    fn rounding_modes() {
        let value = dec("2.345");
        assert_eq!(value.round_to_scale(2, Rounding::HalfUp).to_string(), "2.35");
        assert_eq!(value.round_to_scale(2, Rounding::HalfEven).to_string(), "2.34");
        assert_eq!(value.round_to_scale(2, Rounding::Down).to_string(), "2.34");
        assert_eq!(value.round_to_scale(2, Rounding::Up).to_string(), "2.35");
        assert_eq!(dec("-2.345").round_to_scale(2, Rounding::HalfUp).to_string(), "-2.35");
        assert_eq!(dec("-2.345").round_to_scale(2, Rounding::Floor).to_string(), "-2.35");
        assert_eq!(dec("-2.345").round_to_scale(2, Rounding::Ceiling).to_string(), "-2.34");
        assert_eq!(dec("2.5").round_to_scale(4, Rounding::HalfUp).to_string(), "2.5000");
        assert_eq!(dec("2.5").to_integer(Rounding::HalfUp).to_string(), "3");
        assert_eq!(dec("-2.5").to_integer(Rounding::HalfUp).to_string(), "-3");
        assert_eq!(dec("2.5").to_integer(Rounding::HalfEven).to_string(), "2");
    }

    #[test]
    fn significant_digit_rounding() {
        let long = dec("1.23456789012345678901234567890123456789");
        assert_eq!(long.round_significant(34).to_string(), "1.234567890123456789012345678901235");
        assert_eq!(dec("999999").round_significant(3).to_string(), "1000000");
        assert_eq!(dec("12.5").round_significant(10).to_string(), "12.5");
    }

    #[test]
    fn float_conversions() {
        assert_eq!(BigDecimal::from_f64_exact(0.5).unwrap().to_string(), "0.5");
        assert_eq!(BigDecimal::from_f64_exact(-8.0).unwrap().to_string(), "-8");
        assert_eq!(
            BigDecimal::from_f64_exact(0.1).unwrap().to_string(),
            "0.1000000000000000055511151231257827021181583404541015625"
        );
        assert_eq!(BigDecimal::from_f64_shortest(0.1).unwrap().to_string(), "0.1");
        assert_eq!(BigDecimal::from_f64_shortest(1e21).unwrap().to_string(), "1000000000000000000000");
        assert_eq!(dec("0.1").to_f64(), 0.1);
        assert_eq!(dec("1e-5").to_f64(), 1e-5);
        assert!(BigDecimal::from_f64_exact(f64::INFINITY).is_none());
    }

    #[test]
    fn normalization_strips_trailing_zeros() {
        let value = dec("12.3400").normalized();
        assert_eq!(value.to_string(), "12.34");
        assert_eq!(value.scale(), 2);
        assert_eq!(dec("100").normalized().to_string(), "100");
    }
}
