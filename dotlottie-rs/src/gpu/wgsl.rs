//! What a shader uses, read from its text, so that no more is handed to the GPU for each draw.
//!
//! This is no parser of WGSL. Where it is not sure it answers the most that there may be, which
//! is right too and only slower. Whether a shader is one is for the GPU to say.

use std::cell::Cell;

/// All bindings that there are: the numbers, and 8 textures with their samplers.
const ALL: u32 = (1 << 17) - 1;
/// The blanks of WGSL that are not of ASCII, of which three end a line.
const RARE_BLANKS: [char; 5] = ['\u{85}', '\u{200e}', '\u{200f}', '\u{2028}', '\u{2029}'];
/// How deep types are looked into, as a wrong shader may have one within itself.
const DEEPEST: u32 = 16;
/// How often all of a shader may be gone through, as each of its structs may have many of another.
const MAX_SCANS: usize = 256;

#[derive(Debug, PartialEq)]
pub(super) struct Uses {
    /// How many bytes the numbers at binding 0 have. None if that is not clear.
    pub(super) values: Option<u32>,
    /// A bit for each binding.
    pub(super) bindings: u32,
    /// Whether it may leave pixels as they were.
    pub(super) skips_pixels: bool,
}

impl Uses {
    pub(super) fn of(code: &str) -> Self {
        if code.contains(RARE_BLANKS) {
            return Self {
                values: None,
                bindings: ALL,
                skips_pixels: true,
            };
        }
        let words = words(code);
        let skips_pixels = words
            .iter()
            .any(|of| ["discard", "sample_mask"].contains(of));

        Self {
            values: values(&words),
            bindings: bindings(&words).unwrap_or(ALL),
            skips_pixels,
        }
    }
}

/// Names and numbers as one, and all else by the character, without what is a comment.
fn words(code: &str) -> Vec<&str> {
    let is_name = |of: u8| of.is_ascii_alphanumeric() || of == b'_' || of >= 0x80;
    let bytes = code.as_bytes();
    let (mut words, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let start = at;
        at += 1;
        match &bytes[start..] {
            [b'/', b'/', ..] => {
                while at < bytes.len() && !matches!(bytes[at], b'\n'..=b'\r') {
                    at += 1;
                }
            }
            [b'/', b'*', ..] => {
                // One may be in another.
                let mut depth = 1;
                at += 1;
                while at < bytes.len() && depth > 0 {
                    match &bytes[at..] {
                        [b'/', b'*', ..] => (depth, at) = (depth + 1, at + 2),
                        [b'*', b'/', ..] => (depth, at) = (depth - 1, at + 2),
                        _ => at += 1,
                    }
                }
            }
            [of, ..] if of.is_ascii_whitespace() => {}
            [of, ..] => {
                while is_name(*of) && at < bytes.len() && is_name(bytes[at]) {
                    at += 1;
                }
                // Not cut within a character, as all bytes of one are of a name.
                words.push(code.get(start..at).unwrap_or_default());
            }
            [] => {}
        }
    }

    words
}

/// A whole number, as in `64` or `64u`.
fn number(word: &str) -> Option<u32> {
    word.trim_end_matches(['i', 'u']).parse().ok()
}

fn bindings(words: &[&str]) -> Option<u32> {
    let mut found = 0;
    for (at, _) in words
        .windows(2)
        .enumerate()
        .filter(|(_, two)| **two == ["@", "binding"])
    {
        let [_, _, "(", nth, ")", ..] = words[at..] else {
            return None;
        };
        found |= 1u32.checked_shl(number(nth)?).unwrap_or(0);
    }

    Some(found & ALL)
}

/// The most that any `var<uniform>` has: there is one, or more of which each entry has its own.
fn values(words: &[&str]) -> Option<u32> {
    let types = Types {
        words,
        rest: Cell::new(MAX_SCANS * words.len()),
    };
    let mut most = 0;
    for (at, _) in words
        .iter()
        .enumerate()
        .filter(|(_, word)| **word == "uniform")
    {
        let ["uniform", ">", _, ":", ..] = words[at..] else {
            return None;
        };
        let (size, ..) = types.read(at + 4, 0)?;
        most = most.max(size);
    }

    Some(most)
}

