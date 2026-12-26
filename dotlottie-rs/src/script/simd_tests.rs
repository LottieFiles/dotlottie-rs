//! Whether every engine has the same SIMD, to the bit. What is wrong with one is seen only where
//! that one runs.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::tests::{player, run, script, Limit};
use super::Script;
use crate::assets::Assets;

/// What each instruction came to on wasmtime, as a hash over all of [`INPUTS`].
const EXPECTED: &str = include_str!("simd_tests.txt");

/// Vectors that something is special about, by what they are read as.
const INPUTS: [[u32; 4]; 18] = [
    // 32 bits: 0, -0, 1, -1; the infinities and two NaN; at the ends of an integer
    [0, 0x8000_0000, 0x3f80_0000, 0xbf80_0000],
    [0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0x7fa0_0001],
    [0x4f00_0000, 0xcf00_0000, 0x4f80_0000, 0x4eff_ffff],
    // 0.5, 1.5, 2.5, -2.5; the smallest and the largest
    [0x3f00_0000, 0x3fc0_0000, 0x4020_0000, 0xc020_0000],
    [1, 0x807f_ffff, 0x7f7f_ffff, 0x0080_0000],
    // 64 bits: 0, -0; 1.5, -2.5; infinity and a NaN; 2^31, -2^31 - 1; 2^32, 2^32 - 0.5
    [0, 0, 0, 0x8000_0000],
    [0, 0x3ff8_0000, 0, 0xc004_0000],
    [0, 0x7ff0_0000, 1, 0x7ff8_0000],
    [0, 0x41e0_0000, 0x0020_0000, 0xc1e0_0000],
    [0, 0x41f0_0000, 0xfff0_0000, 0x41ef_ffff],
    // 1e300, which 32 bits have no room for, and one that is nearly nothing
    [0x3c39_7e9c, 0x7e37_e43c, 3, 0x8000_0000],
    // Integers of 8, 16, 32 and 64 bits, at their ends
    [0x7f80_ff01, 0x8001_7f00, 0xfe02_817e, 0x00ff_8080],
    [0x7fff_8000, 0x8001_ffff, 0x0001_7ffe, 0x8000_8000],
    [0x8000_0000, 0x7fff_ffff, 0xffff_ffff, 1],
    [0, 0x8000_0000, 0xffff_ffff, 0x7fff_ffff],
    [0xffff_ffff; 4],
    // Lanes, of which some are not there
    [0x0302_0100, 0x0f10_0e11, 0x80ff_070b, 0x0c0d_1f04],
    [0x9e37_79b9, 0x243f_6a88, 0x85a3_08d3, 0x1319_8a2e],
];

/// Where they are, and where there is room.
const INPUTS_AT: usize = 1024;
const ROOM_AT: usize = 2048;
/// Where what an instruction came to goes, one after the other.
const HASHES_AT: u32 = 32_768;

