//! Reads a script's bytes: the reader the linker shares, and whether a module
//! is a script at all, before anything is made of it.

use super::contract::{self, Hook, Named};
use super::ScriptError;

/// The largest module that is loaded.
pub(crate) const MAX_MODULE: usize = 16 << 20;
/// What a module starts with: the magic and the version.
pub(crate) const HEADER: usize = 8;

pub(crate) const FUNC: u8 = 0;
pub(crate) const MEMORY: u8 = 2;
pub(crate) const GLOBAL: u8 = 3;

const TOO_LONG: ScriptError = ScriptError::Malformed("a number is too long");
pub(crate) const CUT: ScriptError = ScriptError::Malformed("it ends early");

pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    #[inline]
    pub(crate) fn byte(&mut self) -> Result<u8, ScriptError> {
        let (&byte, rest) = self.0.split_first().ok_or(CUT)?;
        self.0 = rest;
        Ok(byte)
    }

    #[inline(never)]
    pub(crate) fn u32(&mut self) -> Result<u32, ScriptError> {
        let mut value = 0_u32;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            value |= u32::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(TOO_LONG)
    }

    /// A number that may be below 0.
    pub(crate) fn i32(&mut self) -> Result<i32, ScriptError> {
        let mut value = 0_i64;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            value |= i64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                let unused = 64 - (shift + 7);
                return Ok((value << unused >> unused) as i32);
            }
        }
        Err(TOO_LONG)
    }

    /// Past a number of up to 64 bits.
    #[inline(never)]
    pub(crate) fn skip_number(&mut self) -> Result<(), ScriptError> {
        for _ in 0..10 {
            if self.byte()? & 0x80 == 0 {
                return Ok(());
            }
        }
        Err(TOO_LONG)
    }

    #[inline(never)]
    pub(crate) fn bytes(&mut self, len: usize) -> Result<&'a [u8], ScriptError> {
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(CUT)?;
        self.0 = rest;
        Ok(bytes)
    }

    pub(crate) fn name(&mut self) -> Result<&'a str, ScriptError> {
        let len = self.u32()? as usize;
        std::str::from_utf8(self.bytes(len)?)
            .map_err(|_| ScriptError::Malformed("a name is not UTF-8"))
    }
}

/// What a module imports as `name` of `from`, if it may: the index of a function of the
/// contract, or `None` for one that this player does not have.
pub(crate) fn imported(from: &str, name: &str, kind: u8) -> Result<Option<usize>, ScriptError> {
    match contract::find(from, name) {
        Named::Function(index) if kind == FUNC => Ok(Some(index)),
        Named::Missing if kind == FUNC => Ok(None),
        Named::OtherVersion => Err(ScriptError::OtherVersion(from.to_owned())),
        _ => Err(ScriptError::UnknownImport(format!("{from}#{name}"))),
    }
}

/// Whether `wasm` is a core module that imports only functions of the contract
/// and exports what the player calls.
pub(crate) fn check(wasm: &[u8]) -> Result<(), ScriptError> {
    if wasm.len() > MAX_MODULE {
        return Err(ScriptError::Unsupported("more code than a script may have"));
    }
    match wasm.get(..HEADER) {
        Some([b'\0', b'a', b's', b'm', 1, 0, 0, 0]) => {}
        Some([b'\0', b'a', b's', b'm', _, _, 1, 0]) => {
            return Err(ScriptError::Unsupported("a component, not a core module"));
        }
        _ => return Err(ScriptError::Malformed("it is not WebAssembly")),
    }

    let mut module = Reader(&wasm[HEADER..]);
    let (mut has_memory, mut has_init, mut has_update) = (false, false, false);
    while !module.0.is_empty() {
        let id = module.byte()?;
        let len = module.u32()? as usize;
        let mut section = Reader(module.bytes(len)?);
        match id {
            2 => {
                for _ in 0..section.u32()? {
                    let (from, name) = (section.name()?, section.name()?);
                    imported(from, name, section.byte()?)?;
                    section.u32()?;
                }
            }
            7 => {
                for _ in 0..section.u32()? {
                    let name = section.name()?;
                    let kind = section.byte()?;
                    section.u32()?;
                    if Hook::is_of_another_version(name) {
                        return Err(ScriptError::OtherVersion(name.to_owned()));
                    }
                    match (kind, Hook::of(name)) {
                        (FUNC, Some(Hook::Init)) => has_init = true,
                        (FUNC, Some(Hook::Update)) => has_update = true,
                        (MEMORY, _) if name == "memory" => has_memory = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for (is_there, name) in [
        (has_memory, "memory"),
        (has_init, "lifecycle.init"),
        (has_update, "lifecycle.update"),
    ] {
        if !is_there {
            return Err(ScriptError::MissingExport(name));
        }
    }

    Ok(())
}