struct Types<'a> {
    words: &'a [&'a str],
    /// How many words may still be looked at.
    rest: Cell<usize>,
}

impl Types<'_> {
    fn at(&self, at: usize) -> &str {
        self.words.get(at).copied().unwrap_or_default()
    }

    fn spend(&self, words: usize) -> Option<()> {
        self.rest.set(self.rest.get().checked_sub(words)?);
        Some(())
    }

    /// Where the only one of these stands.
    fn only(&self, these: [&str; 2]) -> Option<usize> {
        self.spend(self.words.len())?;
        let mut all = self.words.windows(2).enumerate();
        let mut found = all.by_ref().filter(|(_, two)| **two == these);
        let at = found.next()?.0;

        found.next().is_none().then_some(at)
    }

    /// The bytes and the alignment of the type that begins there, and where it is over.
    fn read(&self, at: usize, depth: u32) -> Option<(u32, u32, usize)> {
        self.spend(1)?;
        if depth > DEEPEST {
            return None;
        }
        let name = self.at(at);
        if name == "array" {
            if self.at(at + 1) != "<" {
                return None;
            }
            let (size, align, end) = self.read(at + 2, depth + 1)?;
            if [self.at(end), self.at(end + 2)] != [",", ">"] {
                return None;
            }
            let each = size.checked_next_multiple_of(align)?;
            return Some((each.checked_mul(self.count(end + 1)?)?, align, end + 3));
        }
        if let Some((size, align, is_whole)) = plain(name) {
            if is_whole {
                return Some((size, align, at + 1));
            }
            let is_four = ["f32", "i32", "u32"].contains(&self.at(at + 2));
            let is_right = is_four && [self.at(at + 1), self.at(at + 3)] == ["<", ">"];
            return is_right.then_some((size, align, at + 4));
        }
        if let Some(alias) = self.only(["alias", name]) {
            if self.at(alias + 2) != "=" {
                return None;
            }
            let (size, align, _) = self.read(alias + 3, depth + 1)?;
            return Some((size, align, at + 1));
        }
        let (size, align) = self.members(self.only(["struct", name])? + 2, depth)?;

        Some((size, align, at + 1))
    }

    /// The same of a struct, from its bracket on.
    fn members(&self, open: usize, depth: u32) -> Option<(u32, u32)> {
        let (mut size, mut most, mut at) = (0u32, 1, open + 1);
        if self.at(open) != "{" {
            return None;
        }
        while self.at(at) != "}" {
            // One with an attribute, such as `@align(16)`, has no `:` there.
            if self.at(at + 1) != ":" {
                return None;
            }
            let (bytes, align, end) = self.read(at + 2, depth + 1)?;
            size = size.checked_next_multiple_of(align)?.checked_add(bytes)?;
            most = most.max(align);
            at = match self.at(end) {
                "," => end + 1,
                "}" => end,
                _ => return None,
            };
        }

        Some((size.checked_next_multiple_of(most)?, most))
    }

    /// How many an array has: a number, or a `const` that is one.
    fn count(&self, at: usize) -> Option<u32> {
        let word = self.at(at);
        if let Some(count) = number(word) {
            return Some(count);
        }
        let at = self.only(["const", word])? + 2;
        // `const N: u32 = 64;`
        let at = if self.at(at) == ":" { at + 2 } else { at };

        (self.at(at) == "=" && self.at(at + 2) == ";").then(|| number(self.at(at + 1)))?
    }
}