/// What each instruction does to all the inputs, by its name.
fn instructions() -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let mut add = |name: &str, body: String| {
        assert!(all.insert(name.replace(' ', "/"), body).is_none(), "{name}");
    };
    let (a, b, c) = (
        "(call $in (local.get $a))",
        "(call $in (local.get $b))",
        "(call $in (local.get $c))",
    );
    let each = |body: &str| format!("(loop $as {body} (br_if $as (call $next_a)))");
    let pairs = |body: &str| {
        each(&format!(
            "(local.set $b (i32.const 0)) (loop $bs {body} (br_if $bs (call $next_b)))"
        ))
    };
    // A NaN that an instruction makes may be any, so it is made to be one.
    let sure = |name: &str, made: String| {
        let of = name.split(['.', ' ']).next().unwrap();
        let is_exact = [
            "abs", "neg", "pmin", "pmax", "eq", "ne", "lt", "gt", "le", "ge",
        ]
        .iter()
        .any(|exact| name.split('.').nth(1) == Some(exact));
        if is_exact || !of.starts_with('f') {
            return made;
        }
        format!(
            "(local.set $v {made}) (v128.bitselect (local.get $v)
                (v128.const i32x4 0x7fc00000 0x7ff80000 0x7fc00000 0x7ff80000)
                ({of}.eq (local.get $v) (local.get $v)))"
        )
    };
    let integers = [("i8x16", 16), ("i16x8", 8), ("i32x4", 4), ("i64x2", 2)];

    let unary = "v128.not
        i8x16.abs i8x16.neg i8x16.popcnt i16x8.abs i16x8.neg i32x4.abs i32x4.neg i64x2.abs i64x2.neg
        i16x8.extadd_pairwise_i8x16_s i16x8.extadd_pairwise_i8x16_u
        i32x4.extadd_pairwise_i16x8_s i32x4.extadd_pairwise_i16x8_u
        i16x8.extend_low_i8x16_s i16x8.extend_low_i8x16_u
        i16x8.extend_high_i8x16_s i16x8.extend_high_i8x16_u
        i32x4.extend_low_i16x8_s i32x4.extend_low_i16x8_u
        i32x4.extend_high_i16x8_s i32x4.extend_high_i16x8_u
        i64x2.extend_low_i32x4_s i64x2.extend_low_i32x4_u
        i64x2.extend_high_i32x4_s i64x2.extend_high_i32x4_u
        i32x4.trunc_sat_f32x4_s i32x4.trunc_sat_f32x4_u
        i32x4.trunc_sat_f64x2_s_zero i32x4.trunc_sat_f64x2_u_zero
        f32x4.ceil f32x4.floor f32x4.trunc f32x4.nearest f32x4.abs f32x4.neg f32x4.sqrt
        f64x2.ceil f64x2.floor f64x2.trunc f64x2.nearest f64x2.abs f64x2.neg f64x2.sqrt
        f32x4.convert_i32x4_s f32x4.convert_i32x4_u f32x4.demote_f64x2_zero
        f64x2.convert_low_i32x4_s f64x2.convert_low_i32x4_u f64x2.promote_low_f32x4";
    for name in unary.split_whitespace() {
        let made = sure(name, format!("({name} {a})"));
        add(name, each(&format!("(call $mix {made})")));
    }

    let mut binary: Vec<String> = "v128.and v128.andnot v128.or v128.xor i8x16.swizzle
        i8x16.narrow_i16x8_s i8x16.narrow_i16x8_u i16x8.narrow_i32x4_s i16x8.narrow_i32x4_u
        i16x8.q15mulr_sat_s i32x4.dot_i16x8_s i16x8.mul i32x4.mul i64x2.mul i8x16.avgr_u i16x8.avgr_u"
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut have = |of: &str, names: &str| {
        binary.extend(names.split_whitespace().map(|name| format!("{of}.{name}")));
    };
    for (of, _) in integers {
        have(of, "add sub eq ne lt_s gt_s le_s ge_s");
        if of != "i64x2" {
            have(of, "lt_u gt_u le_u ge_u min_s min_u max_s max_u");
        }
    }
    for of in ["i8x16", "i16x8"] {
        have(of, "add_sat_s add_sat_u sub_sat_s sub_sat_u");
    }
    for (of, half) in [("i16x8", "i8x16"), ("i32x4", "i16x8"), ("i64x2", "i32x4")] {
        for end in ["low", "high"] {
            have(of, &format!("extmul_{end}_{half}_s extmul_{end}_{half}_u"));
        }
    }
    for of in ["f32x4", "f64x2"] {
        have(of, "add sub mul div min max pmin pmax eq ne lt gt le ge");
    }
    for name in &binary {
        let made = sure(name, format!("({name} {a} {b})"));
        add(name, pairs(&format!("(call $mix {made})")));
    }
    let nth =
        "(local.set $c (i32.rem_u (i32.add (local.get $a) (i32.mul (local.get $b) (i32.const 5)))
        (i32.const 18)))";
    add(
        "v128.bitselect",
        pairs(&format!("{nth} (call $mix (v128.bitselect {a} {b} {c}))")),
    );

    for (of, lanes) in integers {
        for shift in ["shl", "shr_s", "shr_u"] {
            let by = [0, 1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, -1];
            let by = by.map(|by| format!("(call $mix ({of}.{shift} {a} (i32.const {by})))"));
            add(&format!("{of}.{shift}"), each(&by.concat()));
        }
        add(
            &format!("{of}.all_true"),
            each(&format!("(call $mix32 ({of}.all_true {a}))")),
        );
        add(
            &format!("{of}.bitmask"),
            each(&format!("(call $mix32 ({of}.bitmask {a}))")),
        );
        // A lane goes from one vector into another, and is there by itself in between.
        let of_lanes = |get: &str| {
            let each_lane = (0..lanes).map(|lane| {
                format!(
                    "(call $mix ({of}.replace_lane {lane} {b} ({of}.{get} {} {a})))",
                    lanes - 1 - lane
                )
            });
            pairs(&each_lane.collect::<String>())
        };
        if lanes > 4 {
            add(&format!("{of}.lane_s"), of_lanes("extract_lane_s"));
            add(&format!("{of}.lane_u"), of_lanes("extract_lane_u"));
        } else {
            add(&format!("{of}.lane"), of_lanes("extract_lane"));
        }
    }
    add(
        "v128.any_true",
        each(&format!("(call $mix32 (v128.any_true {a}))")),
    );
    for (of, lanes) in [("f32x4", 4), ("f64x2", 2)] {
        let of_lanes = (0..lanes).map(|lane| {
            format!(
                "(call $mix ({of}.replace_lane {lane} {b} ({of}.extract_lane {} {a})))",
                lanes - 1 - lane
            )
        });
        add(&format!("{of}.lane"), pairs(&of_lanes.collect::<String>()));
    }
    let first = "(i32.add (i32.const 1024) (i32.mul (local.get $a) (i32.const 13)))";
    for (of, load) in [
        ("i8x16", "i32.load8_u"),
        ("i16x8", "i32.load16_u"),
        ("i32x4", "i32.load"),
        ("i64x2", "i64.load"),
        ("f32x4", "f32.load"),
        ("f64x2", "f64.load"),
    ] {
        add(
            &format!("{of}.splat"),
            each(&format!("(call $mix ({of}.splat ({load} {first})))")),
        );
    }

    let shuffles = [
        "0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15",
        "16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31",
        "0 16 1 17 2 18 3 19 4 20 5 21 6 22 7 23",
        "12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27",
        "0 1 2 3 8 9 10 11 16 17 18 19 24 25 26 27",
        "31 0 30 1 29 2 28 3 27 4 26 5 25 6 24 7",
        "5 5 5 5 5 5 5 5 5 5 5 5 5 5 5 5",
    ];
    let shuffled = shuffles.map(|lanes| format!("(call $mix (i8x16.shuffle {lanes} {a} {b}))"));
    add("i8x16.shuffle", pairs(&shuffled.concat()));

    // Of places that are not a multiple of anything.
    let loads = "load load8x8_s load8x8_u load16x4_s load16x4_u load32x2_s load32x2_u
        load8_splat load16_splat load32_splat load64_splat load32_zero load64_zero";
    for name in loads.split_whitespace() {
        add(
            &format!("v128.{name}"),
            each(&format!(
                "(call $mix (v128.{name} {first})) (call $mix (v128.{name} offset=3 {first}))"
            )),
        );
    }
    for (bits, lanes) in [(8, 16), (16, 8), (32, 4), (64, 2)] {
        let load = (0..lanes)
            .map(|lane| format!("(call $mix (v128.load{bits}_lane offset=1 {lane} {first} {b}))"));
        add(
            &format!("v128.load{bits}_lane"),
            pairs(&load.collect::<String>()),
        );
        let store = (0..lanes).map(|lane| {
            format!(
                "(v128.store{bits}_lane offset={} {lane} (i32.const {ROOM_AT}) {a})",
                lane * 9 % 40 + 1
            )
        });
        add(
            &format!("v128.store{bits}_lane"),
            each(&format!("{} (call $mix_room)", store.collect::<String>())),
        );
    }
    add(
        "v128.store",
        each(&format!(
            "(v128.store offset=5 (i32.const {ROOM_AT}) {a}) (call $mix_room)"
        )),
    );

    all
}

