//! The `binary` and `urandom` modules and the extended `random` module. Programs print only
//! deterministic facts (seeded results, lengths, ranges, memberships), so the VM and the
//! interpreter must produce identical output.

use argon::{ArgonError, ErrorKind};

fn run(source: &str) -> String {
    let vm = argon::run_source(source);
    let interpreted = argon::interpret_source(source);
    assert_eq!(vm, interpreted, "VM and interpreter disagree on:\n{source}");
    vm.unwrap_or_else(|e| panic!("program failed: {e}\n{source}")).trim_end().to_string()
}

fn fail(source: &str) -> ArgonError {
    let vm = argon::run_source(source).expect_err("expected an error");
    let interpreted = argon::interpret_source(source).expect_err("expected an error");
    assert_eq!(vm, interpreted, "VM and interpreter report different errors on:\n{source}");
    vm
}

fn lines(source: &str) -> Vec<String> {
    run(source).lines().map(str::to_string).collect()
}

#[test]
fn bit_operations() {
    let source = "\
import binary\n\
outln(binary.band(12, 10), binary.bor(12, 10), binary.bxor(12, 10), binary.bnot(0))\n\
outln(binary.shl(1, 10), binary.shr(-16, 2), binary.ushr(-1, 60), binary.shl(1, 63))\n\
outln(binary.rotl(1, 3), binary.rotr(1, 1, 8), binary.rotl(0x81, 1, 8), binary.rotr(1, 1), binary.rotl(5, 64))\n\
outln(binary.popcount(255), binary.popcount(-1), binary.leading_zeros(1), binary.trailing_zeros(8), binary.trailing_zeros(0))\n\
outln(binary.bit_length(255), binary.bit_length(0), binary.bit_length(-256))\n\
outln(binary.get_bit(5, 0), binary.get_bit(5, 1), binary.set_bit(0, 4), binary.set_bit(31, 0, false), binary.set_bit(0, 63))\n\
outln(binary.mask(5), binary.mask(0), binary.mask(64), binary.bswap(0x1234, 2), binary.bswap(1, 4))\n";
    assert_eq!(
        lines(source),
        [
            "8 14 6 -1",
            "1024 -4 15 -9223372036854775808",
            "8 128 3 -9223372036854775808 5",
            "8 64 63 3 64",
            "8 0 9",
            "true false 16 30 -9223372036854775808",
            "31 0 -1 13330 16777216",
        ]
    );
}

#[test]
fn bit_operation_arguments_are_checked() {
    for program in [
        "import binary\nbinary.shl(1, 64)",
        "import binary\nbinary.shr(1, -1)",
        "import binary\nbinary.get_bit(1, 64)",
        "import binary\nbinary.rotl(1, 1, 0)",
        "import binary\nbinary.rotl(1, 1, 65)",
        "import binary\nbinary.mask(65)",
        "import binary\nbinary.bswap(1, 9)",
    ] {
        assert_eq!(fail(program).kind, ErrorKind::InvalidArgument, "{program}");
    }
}

#[test]
fn integers_pack_into_bytes_and_back() {
    let source = "\
import binary\n\
outln(binary.to_bytes(258, 2), binary.to_bytes(258, 2, \"little\"), binary.to_bytes(-2, 2), binary.to_bytes(-129, 2), binary.to_bytes(0, 3))\n\
outln(binary.from_bytes([1, 2]), binary.from_bytes([2, 1], false, \"little\"), binary.from_bytes([255, 254], true), binary.from_bytes([255, 254]))\n\
outln(binary.from_bytes([255, 255, 255, 255, 255, 255, 255, 255], true), binary.from_bytes([127, 255, 255, 255, 255, 255, 255, 255]), binary.from_bytes([]))\n\
outln(binary.to_bytes(255, 1), binary.to_bytes(-128, 1), binary.from_bytes([128], true))\n";
    assert_eq!(
        lines(source),
        [
            "[1, 2] [2, 1] [255, 254] [255, 127] [0, 0, 0]",
            "258 258 -2 65534",
            "-1 9223372036854775807 0",
            "[255] [128] -128",
        ]
    );
    assert_eq!(fail("import binary\nbinary.to_bytes(256, 1)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_bytes(-129, 1)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_bytes(1, 0)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_bytes(1, 2, \"middle\")").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_bytes([1, 2, 3, 4, 5, 6, 7, 8, 9])").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_bytes([255, 255, 255, 255, 255, 255, 255, 255])").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_bytes([256])").kind, ErrorKind::InvalidArgument);
}

