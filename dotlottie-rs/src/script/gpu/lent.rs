use std::cell::RefCell;

use web_sys::GpuTexture;

thread_local! {
    static ALL: RefCell<Vec<(*const u32, GpuTexture)>> = const { RefCell::new(Vec::new()) };
}

pub(super) struct Lent(Box<u32>);

impl Lent {
    pub(super) fn new(texture: &GpuTexture) -> Self {
        let lent = Self(Box::new(0));
        ALL.with_borrow_mut(|all| all.push((lent.token(), texture.clone())));

        lent
    }

    pub(super) fn token(&self) -> *const u32 {
        &raw const *self.0
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        ALL.with_borrow_mut(|all| all.retain(|(token, _)| *token != self.token()));
    }
}

pub(crate) fn replace(texture: &mut GpuTexture, token: *const u8) -> bool {
    let lent = ALL.with_borrow(|all| {
        let mut all = all.iter();
        let found = all.find(|(of, _)| of.cast() == token);
        found.map(|(_, lent)| lent.clone())
    });
    let Some(lent) = lent else {
        return false;
    };
    if *texture != lent {
        std::mem::replace(texture, lent).destroy();
    }

    true
}

pub(crate) fn has(texture: &GpuTexture) -> bool {
    ALL.with_borrow(|all| all.iter().any(|(_, lent)| lent == texture))
}