/// What there is besides them for a vector to go through, and what `main` of each is.
const PLACES: [(&str, &str, u32); 20] = [
    (
        "a local, one that is far away too",
        "(func $main (result i32) (local $near v128) FAR (local $far v128) (local $other v128)
            (local.set $far (local.tee $near (v128.const i32x4 1 2 3 4)))
            (local.set $near (local.tee $other (i32x4.add (local.get $far) (local.get $near))))
            (local.set $far (i32x4.add (local.get $far) (local.get $other)))
            (call $sum (i32x4.add (local.get $far) (local.get $near))))",
        50,
    ),
    (
        "a local that is written while its old value waits",
        "(func $main (result i32) (local $x v128) (local $n i32)
            (local.set $x (v128.const i32x4 1 1 1 1))
            (call $sum (i32x4.sub (local.get $x)
                (block (result v128) (local.set $x (v128.const i32x4 5 6 7 8)) (local.get $x)))))",
        (4i32 - 26) as u32,
    ),
    (
        "that of a far one",
        "(func $main (result i32) FAR (local $x v128)
            (local.set $x (v128.const i32x4 1 1 1 1))
            (call $sum (i32x4.sub (local.get $x) (local.tee $x (v128.const i32x4 5 6 7 8)))))",
        (4i32 - 26) as u32,
    ),
    (
        "what a function takes and answers, among others",
        "(func $of (param i32 v128 f64 v128 i64) (result v128)
            (i32x4.add (i32x4.mul (local.get 1) (i32x4.splat (local.get 0))) (local.get 3)))
         (func $main (result i32)
            (call $sum (call $of (i32.const 3) (v128.const i32x4 1 2 3 4) (f64.const 9)
                (v128.const i32x4 10 0 0 0) (i64.const 7))))",
        40,
    ),
    (
        "several answers",
        "(func $two (result i32 v128 i32) (i32.const 5) (v128.const i32x4 1 2 3 4) (i32.const 7))
         (func $main (result i32) (local $n i32) (local $v v128)
            (call $two) (local.set $n) (local.set $v)
            (i32.add (i32.mul (local.get $n)) (call $sum (local.get $v))))",
        45,
    ),
    (
        "a function of a table",
        "(type $t (func (param v128 v128) (result v128)))
         (func $f (type $t) (i32x4.sub (local.get 0) (local.get 1)))
         (table 1 1 funcref) (elem (i32.const 0) $f)
         (func $main (result i32) (call $sum (call_indirect (type $t)
            (v128.const i32x4 9 9 9 9) (v128.const i32x4 1 2 3 4) (i32.const 0))))",
        26,
    ),
    (
        "a global",
        "(global $g (mut v128) (v128.const i32x4 1 2 3 4)) (global $k v128 (v128.const i32x4 5 5 5 5))
         (func $main (result i32)
            (global.set $g (i32x4.add (global.get $g) (global.get $k)))
            (call $sum (global.get $g)))",
        30,
    ),
    (
        "one of two",
        "(func $of (param i32) (result i32) (call $sum (select
            (v128.const i32x4 1 2 3 4) (v128.const i32x4 5 6 7 8) (local.get 0))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        1026,
    ),
    (
        "one of two whose type is said",
        "(func $of (param i32) (result i32) (call $sum (select (result v128)
            (v128.const i32x4 1 2 3 4) (v128.const i32x4 5 6 7 8) (local.get 0))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        1026,
    ),
    (
        "what an `if` answers",
        "(func $of (param i32) (result i32) (call $sum (if (result v128) (local.get 0)
            (then (v128.const i32x4 1 2 3 4)) (else (v128.const i32x4 5 6 7 8)))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        1026,
    ),
    (
        "what a branch takes along, with something below it",
        "(func $of (param $at i32) (result i32) (local $kept i32)
            (i32.add (i32.const 1000)
                (call $sum (block $out (result v128)
                    (i32.const 7) (i64.const 8)
                    (br_if $out (v128.const i32x4 1 2 3 4) (local.get $at))
                    (drop) (drop) (drop)
                    (v128.const i32x4 5 6 7 8)))))
         (func $main (result i32) (i32.add (call $of (i32.const 1)) (call $of (i32.const 0))))",
        2036,
    ),
    (
        "one of many branches",
        "(func $of (param $at i32) (result i32)
            (call $sum (block $b (result v128) (i32x4.neg (block $a (result v128)
                (br_table $a $b $a (v128.const i32x4 1 2 3 4) (local.get $at)))))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        990,
    ),
    (
        "what a loop starts with",
        "(func $main (result i32) (local $n i32)
            (v128.const i32x4 1 2 3 4)
            (loop $more (param v128) (result v128)
                (i32x4.add (v128.const i32x4 1 1 1 1))
                (br_if $more (i32.lt_u
                    (local.tee $n (i32.add (local.get $n) (i32.const 1))) (i32.const 10))))
            (call $sum))",
        50,
    ),
    (
        "what an `if` starts with",
        "(func $of (param $at i32) (result i32)
            (i32.const 3) (v128.const i32x4 1 2 3 4)
            (if (param i32 v128) (result i32) (local.get $at)
                (then (call $sum) (i32.mul))
                (else (i32x4.neg) (call $sum) (i32.add))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        2993,
    ),
    (
        "what a branch takes along with others",
        "(func $of (param $at i32) (result i32) (local $n i64) (local $v v128)
            (block $out (result v128 i64 v128)
                (i32.const 9)
                (br_if $out (v128.const i32x4 1 2 3 4) (i64.const 5) (v128.const i32x4 5 6 7 8)
                    (local.get $at))
                (drop) (drop) (drop) (drop)
                (v128.const i32x4 1 1 1 1) (i64.const 6) (v128.const i32x4 2 2 2 2))
            (local.set $v) (local.set $n) (i32x4.mul (local.get $v)) (call $sum)
            (i32.add (i32.wrap_i64 (local.get $n))))
         (func $main (result i32) (i32.add (i32.mul (call $of (i32.const 1)) (i32.const 100))
            (call $of (i32.const 0))))",
        7514,
    ),
    (
        "several answers that are returned from within",
        "(func $of (param $at i32) (result v128 i32 v128)
            (loop $more
                (if (local.get $at) (then
                    (return (v128.const i32x4 1 2 3 4) (i32.const 5) (v128.const i32x4 5 6 7 8))))
                (local.set $at (i32.const 1)) (br $more))
            (unreachable))
         (func $main (result i32) (local $n i32) (local $v v128)
            (call $of (i32.const 0)) (local.set $v) (local.set $n)
            (i32x4.mul (local.get $v)) (call $sum) (i32.add (local.get $n)))",
        75,
    ),
    (
        "many at once, on the stack",
        "(func $main (result i32) (call $sum
            (i32x4.add (v128.const i32x4 1 0 0 0) (i32x4.add (v128.const i32x4 0 1 0 0)
            (i32x4.add (v128.const i32x4 0 0 1 0) (i32x4.add (v128.const i32x4 0 0 0 1)
            (i32x4.mul (v128.const i32x4 2 2 2 2) (i32x4.sub (v128.const i32x4 9 9 9 9)
                (v128.const i32x4 1 0 0 0)))))))))",
        74,
    ),
    (
        "constants of every size at once",
        "(func $main (result i32) (local $l i64) (local $d f64)
            (local.set $l (i64.add (i64.const 0x100000002) (i64.const 0x300000004)))
            (local.set $d (f64.add (f64.const 0.5) (f64.const 2.5)))
            (i32.add (i32.wrap_i64 (i64.shr_u (local.get $l) (i64.const 32)))
                (i32.add (i32.trunc_f64_s (local.get $d))
                    (call $sum (i32x4.add (v128.const i32x4 1 2 3 4)
                        (i32x4.add (v128.const i32x4 10 20 30 40) (i32x4.splat (i32.const 6))))))))",
        141,
    ),
    (
        "a value that waits below one that is stored",
        "(func $main (result i32) (local $v v128)
            (i32x4.add (v128.const i32x4 1 2 3 4) (v128.const i32x4 1 1 1 1))
            (v128.store (i32.const 2048) (v128.const i32x4 9 9 9 9))
            (local.set $v)
            (i32.add (call $sum (local.get $v)) (i32.load (i32.const 2048))))",
        23,
    ),
    (
        "a local that is written again while what went there waits",
        "(func $main (result i32) (local $v v128)
            (call $sum (i32x4.sub
                (local.tee $v (i32x4.add (v128.const i32x4 1 2 3 4) (v128.const i32x4 1 1 1 1)))
                (local.tee $v (i32x4.add (local.get $v) (v128.const i32x4 5 5 5 5))))))",
        -20i32 as u32,
    ),
];

