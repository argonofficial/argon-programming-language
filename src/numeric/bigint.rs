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

use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct BigInt {
    negative: bool,
    magnitude: Vec<u32>,
}

fn trim(magnitude: &mut Vec<u32>) {
    while magnitude.last() == Some(&0) {
        magnitude.pop();
    }
}

fn compare_magnitudes(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for (x, y) in a.iter().rev().zip(b.iter().rev()) {
        if x != y {
            return x.cmp(y);
        }
    }
    Ordering::Equal
}

fn add_magnitudes(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut result = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u64;
    for (index, &limb) in long.iter().enumerate() {
        let sum = u64::from(limb) + u64::from(short.get(index).copied().unwrap_or(0)) + carry;
        result.push(sum as u32);
        carry = sum >> 32;
    }
    if carry > 0 {
        result.push(carry as u32);
    }
    result
}

fn subtract_magnitudes(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut result = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (index, &limb) in a.iter().enumerate() {
        let mut difference =
            i64::from(limb) - i64::from(b.get(index).copied().unwrap_or(0)) - borrow;
        if difference < 0 {
            difference += 1 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        result.push(difference as u32);
    }
    trim(&mut result);
    result
}

fn multiply_magnitudes(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut result = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let cell = u64::from(result[i + j]) + u64::from(x) * u64::from(y) + carry;
            result[i + j] = cell as u32;
            carry = cell >> 32;
        }
        result[i + b.len()] = carry as u32;
    }
    trim(&mut result);
    result
}

fn divide_small(a: &[u32], divisor: u32) -> (Vec<u32>, u32) {
    let mut quotient = vec![0u32; a.len()];
    let mut remainder = 0u64;
    for index in (0..a.len()).rev() {
        let current = (remainder << 32) | u64::from(a[index]);
        quotient[index] = (current / u64::from(divisor)) as u32;
        remainder = current % u64::from(divisor);
    }
    trim(&mut quotient);
    (quotient, remainder as u32)
}

fn shift_left_bits(a: &[u32], shift: u32, extra_limb: bool) -> Vec<u32> {
    let mut result = Vec::with_capacity(a.len() + 1);
    if shift == 0 {
        result.extend_from_slice(a);
        if extra_limb {
            result.push(0);
        }
        return result;
    }
    let mut carry = 0u32;
    for &limb in a {
        result.push((limb << shift) | carry);
        carry = limb >> (32 - shift);
    }
    if extra_limb {
        result.push(carry);
    }
    result
}

fn divide_magnitudes(dividend: &[u32], divisor: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if compare_magnitudes(dividend, divisor) == Ordering::Less {
        return (Vec::new(), dividend.to_vec());
    }
    if divisor.len() == 1 {
        let (quotient, remainder) = divide_small(dividend, divisor[0]);
        let remainder = if remainder == 0 { Vec::new() } else { vec![remainder] };
        return (quotient, remainder);
    }
    let n = divisor.len();
    let m = dividend.len();
    let shift = divisor[n - 1].leading_zeros();
    let vn = shift_left_bits(divisor, shift, false);
    let mut un = shift_left_bits(dividend, shift, true);
    let mut quotient = vec![0u32; m - n + 1];
    const BASE: u64 = 1 << 32;
    for j in (0..=m - n).rev() {
        let numerator = (u64::from(un[j + n]) << 32) | u64::from(un[j + n - 1]);
        let mut qhat = numerator / u64::from(vn[n - 1]);
        let mut rhat = numerator % u64::from(vn[n - 1]);
        while qhat >= BASE || qhat * u64::from(vn[n - 2]) > ((rhat << 32) | u64::from(un[j + n - 2])) {
            qhat -= 1;
            rhat += u64::from(vn[n - 1]);
            if rhat >= BASE {
                break;
            }
        }
        let mut borrow = 0i64;
        for i in 0..n {
            let product = qhat * u64::from(vn[i]);
            let difference = i64::from(un[i + j]) - borrow - (product & 0xFFFF_FFFF) as i64;
            un[i + j] = difference as u32;
            borrow = (product >> 32) as i64 - (difference >> 32);
        }
        let difference = i64::from(un[j + n]) - borrow;
        un[j + n] = difference as u32;
        if difference < 0 {
            qhat -= 1;
            let mut carry = 0u64;
            for i in 0..n {
                let sum = u64::from(un[i + j]) + u64::from(vn[i]) + carry;
                un[i + j] = sum as u32;
                carry = sum >> 32;
            }
            un[j + n] = (u64::from(un[j + n]) + carry) as u32;
        }
        quotient[j] = qhat as u32;
    }
    trim(&mut quotient);
    let mut remainder = vec![0u32; n];
    for i in 0..n {
        let high = if shift == 0 { 0 } else { un.get(i + 1).copied().unwrap_or(0) << (32 - shift) };
        remainder[i] = if shift == 0 { un[i] } else { (un[i] >> shift) | high };
    }
    trim(&mut remainder);
    (quotient, remainder)
}

