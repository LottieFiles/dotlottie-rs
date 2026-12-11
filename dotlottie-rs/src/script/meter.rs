//! Gives a script an instruction budget where the engine has none.
//!
//! The module is rewritten to count its own work in a global it cannot
//! otherwise name: every function and every loop pays for its instructions as
//! it is entered, and traps once the global falls below zero. The caller must
//! have validated the module first; an invalid one could reach the global.
//!
//! Only the instructions the interpreter of the other platforms runs are
//! known here. A module that uses others is refused.

/// The export the budget is set and read through.
pub(super) const FUEL: &str = "__dl_fuel";

const PAGE: u64 = 65536;

const IMPORT: u8 = 2;
const MEMORY: u8 = 5;
const GLOBAL: u8 = 6;
const EXPORT: u8 = 7;
const CODE: u8 = 10;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let bytes = self.bytes.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        Some(bytes)
    }

    // A number of either sign is passed over the same way; only those
    // without one are read for their value.
    fn leb(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f).checked_shl(shift).unwrap_or(0);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn lebs(&mut self, count: u64) -> Option<()> {
        (0..count).try_for_each(|_| self.leb().map(drop))
    }

    fn memarg(&mut self) -> Option<()> {
        let align = self.leb()?;
        // The flag of a memory other than the first, whose index follows.
        if align & 0x40 != 0 {
            self.leb()?;
        }
        self.leb().map(drop)
    }

    // (minimum, maximum) of a table or memory that is neither shared nor 64-bit.
    fn limits(&mut self) -> Option<(u64, Option<u64>, bool)> {
        let flags = self.byte()?;
        if flags > 7 {
            return None;
        }
        let min = self.leb()?;
        let max = match flags & 1 {
            1 => Some(self.leb()?),
            _ => None,
        };
        Some((min, max, flags < 2))
    }
}

fn is_value_type(byte: u8) -> bool {
    matches!(byte, 0x7b..=0x7f | 0x6f | 0x70)
}

enum Step {
    Loop,
    Open,
    End,
    Other,
}

// Passes over one instruction and what follows it in the code.
fn step(code: &mut Reader<'_>) -> Option<Step> {
    match code.byte()? {
        0x00 | 0x01 | 0x05 | 0x0f | 0x1a | 0x1b | 0x45..=0xc4 | 0xd1 => {}
        0x02 | 0x04 => {
            code.leb()?;
            return Some(Step::Open);
        }
        0x03 => {
            code.leb()?;
            return Some(Step::Loop);
        }
        0x0b => return Some(Step::End),
        0x0c | 0x0d | 0x10 | 0x12 | 0x20..=0x26 | 0x3f..=0x42 | 0xd0 | 0xd2 => {
            code.leb()?;
        }
        0x0e => {
            let targets = code.leb()?;
            code.lebs(targets.checked_add(1)?)?;
        }
        0x11 | 0x13 => code.lebs(2)?,
        0x1c => {
            let types = code.leb()?;
            code.lebs(types)?;
        }
        0x28..=0x3e => code.memarg()?,
        0x43 => drop(code.take(4)?),
        0x44 => drop(code.take(8)?),
        0xfc => match code.leb()? {
            0..=7 => {}
            8 | 10 | 12 | 14 => code.lebs(2)?,
            9 | 11 | 13 | 15..=17 => code.lebs(1)?,
            _ => return None,
        },
        0xfd => match code.leb()? {
            0..=11 | 92 | 93 => code.memarg()?,
            12 | 13 => drop(code.take(16)?),
            21..=34 => drop(code.take(1)?),
            84..=91 => {
                code.memarg()?;
                code.take(1)?;
            }
            14..=20 | 35..=83 | 94..=255 => {}
            _ => return None,
        },
        _ => return None,
    }
    Some(Step::Other)
}