/// Programs that are made up, the same ones each time, for what is right by itself and wrong next
/// to something else: an engine that reads several instructions as one has a lot of that.
struct MadeUp {
    seed: u32,
    /// How many counters of loops there are.
    loops: u32,
    text: String,
}

impl MadeUp {
    /// How each type is read, made of an `i32`, and made of two of it.
    const TYPES: [(&'static str, &'static str, [&'static str; 3]); 5] = [
        ("i32", "i32.eqz", ["i32.add", "i32.sub", "i32.xor"]),
        ("i64", "i64.extend_i32_s", ["i64.add", "i64.sub", "i64.mul"]),
        (
            "f32",
            "f32.convert_i32_s",
            ["f32.add", "f32.sub", "f32.min"],
        ),
        (
            "f64",
            "f64.convert_i32_s",
            ["f64.add", "f64.sub", "f64.max"],
        ),
        (
            "v128",
            "i32x4.splat",
            ["i32x4.add", "i32x4.sub", "v128.xor"],
        ),
    ];

    fn next(&mut self, below: u32) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed % below
    }

    fn add(&mut self, text: &str) {
        self.text.push(' ');
        self.text.push_str(text);
    }

    /// Writes what leaves one value of type `of` on the stack.
    fn value(&mut self, of: usize, depth: u32) {
        let (name, from, pairs) = Self::TYPES[of];
        let kind = self.next(if depth == 0 { 3 } else { 12 });
        let local = format!("${name}{}", self.next(3));
        let label = format!("$at{}", self.text.len());
        match kind {
            0 => {
                let n = self.next(9);
                self.add(&match name {
                    "v128" => format!("v128.const i32x4 {n} 2 {} 4", n * 3),
                    _ => format!("{name}.const {n}"),
                });
            }
            1 | 2 => self.add(&format!("local.get {local}")),
            3..=5 => {
                self.value(of, depth - 1);
                self.add(&format!("local.tee {local}"));
            }
            6 | 7 => {
                self.value(of, depth - 1);
                self.value(of, depth - 1);
                let pair = self.next(3) as usize;
                self.add(pairs[pair]);
            }
            8 => {
                self.value(0, depth - 1);
                self.add(from);
            }
            9 => {
                self.add(&format!("block {label} (result {name})"));
                self.value(of, depth - 1);
                self.value(0, depth - 1);
                self.add(&format!("br_if {label} drop"));
                self.steps(depth - 1);
                self.value(of, depth - 1);
                self.add("end");
            }
            10 => {
                self.value(0, depth - 1);
                self.add(&format!("if (result {name})"));
                self.steps(depth - 1);
                self.value(of, depth - 1);
                self.add("else");
                self.value(of, depth - 1);
                self.add("end");
            }
            _ => {
                self.value(of, depth - 1);
                self.value(of, depth - 1);
                self.value(0, depth - 1);
                self.add("select");
            }
        }
    }

    /// Writes what leaves the stack as it is.
    fn steps(&mut self, depth: u32) {
        for _ in 0..=self.next(3) {
            let of = self.next(5) as usize;
            let name = Self::TYPES[of].0;
            match self.next(if depth == 0 { 3 } else { 5 }) {
                0 | 1 => {
                    self.value(of, depth);
                    let nth = self.next(3);
                    self.add(&format!("local.set ${name}{nth}"));
                }
                2 => {
                    // What is below the store is to get where it was going.
                    let nth = self.next(3);
                    let at = 2048 + 16 * self.next(4);
                    self.value(of, depth);
                    self.add(&format!("i32.const {at}"));
                    self.value(4, depth);
                    self.add(&format!("v128.store local.set ${name}{nth}"));
                    self.add(&format!("i32.const {at} i32.load local.set $i320"));
                }
                3 => {
                    self.value(0, depth - 1);
                    self.add("if");
                    self.steps(depth - 1);
                    self.add("end");
                }
                _ => {
                    let nth = self.loops;
                    self.loops += 1;
                    self.add(&format!("i32.const 0 local.set $n{nth} loop $more{nth}"));
                    self.steps(depth - 1);
                    self.add(&format!(
                        "local.get $n{nth} i32.const 1 i32.add local.tee $n{nth}
                         i32.const 3 i32.lt_u br_if $more{nth} end"
                    ));
                }
            }
        }
    }

    /// A function that answers with a hash of all that its locals have at the end. Where those
    /// are `far`, the short instructions for a local do not reach them.
    fn function(seed: u32, far: &str) -> String {
        let mut this = MadeUp {
            seed: seed.wrapping_mul(0x9e37_79b9) | 1,
            loops: 0,
            text: String::new(),
        };
        this.steps(4);
        let mut locals = String::from(far);
        for (name, ..) in Self::TYPES {
            for nth in 0..3 {
                write!(locals, "(local ${name}{nth} {name})").unwrap();
            }
        }
        for nth in 0..this.loops {
            write!(locals, "(local $n{nth} i32)").unwrap();
        }
        let mut hash = String::from("i32.const 1");
        for nth in 0..3 {
            for part in [
                format!("local.get $i32{nth}"),
                format!("local.get $i64{nth} i32.wrap_i64"),
                format!("local.get $i64{nth} i64.const 32 i64.shr_u i32.wrap_i64"),
                format!("local.get $f32{nth} i32.trunc_sat_f32_s"),
                format!("local.get $f64{nth} i32.trunc_sat_f64_s"),
                format!("local.get $v128{nth} i32x4.extract_lane 0"),
                format!("local.get $v128{nth} i32x4.extract_lane 3"),
            ] {
                write!(hash, " {part} i32.xor i32.const 16777619 i32.mul").unwrap();
            }
        }
        format!("{locals} {} {hash}", this.text)
    }
}

#[test]
fn what_is_made_up_comes_to_the_same_on_every_engine() {
    /// What wasmtime makes of them, one hash for each 50.
    const EXPECTED: [u32; 8] = [
        4292418860, 1068872632, 2644268183, 2086817150, 2862297706, 3522420257, 1447286597,
        2497672653,
    ];

    let far = format!("(local {})", "v128 ".repeat(80));
    let found = [0, 1, 2, 3, 4, 5, 6, 7].map(|part| {
        let (mut more, mut body) = (String::new(), String::from("(i32.const 1)"));
        for nth in part * 50..(part + 1) * 50 {
            let far = if nth % 5 == 0 { &far } else { "" };
            let function = MadeUp::function(nth + 1, far);
            write!(more, "(func $of{nth} (result i32) {function})").unwrap();
            write!(
                body,
                "(i32.mul (i32.xor (call $of{nth})) (i32.const 16777619))"
            )
            .unwrap();
        }
        let answer = run(&more, &body).unwrap();
        // The same with the counter in between.
        let _limit = Limit::new();
        assert_eq!(run(&more, &body), Ok(answer), "part {part} with a counter");
        answer
    });
    assert_eq!(found, EXPECTED);
}

#[test]
fn every_vector_instruction_is_the_same_on_every_engine() {
    let all = instructions();
    let data: String = INPUTS
        .iter()
        .flatten()
        .flat_map(|word| word.to_le_bytes())
        .fold(String::new(), |mut data, byte| {
            write!(data, "\\{byte:02x}").unwrap();
            data
        });
    let mut more = format!(
        "(data (i32.const {INPUTS_AT}) \"{data}\")
        (global $hash (mut i32) (i32.const 0))
        (global $a (mut i32) (i32.const 0)) (global $b (mut i32) (i32.const 0))
        (func $in (param i32) (result v128)
            (v128.load (i32.add (i32.const {INPUTS_AT}) (i32.shl (local.get 0) (i32.const 4)))))
        (func $mix32 (param i32)
            (global.set $hash (i32.mul (i32.const 16777619)
                (i32.xor (global.get $hash) (local.get 0))))
            (global.set $hash
                (i32.xor (global.get $hash) (i32.shr_u (global.get $hash) (i32.const 15)))))
        (func $mix (param v128)
            (v128.store (i32.const 64) (local.get 0))
            (call $mix32 (i32.load (i32.const 64))) (call $mix32 (i32.load (i32.const 68)))
            (call $mix32 (i32.load (i32.const 72))) (call $mix32 (i32.load (i32.const 76))))
        (func $mix_room (local i32)
            (loop $more
                (call $mix32 (i32.load (i32.add (i32.const {ROOM_AT}) (local.get 0))))
                (br_if $more (i32.lt_u
                    (local.tee 0 (i32.add (local.get 0) (i32.const 4))) (i32.const 64)))))"
    );
    let count = INPUTS.len();
    let mut body = String::new();
    for (nth, instruction) in all.values().enumerate() {
        let next = |of: &str| {
            format!(
                "(i32.lt_u (local.tee ${of} (i32.add (local.get ${of}) (i32.const 1)))
                    (i32.const {count}))"
            )
        };
        let instruction = instruction
            .replace("(call $next_a)", &next("a"))
            .replace("(call $next_b)", &next("b"));
        write!(
            more,
            "(func $of{nth} (local $a i32) (local $b i32) (local $c i32) (local $v v128)
                {instruction})"
        )
        .unwrap();
        write!(
            body,
            "(global.set $hash (i32.const 1)) (call $of{nth})
             (i32.store (i32.const {}) (global.get $hash))",
            HASHES_AT + 4 * nth as u32
        )
        .unwrap();
    }

    let _player = player();
    let wasm = script("", &more, &format!("{body} (i32.const 0)"));
    let mut script = Script::load(&wasm, [1.0, 1.0], Assets::default()).unwrap();
    script.update(0.0).unwrap();
    let found = all.keys().enumerate().map(|(nth, name)| {
        let hash = script.vm.read(HASHES_AT + 4 * nth as u32);
        format!("{name} {hash:08x}")
    });
    let found: Vec<_> = found.collect();
    let is_other = |(found, expected): (&String, &str)| found != expected;
    let others: Vec<_> = found
        .iter()
        .zip(EXPECTED.lines())
        .filter(|&(found, expected)| is_other((found, expected)))
        .collect();
    assert!(
        others.is_empty() && found.len() == EXPECTED.lines().count(),
        "{} are another: {others:?}\nAll of them:\n{}",
        others.len(),
        found.join("\n")
    );
}

#[test]
fn a_vector_goes_wherever_a_number_does() {
    // As many as put what is after them out of reach of the short way to a local.
    let far = format!("(local {})", "v128 ".repeat(80));
    let sum = "(func $sum (param v128) (result i32)
        (i32.add (i32.add (i32x4.extract_lane 0 (local.get 0)) (i32x4.extract_lane 1 (local.get 0)))
            (i32.add (i32x4.extract_lane 2 (local.get 0)) (i32x4.extract_lane 3 (local.get 0)))))";
    let mut wrong = Vec::new();
    for (what, more, expected) in PLACES {
        let more = format!("{sum} {}", more.replace("FAR", &far));
        let answer = run(&more, "(call $main)");
        if answer != Ok(expected) {
            wrong.push((what, answer, expected));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