impl BigInt {
    pub fn zero() -> BigInt {
        BigInt::default()
    }

    pub fn one() -> BigInt {
        BigInt::from_u64(1)
    }

    fn from_parts(negative: bool, mut magnitude: Vec<u32>) -> BigInt {
        trim(&mut magnitude);
        let negative = negative && !magnitude.is_empty();
        BigInt { negative, magnitude }
    }

    pub fn from_u64(value: u64) -> BigInt {
        BigInt::from_parts(false, vec![value as u32, (value >> 32) as u32])
    }

    pub fn from_i64(value: i64) -> BigInt {
        let mut result = BigInt::from_u64(value.unsigned_abs());
        result.negative = value < 0;
        result
    }

    pub fn from_u128(value: u128) -> BigInt {
        BigInt::from_parts(
            false,
            vec![value as u32, (value >> 32) as u32, (value >> 64) as u32, (value >> 96) as u32],
        )
    }

    pub fn is_zero(&self) -> bool {
        self.magnitude.is_empty()
    }

    pub fn is_negative(&self) -> bool {
        self.negative
    }

    pub fn is_even(&self) -> bool {
        self.magnitude.first().map_or(true, |limb| limb & 1 == 0)
    }

    pub fn signum(&self) -> i32 {
        if self.is_zero() {
            0
        } else if self.negative {
            -1
        } else {
            1
        }
    }

    pub fn negated(&self) -> BigInt {
        BigInt::from_parts(!self.negative, self.magnitude.clone())
    }

    pub fn abs(&self) -> BigInt {
        BigInt::from_parts(false, self.magnitude.clone())
    }

    pub fn to_i64(&self) -> Option<i64> {
        if self.magnitude.len() > 2 {
            return None;
        }
        let low = u64::from(self.magnitude.first().copied().unwrap_or(0));
        let high = u64::from(self.magnitude.get(1).copied().unwrap_or(0));
        let magnitude = (high << 32) | low;
        if self.negative {
            if magnitude <= 1 << 63 {
                Some((magnitude as i64).wrapping_neg())
            } else {
                None
            }
        } else {
            i64::try_from(magnitude).ok()
        }
    }

    pub fn bit_length(&self) -> u64 {
        match self.magnitude.last() {
            None => 0,
            Some(top) => (self.magnitude.len() as u64 - 1) * 32 + u64::from(32 - top.leading_zeros()),
        }
    }