fn leb(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn signed_leb(out: &mut Vec<u8>, mut value: i64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0) {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn section(out: &mut Vec<u8>, id: u8, content: &[u8]) {
    out.push(id);
    leb(out, content.len() as u64);
    out.extend_from_slice(content);
}

// Pays `cost` out of the fuel global and traps when it is overdrawn.
fn charge(out: &mut Vec<u8>, fuel: u32, cost: u64) {
    out.push(0x23); // global.get
    leb(out, fuel.into());
    out.push(0x42); // i64.const
    signed_leb(out, cost.max(1) as i64);
    out.push(0x7d); // i64.sub
    out.push(0x24); // global.set
    leb(out, fuel.into());
    out.push(0x23); // global.get
    leb(out, fuel.into());
    out.extend_from_slice(&[0x42, 0x00, 0x53]); // i64.const 0, i64.lt_s
    out.extend_from_slice(&[0x04, 0x40, 0x00, 0x0b]); // if, unreachable, end
}

struct Meter {
    out: Vec<u8>,
    fuel: u32,
    budget: u64,
    has_global: bool,
    has_export: bool,
}

impl Meter {
    // A section of entries with one more at its end.
    fn extended(&mut self, id: u8, existing: Option<&[u8]>, entry: &[u8]) -> Option<u32> {
        let mut old = Reader::new(existing.unwrap_or(&[0]));
        let count = u32::try_from(old.leb()?).ok()?;
        let mut content = Vec::new();
        leb(&mut content, u64::from(count) + 1);
        content.extend_from_slice(&old.bytes[old.at..]);
        content.extend_from_slice(entry);
        section(&mut self.out, id, &content);
        Some(count)
    }

    fn globals(&mut self, existing: Option<&[u8]>) -> Option<()> {
        let mut global = vec![0x7e, 0x01, 0x42]; // i64, mutable, i64.const
        signed_leb(&mut global, self.budget.min(i64::MAX as u64) as i64);
        global.push(0x0b);
        self.fuel += self.extended(GLOBAL, existing, &global)?;
        self.has_global = true;
        Some(())
    }

    fn exports(&mut self, existing: Option<&[u8]>) -> Option<()> {
        let mut export = Vec::new();
        leb(&mut export, FUEL.len() as u64);
        export.extend_from_slice(FUEL.as_bytes());
        export.push(0x03); // a global
        leb(&mut export, self.fuel.into());
        self.extended(EXPORT, existing, &export)?;
        self.has_export = true;
        Some(())
    }

    // Adds what the module lacks before a section that must come after it.
    fn before(&mut self, id: u8) -> Option<()> {
        if matches!(id, 7..=12) && !self.has_global {
            self.globals(None)?;
        }
        if matches!(id, 8..=12) && !self.has_export {
            self.exports(None)?;
        }
        Some(())
    }

    // Counts the globals the module imports, which come before its own.
    fn imports(&mut self, content: &[u8]) -> Option<()> {
        let mut imports = Reader::new(content);
        for _ in 0..imports.leb()? {
            for _ in 0..2 {
                let name = imports.leb()?;
                imports.take(usize::try_from(name).ok()?)?;
            }
            match imports.byte()? {
                0 => drop(imports.leb()?),
                1 => {
                    if !is_value_type(imports.byte()?) {
                        return None;
                    }
                    imports.limits()?;
                }
                2 => drop(imports.limits()?),
                3 => {
                    if !is_value_type(imports.byte()?) {
                        return None;
                    }
                    imports.byte()?;
                    self.fuel += 1;
                }
                _ => return None,
            }
        }
        Some(())
    }

    fn memories(&mut self, content: &[u8], limit: u64) -> Option<()> {
        let mut memories = Reader::new(content);
        let count = memories.leb()?;
        let mut capped = Vec::new();
        leb(&mut capped, count);
        let mut plain = true;
        for _ in 0..count {
            let (min, max, simple) = memories.limits()?;
            plain &= simple;
            capped.push(0x01);
            leb(&mut capped, min);
            leb(&mut capped, max.unwrap_or(limit).min(limit));
        }
        section(&mut self.out, MEMORY, if plain { &capped } else { content });
        Some(())
    }

    fn function(&self, body: &[u8]) -> Option<Vec<u8>> {
        let mut code = Reader::new(body);
        for _ in 0..code.leb()? {
            code.leb()?;
            if !is_value_type(code.byte()?) {
                return None;
            }
        }
        let first = code.at;

        // Each instruction is paid for by the loop it sits in, or by the
        // function when it sits in none.
        let mut costs = vec![0u64];
        let mut open = vec![0usize];
        let mut loops = Vec::new();
        while !code.done() {
            match step(&mut code)? {
                Step::Loop => {
                    costs.push(0);
                    open.push(costs.len() - 1);
                    loops.push((code.at, costs.len() - 1));
                }
                Step::Open => open.push(*open.last()?),
                Step::End => drop(open.pop()?),
                Step::Other => {}
            }
            if let Some(region) = open.last() {
                costs[*region] += 1;
            }
        }
        if !open.is_empty() {
            return None;
        }

        let mut metered = body[..first].to_vec();
        charge(&mut metered, self.fuel, costs[0]);
        let mut copied = first;
        for (after, region) in loops {
            metered.extend_from_slice(&body[copied..after]);
            charge(&mut metered, self.fuel, costs[region]);
            copied = after;
        }
        metered.extend_from_slice(&body[copied..]);
        Some(metered)
    }

    fn code(&mut self, content: &[u8]) -> Option<()> {
        let mut functions = Reader::new(content);
        let count = functions.leb()?;
        let mut metered = Vec::new();
        leb(&mut metered, count);
        for _ in 0..count {
            let len = functions.leb()?;
            let function = self.function(functions.take(usize::try_from(len).ok()?)?)?;
            leb(&mut metered, function.len() as u64);
            metered.extend_from_slice(&function);
        }
        section(&mut self.out, CODE, &metered);
        Some(())
    }
}

/// Rewrites `wasm` to start with `budget` units of fuel and to trap without
/// any left, and to grow its memory no further than `memory` bytes.
pub(super) fn instrument(wasm: &[u8], budget: u64, memory: usize) -> Option<Vec<u8>> {
    const HEADER: &[u8] = b"\0asm\x01\0\0\0";
    let mut module = Reader::new(wasm);
    if module.take(HEADER.len())? != HEADER {
        return None;
    }
    let mut meter = Meter {
        out: HEADER.to_vec(),
        fuel: 0,
        budget,
        has_global: false,
        has_export: false,
    };
    while !module.done() {
        let id = module.byte()?;
        let len = module.leb()?;
        let content = module.take(usize::try_from(len).ok()?)?;
        meter.before(id)?;
        match id {
            IMPORT => {
                meter.imports(content)?;
                section(&mut meter.out, id, content);
            }
            MEMORY => meter.memories(content, memory as u64 / PAGE)?,
            GLOBAL => meter.globals(Some(content))?,
            EXPORT => meter.exports(Some(content))?,
            CODE => meter.code(content)?,
            _ => section(&mut meter.out, id, content),
        }
    }
    meter.before(12)?;
    Some(meter.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmi::{Engine, Linker, Module, Store, Val};

    // Runs `export` of the metered module with `budget`; what is left of it,
    // or a trap.
    fn run(wat: &str, budget: u64, export: &str) -> Result<i64, wasmi::Error> {
        let wasm = wat::parse_str(wat).unwrap();
        let metered = instrument(&wasm, budget, 1 << 20).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &metered[..])?;
        let mut store = Store::new(&engine, ());
        let instance = Linker::new(&engine).instantiate_and_start(&mut store, &module)?;
        let fuel = instance.get_global(&store, FUEL).unwrap();
        let outcome = instance
            .get_typed_func::<(), ()>(&store, export)?
            .call(&mut store, ());
        match (outcome, fuel.get(&store)) {
            (Ok(()), Val::I64(left)) => Ok(left),
            (Err(error), Val::I64(left)) => {
                assert!(left < 0, "it trapped with fuel left");
                Err(error)
            }
            _ => unreachable!(),
        }
    }

    const LOOPS: &str = r#"(module
        (memory (export "memory") 1)
        (global $count (mut i32) (i32.const 0))
        (func (export "forever") (loop (br 0)))
        (func $step (global.set $count (i32.add (global.get $count) (i32.const 1))))
        (func (export "calls") (loop (call $step) (br 0)))
        (func (export "thousand") (local $i i32)
            (loop
                (call $step)
                (local.set $i (i32.add (local.get $i) (i32.const 1)))
                (br_if 0 (i32.lt_u (local.get $i) (i32.const 1000))))))"#;

    #[test]
    fn a_loop_without_end_runs_out() {
        assert!(run(LOOPS, 100_000, "forever").is_err());
        assert!(run(LOOPS, 100_000, "calls").is_err());
    }

    #[test]
    fn work_is_paid_for_by_its_instructions() {
        let left = run(LOOPS, 1_000_000, "thousand").unwrap();
        let spent = 1_000_000 - left;
        // 9 instructions a turn in the loop, 4 in the function it calls.
        assert!((10_000..20_000).contains(&spent), "{spent}");
        assert!(run(LOOPS, 5_000, "thousand").is_err());
    }

    #[test]
    fn a_module_with_no_globals_or_exports_is_metered() {
        let wasm = wat::parse_str("(module (func) (start 0))").unwrap();
        let metered = instrument(&wasm, 0, 1 << 20).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &metered[..]).unwrap();
        let mut store = Store::new(&engine, ());
        let started = Linker::new(&engine).instantiate_and_start(&mut store, &module);
        assert!(started.is_err(), "the start function is paid for too");
    }

    #[test]
    fn memory_grows_no_further_than_allowed() {
        let wasm = wat::parse_str(
            r#"(module (memory (export "memory") 1)
                (func (export "grow") (result i32) (memory.grow (i32.const 16))))"#,
        )
        .unwrap();
        let metered = instrument(&wasm, 1_000, 4 * PAGE as usize).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &metered[..]).unwrap();
        let mut store = Store::new(&engine, ());
        let instance = Linker::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .unwrap();
        let grow = instance.get_typed_func::<(), i32>(&store, "grow").unwrap();
        assert_eq!(grow.call(&mut store, ()).unwrap(), -1);
    }

    #[test]
    fn real_scripts_stay_valid() {
        let mut config = wasmi::Config::default();
        config.wasm_simd(true);
        let engine = Engine::new(&config);
        let scripts = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/scripts");
        let mut seen = 0;
        for entry in std::fs::read_dir(scripts).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|extension| extension != "wasm") {
                continue;
            }
            let wasm = std::fs::read(&path).unwrap();
            agrees_with_a_full_parser(&wasm);
            let metered = instrument(&wasm, 1_000, 64 << 20).unwrap();
            assert!(Module::new(&engine, &metered[..]).is_ok(), "{path:?}");
            seen += 1;
        }
        assert!(seen > 0);
    }

    // Where the loops of a module are and how many instructions it has, by
    // this file's reading and by a full parser's.
    fn agrees_with_a_full_parser(wasm: &[u8]) {
        use wasmparser::{Operator, Parser, Payload};
        for payload in Parser::new(0).parse_all(wasm) {
            let Payload::CodeSectionEntry(body) = payload.unwrap() else {
                continue;
            };
            let range = body.range();
            let mut reader = body.get_operators_reader().unwrap();
            let (mut expected, mut count) = (Vec::new(), 0);
            while !reader.eof() {
                let (operator, offset) = reader.read_with_offset().unwrap();
                count += 1;
                if matches!(operator, Operator::Loop { .. }) {
                    expected.push(offset - range.start);
                }
            }

            let mut code = Reader::new(&wasm[range]);
            for _ in 0..code.leb().unwrap() {
                code.leb().unwrap();
                code.byte().unwrap();
            }
            let (mut found, mut steps) = (Vec::new(), 0);
            while !code.done() {
                let at = code.at;
                steps += 1;
                if matches!(step(&mut code).unwrap(), Step::Loop) {
                    found.push(at);
                }
            }
            assert_eq!((found, steps), (expected, count));
        }
    }

    #[test]
    fn instructions_are_read_as_a_full_parser_reads_them() {
        let wasm = wat::parse_str(
            r#"(module
                (type $pair (func (param i32 i32) (result i32)))
                (memory 1) (memory $second 1)
                (table 4 funcref) (table $refs 4 externref)
                (global $g (mut i64) (i64.const 0))
                (data $bytes "abcd")
                (elem $funcs func $all)
                (func $all (param $a i32) (param $r externref) (result i32)
                    (local $v v128) (local $f f64) (local $l i64)
                    (block $out
                        (loop $again
                            (br_table $out $again $out (local.get $a))))
                    (drop (if (result i32) (local.get $a)
                        (then (i32.const -5)) (else (i32.const 1234567))))
                    (drop (select (result i32) (i32.const 1) (i32.const 2) (local.get $a)))
                    (drop (select (i32.const 1) (i32.const 2) (local.get $a)))
                    (local.set $f (f64.add (f64.const 1.5) (f64.promote_f32 (f32.const -0.25))))
                    (global.set $g (i64.add (global.get $g) (i64.const -9223372036854775808)))
                    (i64.store offset=65536 align=4 (i32.const 0) (i64.load (i32.const 8)))
                    (i32.store8 $second (i32.const 0) (i32.load16_u $second offset=3 (i32.const 0)))
                    (drop (memory.grow (memory.size)))
                    (drop (memory.grow $second (memory.size $second)))
                    (memory.copy (i32.const 0) (i32.const 8) (i32.const 4))
                    (memory.fill (i32.const 0) (i32.const 0) (i32.const 4))
                    (memory.init $bytes (i32.const 0) (i32.const 0) (i32.const 4))
                    (data.drop $bytes)
                    (table.init $funcs (i32.const 0) (i32.const 0) (i32.const 1))
                    (elem.drop $funcs)
                    (table.copy (i32.const 0) (i32.const 1) (i32.const 1))
                    (table.set $refs (i32.const 0) (table.get $refs (i32.const 1)))
                    (drop (table.grow $refs (ref.null extern) (i32.const 1)))
                    (table.fill $refs (i32.const 0) (local.get $r) (table.size $refs))
                    (drop (ref.is_null (ref.func $all)))
                    (drop (i32.trunc_sat_f64_s (local.get $f)))
                    (drop (i64.extend32_s (local.get $l)))
                    (local.set $v (v128.const i32x4 1 2 3 4))
                    (local.set $v (i8x16.shuffle 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
                        (local.get $v) (v128.load offset=16 (i32.const 0))))
                    (local.set $v (f32x4.replace_lane 3 (local.get $v)
                        (f32x4.extract_lane 1 (local.get $v))))
                    (local.set $v (v128.load32_zero (i32.const 0)))
                    (local.set $v (v128.load8_lane 5 (i32.const 0) (local.get $v)))
                    (v128.store64_lane offset=8 1 (i32.const 0) (local.get $v))
                    (local.set $v (v128.load32x2_u (i32.const 0)))
                    (local.set $v (f64x2.mul (local.get $v) (f64x2.splat (local.get $f))))
                    (v128.store (i32.const 0) (local.get $v))
                    (drop (call_indirect (type $pair) (i32.const 1) (i32.const 2) (i32.const 0)))
                    (loop (nop) (br_if 0 (i32.eqz (i32.const 1))))
                    (return_call_indirect (type $pair) (i32.const 1) (i32.const 2) (i32.const 0)))
                (func (param externref) (result i32)
                    (return_call $all (i32.const 0) (local.get 0))))"#,
        )
        .unwrap();
        agrees_with_a_full_parser(&wasm);
        assert!(instrument(&wasm, 1, 1 << 20).is_some());
        // What is accepted here is what the interpreter runs elsewhere.
        let engine = Engine::new(&crate::script::interpreter::config());
        Module::new(&engine, &wasm[..]).unwrap();
    }

    #[test]
    fn what_the_interpreter_cannot_run_is_refused() {
        for unknown in [
            "(module (tag) (func (try_table (nop))))",
            "(module (func (param v128) (result v128)
                (f32x4.relaxed_madd (local.get 0) (local.get 0) (local.get 0))))",
            "(module (memory 1 1 shared) (func (drop (i32.atomic.load (i32.const 0)))))",
            "(module (type $a (array i8)) (func (drop (array.new_default $a (i32.const 1)))))",
        ] {
            let wasm = wat::parse_str(unknown).unwrap();
            assert_eq!(instrument(&wasm, 1, 1 << 20), None, "{unknown}");
            let engine = Engine::new(&crate::script::interpreter::config());
            assert!(Module::new(&engine, &wasm[..]).is_err(), "{unknown}");
        }
    }

    // The budgets of the two engines are not the same count, but close.
    #[test]
    fn the_count_is_close_to_the_interpreters() {
        const WORK: &str = r#"(module (memory 1)
            (func (export "math") (param $n i32) (local $p i32) (local $x f32)
                (loop $next
                    (local.set $x (f32.load (local.get $p)))
                    (f32.store (local.get $p) (f32.add (local.get $x)
                        (f32.mul (f32.sub (f32.const 50) (local.get $x)) (f32.const 0.016))))
                    (local.set $p (i32.add (local.get $p) (i32.const 4)))
                    (br_if $next (i32.lt_u (local.get $p) (local.get $n)))))
            (func $leaf (param i32) (result i32) (i32.add (local.get 0) (i32.const 3)))
            (func (export "calls") (param $n i32) (local $i i32) (local $a i32)
                (loop $next
                    (local.set $a (call $leaf (local.get $a)))
                    (local.set $i (i32.add (local.get $i) (i32.const 1)))
                    (br_if $next (i32.lt_u (local.get $i) (local.get $n)))))
            (func (export "tight") (param $n i32) (local $i i32)
                (loop $next
                    (local.set $i (i32.add (local.get $i) (i32.const 1)))
                    (br_if $next (i32.lt_u (local.get $i) (local.get $n))))))"#;
        const BUDGET: u64 = 1 << 40;
        let wasm = wat::parse_str(WORK).unwrap();
        let metered = instrument(&wasm, BUDGET, 1 << 20).unwrap();
        for export in ["math", "calls", "tight"] {
            let engine = Engine::new(&crate::script::interpreter::config());
            let module = Module::new(&engine, &wasm[..]).unwrap();
            let mut store = Store::new(&engine, ());
            store.set_fuel(BUDGET).unwrap();
            let instance = Linker::new(&engine)
                .instantiate_and_start(&mut store, &module)
                .unwrap();
            let work = instance.get_typed_func::<i32, ()>(&store, export).unwrap();
            work.call(&mut store, 10_000).unwrap();
            let interpreted = (BUDGET - store.get_fuel().unwrap()) as f64;

            let engine = Engine::default();
            let module = Module::new(&engine, &metered[..]).unwrap();
            let mut store = Store::new(&engine, ());
            let instance = Linker::new(&engine)
                .instantiate_and_start(&mut store, &module)
                .unwrap();
            let work = instance.get_typed_func::<i32, ()>(&store, export).unwrap();
            work.call(&mut store, 10_000).unwrap();
            let Val::I64(left) = instance.get_global(&store, FUEL).unwrap().get(&store) else {
                unreachable!()
            };
            let counted = (BUDGET - left as u64) as f64;
            let ratio = counted / interpreted;
            assert!((0.8..1.25).contains(&ratio), "{export}: {ratio}");
        }
    }

    #[test]
    fn what_is_not_a_module_is_refused() {
        assert_eq!(instrument(b"\0asm", 1, 1), None);
        assert_eq!(instrument(b"not wasm at all", 1, 1), None);
    }
}
