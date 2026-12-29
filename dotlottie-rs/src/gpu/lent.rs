use super::sys::{with_lent, Texture};

pub(super) struct Lent(Box<u32>);

impl Lent {
    pub(super) fn new(texture: &Texture) -> Self {
        let lent = Self(Box::new(0));
        with_lent(|all| all.push((lent.token().addr(), texture.clone())));

        lent
    }

    pub(super) fn token(&self) -> *const u32 {
        &raw const *self.0
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        with_lent(|all| all.retain(|(token, _)| *token != self.token().addr()));
    }
}

pub(crate) fn replace(texture: &mut Texture, token: *const u8) -> bool {
    let lent = with_lent(|all| {
        let mut all = all.iter();
        let found = all.find(|(of, _)| *of == token.addr());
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

pub(crate) fn has(texture: &Texture) -> bool {
    with_lent(|all| all.iter().any(|(_, lent)| lent == texture))
}