    pub fn parse(text: &str) -> Option<BigInt> {
        let (negative, digits) = match text.as_bytes().first()? {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let mut magnitude: Vec<u32> = Vec::new();
        let head = digits.len() % 9;
        let mut chunks: Vec<&str> = Vec::new();
        if head > 0 {
            chunks.push(&digits[..head]);
        }
        let mut position = head;
        while position < digits.len() {
            chunks.push(&digits[position..position + 9]);
            position += 9;
        }
        for chunk in chunks {
            let scale = 10u64.pow(chunk.len() as u32);
            let mut carry: u64 = chunk.parse().ok()?;
            for limb in magnitude.iter_mut() {
                let cell = u64::from(*limb) * scale + carry;
                *limb = cell as u32;
                carry = cell >> 32;
            }
            while carry > 0 {
                magnitude.push(carry as u32);
                carry >>= 32;
            }
        }
        Some(BigInt::from_parts(negative, magnitude))
    }

    pub fn add(&self, other: &BigInt) -> BigInt {
        if self.negative == other.negative {
            return BigInt::from_parts(self.negative, add_magnitudes(&self.magnitude, &other.magnitude));
        }
        match compare_magnitudes(&self.magnitude, &other.magnitude) {
            Ordering::Equal => BigInt::zero(),
            Ordering::Greater => {
                BigInt::from_parts(self.negative, subtract_magnitudes(&self.magnitude, &other.magnitude))
            }
            Ordering::Less => {
                BigInt::from_parts(other.negative, subtract_magnitudes(&other.magnitude, &self.magnitude))
            }
        }
    }

    pub fn sub(&self, other: &BigInt) -> BigInt {
        self.add(&other.negated())
    }

    pub fn mul(&self, other: &BigInt) -> BigInt {
        BigInt::from_parts(
            self.negative != other.negative,
            multiply_magnitudes(&self.magnitude, &other.magnitude),
        )
    }

    pub fn divrem(&self, other: &BigInt) -> Option<(BigInt, BigInt)> {
        if other.is_zero() {
            return None;
        }
        let (quotient, remainder) = divide_magnitudes(&self.magnitude, &other.magnitude);
        Some((
            BigInt::from_parts(self.negative != other.negative, quotient),
            BigInt::from_parts(self.negative, remainder),
        ))
    }

    pub fn divrem_floor(&self, other: &BigInt) -> Option<(BigInt, BigInt)> {
        let (quotient, remainder) = self.divrem(other)?;
        if !remainder.is_zero() && (remainder.negative != other.negative) {
            Some((quotient.sub(&BigInt::one()), remainder.add(other)))
        } else {
            Some((quotient, remainder))
        }
    }

    pub fn pow(&self, mut exponent: u64) -> BigInt {
        let mut result = BigInt::one();
        let mut base = self.clone();
        while exponent > 0 {
            if exponent & 1 == 1 {
                result = result.mul(&base);
            }
            exponent >>= 1;
            if exponent > 0 {
                base = base.mul(&base);
            }
        }
        result
    }

    pub fn pow10(exponent: u32) -> BigInt {
        BigInt::from_u64(10).pow(u64::from(exponent))
    }

    pub fn shift_left(&self, bits: u64) -> BigInt {
        if self.is_zero() {
            return BigInt::zero();
        }
        let limbs = (bits / 32) as usize;
        let shift = (bits % 32) as u32;
        let mut magnitude = vec![0u32; limbs];
        magnitude.extend(shift_left_bits(&self.magnitude, shift, true));
        BigInt::from_parts(self.negative, magnitude)
    }

    pub fn shift_right_magnitude(&self, bits: u64) -> BigInt {
        let limbs = (bits / 32) as usize;
        let shift = (bits % 32) as u32;
        if limbs >= self.magnitude.len() {
            return BigInt::zero();
        }
        let source = &self.magnitude[limbs..];
        let mut magnitude = Vec::with_capacity(source.len());
        for (index, &limb) in source.iter().enumerate() {
            let high = source.get(index + 1).copied().unwrap_or(0);
            magnitude.push(if shift == 0 { limb } else { (limb >> shift) | (high << (32 - shift)) });
        }
        BigInt::from_parts(self.negative, magnitude)
    }

    pub fn low_bits_nonzero(&self, bits: u64) -> bool {
        let limbs = (bits / 32) as usize;
        let shift = (bits % 32) as u32;
        for (index, &limb) in self.magnitude.iter().enumerate() {
            if index < limbs && limb != 0 {
                return true;
            }
            if index == limbs {
                return shift > 0 && limb & ((1u32 << shift) - 1) != 0;
            }
        }
        false
    }

    pub fn to_f64(&self) -> f64 {
        let length = self.bit_length();
        let magnitude = if length <= 64 {
            let low = u64::from(self.magnitude.first().copied().unwrap_or(0));
            let high = u64::from(self.magnitude.get(1).copied().unwrap_or(0));
            ((high << 32) | low) as f64
        } else {
            let shift = length - 64;
            let top = self.shift_right_magnitude(shift);
            let low = u64::from(top.magnitude.first().copied().unwrap_or(0));
            let high = u64::from(top.magnitude.get(1).copied().unwrap_or(0));
            let mut bits = (high << 32) | low;
            if self.low_bits_nonzero(shift) {
                bits |= 1;
            }
            let value = bits as f64;
            if shift > 2000 {
                f64::INFINITY
            } else {
                value * 2f64.powi(shift.min(1100) as i32) * 2f64.powi(shift.saturating_sub(1100) as i32)
            }
        };
        if self.negative {
            -magnitude
        } else {
            magnitude
        }
    }

    pub fn from_f64_truncated(value: f64) -> Option<BigInt> {
        if !value.is_finite() {
            return None;
        }
        let bits = value.to_bits();
        let negative = bits >> 63 == 1;
        let exponent = ((bits >> 52) & 0x7FF) as i64;
        let fraction = bits & ((1u64 << 52) - 1);
        if exponent == 0 && fraction == 0 {
            return Some(BigInt::zero());
        }
        let (mantissa, exponent) = if exponent == 0 {
            (fraction, -1074)
        } else {
            (fraction | (1u64 << 52), exponent - 1075)
        };
        let magnitude = BigInt::from_u64(mantissa);
        let magnitude = if exponent >= 0 {
            magnitude.shift_left(exponent as u64)
        } else {
            magnitude.shift_right_magnitude(exponent.unsigned_abs())
        };
        Some(BigInt::from_parts(negative, magnitude.magnitude))
    }

    pub fn from_bytes_be(bytes: &[u8], negative: bool) -> BigInt {
        let mut magnitude = Vec::with_capacity(bytes.len() / 4 + 1);
        for chunk in bytes.rchunks(4) {
            let mut limb = 0u32;
            for &byte in chunk {
                limb = (limb << 8) | u32::from(byte);
            }
            magnitude.push(limb);
        }
        BigInt::from_parts(negative, magnitude)
    }

    pub fn to_bytes_be(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.magnitude.len() * 4);
        for limb in self.magnitude.iter().rev() {
            bytes.extend_from_slice(&limb.to_be_bytes());
        }
        let first = bytes.iter().position(|&byte| byte != 0).unwrap_or(bytes.len());
        bytes.split_off(first)
    }