/// The bytes and the alignment of a number, a vector or a matrix of numbers of 32 bits, and
/// whether the name says of which, as in `vec4f`.
fn plain(name: &str) -> Option<(u32, u32, bool)> {
    if ["f32", "i32", "u32"].contains(&name) {
        return Some((4, 4, true));
    }
    let bare = name.trim_end_matches(['f', 'i', 'u']);
    let is_whole = match name.len() - bare.len() {
        0 => false,
        1 => true,
        _ => return None,
    };
    let vector = |rows: &str| match rows {
        "2" => Some((8, 8)),
        "3" => Some((12, 16)),
        "4" => Some((16, 16)),
        _ => None,
    };
    if let Some(rows) = bare.strip_prefix("vec") {
        let (size, align) = vector(rows)?;
        return Some((size, align, is_whole));
    }
    let (columns, rows) = bare.strip_prefix("mat")?.split_once('x')?;
    let (size, align): (u32, u32) = vector(rows)?;
    let columns = number(columns).filter(|columns| (2..=4).contains(columns))?;

    Some((columns * size.next_multiple_of(align), align, is_whole))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(of: &str) -> Option<u32> {
        Uses::of(&format!("@group(0) @binding(0) var<uniform> u: {of}")).values
    }

    #[test]
    fn it_knows_how_many_bytes_the_numbers_have() {
        for (of, want) in [
            ("f32;", 4),
            ("vec2f;", 8),
            ("vec3<f32>;", 12),
            ("mat4x4f;", 64),
            ("mat3x3<f32>;", 48),
            ("mat3x2f;", 24),
            ("array<vec4f, 1024>;", 16384),
            ("array<vec4<f32>, N>; const N = 7u;", 112),
            ("array<mat4x4f, N>; const N: u32 = 2;", 128),
            ("Of; struct Of { a: f32, b: vec2f, c: vec3f, d: f32, }", 32),
            (
                "Of; struct Of { a: f32, /* , b: vec4f */ b: In } struct In { a: vec4f, b: f32 }",
                48,
            ),
            (
                "Of; struct Of { balls: array<Ball, 3>, n: f32 } alias Ball = vec4f;",
                64,
            ),
        ] {
            assert_eq!(bytes(of), Some(want), "{of}");
        }
        assert_eq!(Uses::of("@fragment fn fragment() {}").values, Some(0));
    }

    #[test]
    fn it_says_so_where_it_is_not_sure() {
        for of in [
            "",
            "Of;",
            "f16;",
            "array<vec4f>;",
            "array<vec4f, 4 * 4>;",
            "array<vec4f, 0x10>;",
            "array<vec4f, N>; const N = 4 * 4;",
            "array<vec4f, N>; const N = 64; fn a() { const N = 4; }",
            "array<vec4f, 4000000000>;",
            "Of; struct Of { @size(64) a: f32 }",
            "Of; struct Of { a: Of }",
            "Of; struct Of { a: f32",
            "atomic<u32>;",
        ] {
            assert_eq!(bytes(of), None, "{of}");
        }
        let nest = |nth| format!("struct S{nth} {{ a: S{0}, b: S{0}, c: S{0} }} ", nth + 1);
        let deep: String = (0..12).map(nest).collect();
        assert_eq!(
            bytes(&format!("S0; {deep} alias S12 = array<f32, 0>;")),
            None
        );
        assert_eq!(Uses::of("var<uniform, read> u: f32;").values, None);
        assert!(Uses::of("// a line\u{2028}fn a() { discard; }").skips_pixels);
        assert_eq!(
            Uses::of("@binding(N) var t: texture_2d<f32>;").bindings,
            ALL
        );
        assert_eq!(
            Uses::of("@binding(1 + 1) var t: texture_2d<f32>;").bindings,
            ALL
        );
    }

    #[test]
    fn it_knows_what_is_read_and_whether_pixels_are_left_out() {
        let uses = Uses::of(
            "// discard, @binding(5)
            /* @binding(6) /* discard */ @binding(7) */
            @group(0) @binding(0) var<uniform> u: vec4f;
            @group(0)
            @binding( 3u ) var t: texture_2d<f32>; // é
            @group(0) @binding(99) var s: sampler;
            fn discarded() {}",
        );
        assert_eq!(uses.bindings, 0b1001);
        assert!(!uses.skips_pixels);
        assert!(Uses::of("fn a() { if b { discard; } }").skips_pixels);
        assert!(Uses::of("fn a() -> @builtin(sample_mask) u32 {}").skips_pixels);
    }
}