#[test]
fn long_integers_pack_into_bytes_of_any_size() {
    let source = "\
import binary\n\
let big = 123456789012345678901234567890L\n\
let packed = binary.to_bytes(big, 16)\n\
outln(len(packed), packed[0], packed[3])\n\
outln(binary.from_bytes_long(packed) == big, binary.from_bytes_long(binary.to_bytes(big, 16, \"little\"), false, \"little\") == big)\n\
outln(binary.from_bytes_long([255, 255], true), binary.from_bytes_long([255, 255]), binary.from_bytes_long([]), typeof(binary.from_bytes_long([1])))\n\
outln(binary.from_bytes_long(binary.to_bytes(-big, 16), true) == -big, binary.to_bytes(-1L, 20) == binary.bytes_not(binary.to_bytes(0, 20)))\n";
    assert_eq!(
        lines(source),
        ["16 0 1", "true true", "-1 65535 0 LongInt", "true true"]
    );
}

#[test]
fn floats_pack_into_bytes() {
    let source = "\
import binary\n\
outln(binary.from_float(1.5), binary.from_float(1.0, 4), binary.from_float(1.0, 4, \"little\"))\n\
outln(binary.to_float(binary.from_float(-2.25)), binary.to_float(binary.from_float(0.5, 4)), binary.to_float([0, 0, 128, 63], \"little\"))\n\
outln(binary.to_float(binary.from_float(0.1)) == 0.1, binary.to_float(binary.from_float(0.1, 4)) == 0.1)\n";
    assert_eq!(
        lines(source),
        ["[63, 248, 0, 0, 0, 0, 0, 0] [63, 128, 0, 0] [0, 0, 128, 63]", "-2.25 0.5 1.0", "true false"]
    );
    assert_eq!(fail("import binary\nbinary.from_float(1.0, 3)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_float(1e300, 4)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_float([1, 2, 3])").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_float([255, 255, 255, 255, 255, 255, 255, 255])").kind, ErrorKind::InvalidArgument);
}

#[test]
fn byte_arrays_combine_bitwise() {
    let source = "\
import binary\n\
outln(binary.bytes_xor([1, 2, 3], [255, 0, 3]), binary.bytes_and([15, 255], [60, 1]), binary.bytes_or([1], [2]), binary.bytes_not([0, 255, 15]))\n\
outln(binary.bytes_xor([], []))\n";
    assert_eq!(lines(source), ["[254, 2, 0] [12, 1] [3] [255, 0, 240]", "[]"]);
    assert_eq!(fail("import binary\nbinary.bytes_xor([1], [1, 2])").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.bytes_not([300])").kind, ErrorKind::InvalidArgument);
}

#[test]
fn binary_strings() {
    let source = "\
import binary\n\
outln(binary.to_binary(10), binary.to_binary(10, 8), binary.to_binary(-1, 8), binary.to_binary(0), binary.to_binary(255, 8))\n\
outln(binary.to_binary(-3), binary.to_binary(-128, 8))\n\
outln(binary.from_binary(\"0b1010\"), binary.from_binary(\"1_0000\"), binary.from_binary(\"11111111\", true), binary.from_binary(\"0111\", true), binary.from_binary(\"11111111\"))\n";
    assert_eq!(
        lines(source),
        [
            "1010 00001010 11111111 0 11111111",
            "1111111111111111111111111111111111111111111111111111111111111101 10000000",
            "10 16 -1 7 255",
        ]
    );
    assert_eq!(fail("import binary\nbinary.to_binary(256, 8)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.to_binary(1, 65)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_binary(\"12\")").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_binary(\"\")").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_binary(\"1\" + \"0\".repeat(64))").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import binary\nbinary.from_binary(\"1\" + \"0\".repeat(63))").kind, ErrorKind::InvalidArgument);
}

#[test]
fn crc32_matches_the_standard_check_values() {
    let source = "\
import binary\n\
import encoding\n\
outln(binary.crc32(encoding.to_bytes(\"123456789\")), binary.crc32([]), binary.crc32(encoding.to_bytes(\"The quick brown fox jumps over the lazy dog\")))\n";
    assert_eq!(run(source), "3421780262 0 1095738169");
}

#[test]
fn binary_functions_work_through_from_imports() {
    assert_eq!(run("from binary import band, popcount, to_bytes\noutln(band(6, 3), popcount(7), to_bytes(1, 2))"), "2 3 [0, 1]");
}

#[test]
fn seeding_makes_random_reproducible() {
    let source = "\
import random\n\
fn draw() -> String {\n\
    return str(random.randint(1, 1000000)) + \",\" + random.random() + \",\" + random.choice([1, 2, 3, 4, 5, 6, 7, 8, 9]) + \",\" + random.gauss(0, 1)\n\
}\n\
random.seed(42)\n\
let first = draw()\n\
random.seed(42)\n\
let second = draw()\n\
random.seed(43)\n\
let third = draw()\n\
outln(first == second, first == third)\n\
random.seed(7)\n\
let a = random.permutation(20)\n\
random.seed(7)\n\
let b = random.permutation(20)\n\
outln(a == b)\n\
random.reseed()\n\
random.reseed()\n\
outln(len(random.bytes(8)))\n";
    assert_eq!(lines(source), ["true false", "true", "8"]);
}

#[test]
fn sampling_and_shuffling() {
    let source = "\
import random\n\
random.seed(1)\n\
let items = [10, 20, 30, 40, 50, 60]\n\
let picked = random.sample(items, 4)\n\
let distinct = true\n\
for (i in 0..<len(picked)) {\n\
    if !items.contains(picked[i]) { distinct = false }\n\
    for (j in (i + 1)..<len(picked)) { if picked[i] == picked[j] { distinct = false } }\n\
}\n\
outln(len(picked), distinct, len(random.sample(items, 0)), len(random.sample(items, 6)))\n\
let drawn = random.choices(items, 50)\n\
let inside = true\n\
for (x in drawn) { if !items.contains(x) { inside = false } }\n\
outln(len(drawn), inside, len(random.choices(items, 0)))\n\
let copy = random.shuffled(items)\n\
copy.sort()\n\
outln(items, len(copy), copy == items)\n\
let words = [\"a\", \"b\", \"c\"]\n\
let mixed = random.shuffled(words)\n\
mixed.sort()\n\
outln(typeof(random.sample(words, 2)[0]), mixed)\n\
let order = random.permutation(50)\n\
order.sort()\n\
let complete = true\n\
for (i in 0..<50) { if order[i] != i { complete = false } }\n\
outln(random.permutation(0), random.permutation(1), complete)\n";
    assert_eq!(
        lines(source),
        [
            "4 true 0 6",
            "50 true 0",
            "[10, 20, 30, 40, 50, 60] 6 true",
            "String [\"a\", \"b\", \"c\"]",
            "[] [0] true",
        ]
    );
    for program in [
        "import random\nrandom.sample([1, 2], 3)",
        "import random\nrandom.sample([1, 2], -1)",
        "import random\nlet e: Int[] = []\nrandom.choices(e, 1)",
        "import random\nrandom.permutation(-1)",
    ] {
        assert_eq!(fail(program).kind, ErrorKind::InvalidArgument, "{program}");
    }
}

#[test]
fn weighted_choice_follows_the_weights() {
    let source = "\
import random\n\
random.seed(5)\n\
outln(random.weighted([\"a\", \"b\", \"c\"], [0, 0, 3]), random.weighted([\"x\"], [0.5]))\n\
let counts = [0, 0]\n\
for (i in 0..<4000) {\n\
    if random.weighted([0, 1], [1, 3]) == 0 { counts[0] = counts[0] + 1 } else { counts[1] = counts[1] + 1 }\n\
}\n\
outln(counts[1] > counts[0] * 2, counts[1] < counts[0] * 4)\n";
    assert_eq!(lines(source), ["c x", "true true"]);
    for program in [
        "import random\nrandom.weighted([1, 2], [1])",
        "import random\nrandom.weighted([1, 2], [0, 0])",
        "import random\nrandom.weighted([1, 2], [1, -1])",
        "import random\nrandom.weighted([1, 2], [1, \"x\"])",
    ] {
        assert_eq!(fail(program).kind, ErrorKind::InvalidArgument, "{program}");
    }
}

#[test]
fn distributions_and_scalar_draws() {
    let source = "\
import random\n\
random.seed(11)\n\
let sum = 0.0\n\
let squares = 0.0\n\
let low = 0\n\
for (i in 0..<4000) {\n\
    let g = random.gauss(10, 2)\n\
    sum = sum + g\n\
    squares = squares + (g - 10) * (g - 10)\n\
    if random.exponential(4) < 0.0 { low = low + 1 }\n\
}\n\
let mean = sum / 4000\n\
let deviation = sqrt(squares / 4000)\n\
outln(mean > 9.8, mean < 10.2, deviation > 1.8, deviation < 2.2, low)\n\
outln(random.gauss(5, 0), random.chance(1), random.chance(0), random.bits(0))\n\
let in_range = true\n\
for (i in 0..<300) {\n\
    let b = random.bits(5)\n\
    let r = random.randrange(10, 30, 5)\n\
    let d = random.randrange(10, 0, -3)\n\
    if b < 0 || b > 31 || (r != 10 && r != 15 && r != 20 && r != 25) || (d != 10 && d != 7 && d != 4 && d != 1) { in_range = false }\n\
}\n\
outln(in_range, random.randrange(7, 8), random.randrange(3, -10, -100))\n";
    assert_eq!(
        lines(source),
        ["true true true true 0", "5.0 true false 0", "true 7 3"]
    );
    for program in [
        "import random\nrandom.gauss(0, -1)",
        "import random\nrandom.exponential(0)",
        "import random\nrandom.chance(1.5)",
        "import random\nrandom.bits(64)",
        "import random\nrandom.randrange(1, 5, 0)",
        "import random\nrandom.randrange(5, 1)",
        "import random\nrandom.bytes(-1)",
    ] {
        assert_eq!(fail(program).kind, ErrorKind::InvalidArgument, "{program}");
    }
}

#[test]
fn random_strings_and_long_integers() {
    let source = "\
import random\n\
random.seed(3)\n\
let s = random.string(40)\n\
let only_letters = true\n\
for (c in s.chars()) { if !\"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789\".contains(c) { only_letters = false } }\n\
outln(len(s), only_letters, random.string(6, \"ab\").replace(\"a\", \"\").replace(\"b\", \"\"), random.string(0), random.string(3, \"z\"))\n\
let x = random.longint(100)\n\
outln(typeof(x), x >= 0L, x < pow(2L, 100), random.longint(0), random.longint(1) < 2L)\n\
let below = true\n\
for (i in 0..<200) { if random.longint_below(1000000000000000000000L) >= 1000000000000000000000L { below = false } }\n\
outln(below, random.longint_below(1), random.longint_below(1L))\n";
    assert_eq!(lines(source), ["40 true   zzz", "LongInt true true 0 true", "true 0 0"]);
    for program in [
        "import random\nrandom.string(3, \"\")",
        "import random\nrandom.longint(-1)",
        "import random\nrandom.longint_below(0L)",
        "import random\nrandom.longint_below(-5)",
    ] {
        assert_eq!(fail(program).kind, ErrorKind::InvalidArgument, "{program}");
    }
}

#[test]
fn the_original_random_functions_keep_their_behaviour() {
    let source = "\
import random\n\
let ok = true\n\
for (i in 0..<200) {\n\
    let n = random.randint(3, 5)\n\
    let m = random.range(0, 2)\n\
    let f = random.random()\n\
    let u = random.uniform(1, 2)\n\
    if n < 3 || n > 5 || m < 0 || m > 1 || f < 0.0 || f >= 1.0 || u < 1.0 || u > 2.0 { ok = false }\n\
}\n\
let items = [1, 2, 3, 4]\n\
let same = random.shuffle(items)\n\
outln(ok, random.choice([9]), same == items, len(items), random.randint(5, 5))\n";
    assert_eq!(run(source), "true 9 true 4 5");
    assert_eq!(fail("import random\nrandom.randint(2, 1)").message, "random.randint needs min <= max, found min 2 and max 1");
}

#[test]
fn urandom_draws_from_the_operating_system() {
    let source = "\
import urandom\n\
outln(len(urandom.bytes(32)), len(urandom.bytes(0)), urandom.bytes(32) != urandom.bytes(32))\n\
outln(len(urandom.hex(8)), len(urandom.hex(0)), urandom.hex(16) != urandom.hex(16))\n\
let token = urandom.token(24)\n\
let url_safe = true\n\
for (c in token.chars()) { if !\"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_\".contains(c) { url_safe = false } }\n\
outln(len(token), url_safe, len(urandom.token(1)), len(urandom.token(0)))\n\
let id = urandom.uuid4()\n\
outln(len(id), id[8], id[13], id[18], id[23], id[14], \"89ab\".contains(id[19]), id != urandom.uuid4())\n";
    assert_eq!(
        lines(source),
        ["32 0 true", "16 0 true", "32 true 2 0", "36 - - - - 4 true true"]
    );
}

#[test]
fn urandom_has_the_random_toolbox() {
    let source = "\
import urandom\n\
let items = [10, 20, 30, 40, 50]\n\
let ok = true\n\
for (i in 0..<200) {\n\
    let n = urandom.randint(3, 5)\n\
    let m = urandom.range(0, 2)\n\
    let f = urandom.random()\n\
    let u = urandom.uniform(1, 2)\n\
    let b = urandom.bits(4)\n\
    let r = urandom.randrange(0, 100, 25)\n\
    if n < 3 || n > 5 || m < 0 || m > 1 || f < 0.0 || f >= 1.0 || u < 1.0 || u > 2.0 || b < 0 || b > 15 || r % 25 != 0 { ok = false }\n\
}\n\
outln(ok, items.contains(urandom.choice(items)), len(urandom.sample(items, 3)), len(urandom.choices(items, 7)), len(urandom.shuffled(items)))\n\
outln(urandom.randint(5, 5), urandom.weighted([\"x\", \"y\"], [0, 1]), urandom.chance(1), urandom.chance(0), len(urandom.permutation(9)))\n\
outln(len(urandom.string(10)), typeof(urandom.longint(64)), urandom.longint_below(1L), urandom.longint_below(1000L) < 1000L, typeof(urandom.gauss(0, 1)), urandom.exponential(1) >= 0.0)\n\
let shuffled_in_place = [1, 2, 3]\n\
outln(urandom.shuffle(shuffled_in_place) == shuffled_in_place, len(shuffled_in_place))\n";
    assert_eq!(
        lines(source),
        ["true true 3 7 5", "5 y true false 9", "10 LongInt 0 true Float true", "true 3"]
    );
}

#[test]
fn urandom_checks_its_arguments_like_random() {
    for (program, text) in [
        ("import urandom\nurandom.randint(3, 1)", "urandom.randint needs min <= max, found min 3 and max 1"),
        ("import urandom\nurandom.bytes(-1)", "urandom.bytes needs a count from 0 to 67108864, found -1"),
        ("import urandom\nurandom.sample([1], 2)", "urandom.sample cannot take 2 items from an array of 1"),
    ] {
        let error = fail(program);
        assert_eq!(error.kind, ErrorKind::InvalidArgument, "{program}");
        assert_eq!(error.message, text);
    }
    assert_eq!(fail("import urandom\nurandom.longint_below(0)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import urandom\nurandom.hex(-1)").kind, ErrorKind::InvalidArgument);
}

#[test]
fn the_new_modules_compile_to_bytecode() {
    let source = "from binary import crc32, to_bytes\nfrom urandom import bytes\nfrom random import seed, randint\nseed(9)\noutln(crc32(to_bytes(65, 1)), len(bytes(4)), randint(2, 2))\n";
    let chunk = argon::compile_source(source).unwrap();
    let again = argon::compiler::Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    let mut out = Vec::new();
    argon::run_chunk(&again, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "3554254475 4 2\n");
}