    pub fn digit_count(&self) -> usize {
        if self.is_zero() {
            1
        } else {
            self.abs().to_string().len()
        }
    }

    pub fn isqrt(&self) -> Option<BigInt> {
        if self.negative {
            return None;
        }
        if self.is_zero() {
            return Some(BigInt::zero());
        }
        let mut x = BigInt::one().shift_left((self.bit_length() + 1) / 2);
        loop {
            let (quotient, _) = self.divrem(&x)?;
            let next = x.add(&quotient).shift_right_magnitude(1);
            if next.cmp(&x) != Ordering::Less {
                return Some(x);
            }
            x = next;
        }
    }

    pub fn gcd(&self, other: &BigInt) -> BigInt {
        let mut a = self.abs();
        let mut b = other.abs();
        while !b.is_zero() {
            let remainder = a.divrem(&b).map(|(_, r)| r).unwrap_or_default();
            a = b;
            b = remainder;
        }
        a
    }

    pub fn pow_mod(&self, exponent: &BigInt, modulus: &BigInt) -> Option<BigInt> {
        if modulus.is_zero() || exponent.negative {
            return None;
        }
        let modulus = modulus.abs();
        let mut result = BigInt::one().divrem_floor(&modulus)?.1;
        let mut base = self.divrem_floor(&modulus)?.1;
        let bits = exponent.bit_length();
        for index in 0..bits {
            if !exponent.shift_right_magnitude(index).is_even() {
                result = result.mul(&base).divrem_floor(&modulus)?.1;
            }
            base = base.mul(&base).divrem_floor(&modulus)?.1;
        }
        Some(result)
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BigInt {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => compare_magnitudes(&self.magnitude, &other.magnitude),
            (true, true) => compare_magnitudes(&other.magnitude, &self.magnitude),
        }
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_zero() {
            return f.write_str("0");
        }
        let mut chunks: Vec<u32> = Vec::new();
        let mut current = self.magnitude.clone();
        while !current.is_empty() {
            let (quotient, remainder) = divide_small(&current, 1_000_000_000);
            chunks.push(remainder);
            current = quotient;
        }
        let mut text = String::new();
        if self.negative {
            text.push('-');
        }
        let mut iterator = chunks.iter().rev();
        if let Some(first) = iterator.next() {
            text.push_str(&first.to_string());
        }
        for chunk in iterator {
            text.push_str(&format!("{chunk:09}"));
        }
        f.write_str(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big(value: i128) -> BigInt {
        BigInt::parse(&value.to_string()).unwrap()
    }

    struct Xorshift(u64);

    impl Xorshift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn parse_and_display_round_trip() {
        for text in ["0", "7", "-7", "4294967296", "-18446744073709551616", "123456789012345678901234567890123456789"] {
            assert_eq!(BigInt::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(BigInt::parse("+5").unwrap().to_string(), "5");
        assert_eq!(BigInt::parse("-0").unwrap().to_string(), "0");
        assert!(BigInt::parse("").is_none());
        assert!(BigInt::parse("-").is_none());
        assert!(BigInt::parse("12a").is_none());
    }

    #[test]
    fn arithmetic_matches_i128() {
        let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15);
        for _ in 0..2000 {
            let a = (rng.next() as i64 as i128) >> (rng.next() % 40);
            let b = (rng.next() as i64 as i128) >> (rng.next() % 40);
            assert_eq!(big(a).add(&big(b)), big(a + b));
            assert_eq!(big(a).sub(&big(b)), big(a - b));
            assert_eq!(big(a).mul(&big(b)), big(a * b));
            if b != 0 {
                let (q, r) = big(a).divrem(&big(b)).unwrap();
                assert_eq!(q, big(a / b), "{a} / {b}");
                assert_eq!(r, big(a % b), "{a} % {b}");
            }
            assert_eq!(big(a).cmp(&big(b)), a.cmp(&b));
        }
    }

    #[test]
    fn long_division_reconstructs_the_dividend() {
        let mut rng = Xorshift(0xDEAD_BEEF_CAFE_F00D);
        for _ in 0..500 {
            let dividend_limbs = 1 + (rng.next() % 12) as usize;
            let divisor_limbs = 1 + (rng.next() % 6) as usize;
            let make = |rng: &mut Xorshift, limbs: usize| {
                let bytes: Vec<u8> = (0..limbs * 4).map(|_| rng.next() as u8).collect();
                BigInt::from_bytes_be(&bytes, rng.next() % 2 == 0)
            };
            let a = make(&mut rng, dividend_limbs);
            let b = make(&mut rng, divisor_limbs);
            if b.is_zero() {
                continue;
            }
            let (q, r) = a.divrem(&b).unwrap();
            assert_eq!(q.mul(&b).add(&r), a);
            assert!(r.abs() < b.abs());
        }
    }

    #[test]
    fn floor_division_rounds_toward_negative_infinity() {
        let (q, r) = big(-7).divrem_floor(&big(2)).unwrap();
        assert_eq!((q, r), (big(-4), big(1)));
        let (q, r) = big(7).divrem_floor(&big(-2)).unwrap();
        assert_eq!((q, r), (big(-4), big(-1)));
        assert!(big(1).divrem(&BigInt::zero()).is_none());
    }

    #[test]
    fn powers_and_factorials() {
        assert_eq!(big(2).pow(100).to_string(), "1267650600228229401496703205376");
        let mut factorial = BigInt::one();
        for n in 1..=30u64 {
            factorial = factorial.mul(&BigInt::from_u64(n));
        }
        assert_eq!(factorial.to_string(), "265252859812191058636308480000000");
        assert_eq!(BigInt::pow10(20).to_string(), "100000000000000000000");
    }

    #[test]
    fn conversions() {
        assert_eq!(big(i64::MIN as i128).to_i64(), Some(i64::MIN));
        assert_eq!(big(i64::MAX as i128).to_i64(), Some(i64::MAX));
        assert_eq!(big(i64::MAX as i128 + 1).to_i64(), None);
        assert_eq!(big(i64::MIN as i128 - 1).to_i64(), None);
        assert_eq!(big(1 << 70).to_f64(), 2f64.powi(70));
        assert_eq!(big(-(1 << 70)).to_f64(), -(2f64.powi(70)));
        assert_eq!(BigInt::from_f64_truncated(-12345.99).unwrap(), big(-12345));
        assert_eq!(BigInt::from_f64_truncated(1e20).unwrap().to_string(), "100000000000000000000");
        assert_eq!(BigInt::from_f64_truncated(0.5).unwrap(), BigInt::zero());
        assert!(BigInt::from_f64_truncated(f64::NAN).is_none());
        assert_eq!(BigInt::pow10(400).to_f64(), f64::INFINITY);
    }

    #[test]
    fn bytes_round_trip() {
        let value = BigInt::parse("123456789012345678901234567890").unwrap();
        assert_eq!(BigInt::from_bytes_be(&value.to_bytes_be(), false), value);
        assert_eq!(BigInt::from_bytes_be(&[1, 0], false), big(256));
        assert!(BigInt::zero().to_bytes_be().is_empty());
    }

    #[test]
    fn number_theory() {
        assert_eq!(big(48).gcd(&big(-18)), big(6));
        assert_eq!(big(4).pow_mod(&big(13), &big(497)).unwrap(), big(445));
        assert_eq!(big(1_000_000_007).isqrt().unwrap(), big(31622));
        let huge = BigInt::pow10(60);
        assert_eq!(huge.isqrt().unwrap(), BigInt::pow10(30));
        assert!(big(-1).isqrt().is_none());
    }

    #[test]
    fn shifts_and_bit_length() {
        assert_eq!(big(1).shift_left(100).bit_length(), 101);
        assert_eq!(big(1).shift_left(100).shift_right_magnitude(100), big(1));
        assert!(big(8).low_bits_nonzero(4));
        assert!(!big(8).low_bits_nonzero(3));
    }
}
