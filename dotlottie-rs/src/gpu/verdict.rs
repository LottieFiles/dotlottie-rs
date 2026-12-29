use std::cell::{Cell, RefCell};
use std::rc::Rc;

const MAX_SAID: usize = 32;

#[derive(Default)]
struct Said {
    new: Vec<String>,
    all: Vec<String>,
}

#[derive(Clone, Default)]
pub(super) struct Mistakes(Rc<RefCell<Said>>);

impl Mistakes {
    pub(super) fn add(&self, of: &str, why: &str) {
        if why.contains("is invalid due to a previous error") {
            return;
        }
        let mut why = why.split_whitespace().collect::<Vec<_>>().join(" ");
        if !why.contains(of) {
            why = format!("{of}: {why}");
        }
        let mut said = self.0.borrow_mut();
        if said.all.len() < MAX_SAID && !said.all.contains(&why) {
            said.all.push(why.clone());
            said.new.push(why);
        }
    }

    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut().new)
    }
}

#[derive(Default)]
pub(super) struct Verdict {
    pub(super) is_bad: Cell<bool>,
    #[cfg(target_arch = "wasm32")]
    pub(super) open: Cell<usize>,
}

impl Verdict {
    pub(super) fn bad() -> Self {
        Self {
            is_bad: Cell::new(true),
            #[cfg(target_arch = "wasm32")]
            open: Cell::new(0),
        }
    }

    pub(super) fn is_bad(&self) -> bool {
        self.is_bad.get()
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn is_open(&self) -> bool {
        self.open.get() > 0
    }
}
