use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use web_sys::{GpuDevice, GpuError, GpuErrorFilter};

const MAX_SAID: usize = 32;

#[wasm_bindgen]
extern "C" {
    type Asked;

    #[wasm_bindgen(method)]
    fn then(this: &Asked, told: &JsValue, failed: &JsValue);
}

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

    pub(super) fn check<T>(
        &self,
        device: &GpuDevice,
        of: &str,
        make: impl FnOnce() -> T,
    ) -> (T, Rc<Verdict>) {
        let filters = [GpuErrorFilter::Validation, GpuErrorFilter::OutOfMemory];
        for filter in filters {
            device.push_error_scope(filter);
        }
        let made = make();
        let verdict = Rc::new(Verdict {
            is_bad: Cell::new(false),
            open: Cell::new(filters.len()),
        });
        for _ in filters {
            let (mistakes, verdict, of) = (self.clone(), verdict.clone(), of.to_owned());
            let told = Closure::once_into_js(move |error: JsValue| {
                verdict.open.set(verdict.open.get() - 1);
                if let Some(error) = error.dyn_ref::<GpuError>() {
                    verdict.is_bad.set(true);
                    mistakes.add(&of, &error.message());
                }
            });
            let asked: Asked = device.pop_error_scope().unchecked_into();
            asked.then(&told, &told);
        }

        (made, verdict)
    }
}

#[derive(Default)]
pub(super) struct Verdict {
    is_bad: Cell<bool>,
    open: Cell<usize>,
}

impl Verdict {
    pub(super) fn bad() -> Self {
        Self {
            is_bad: Cell::new(true),
            open: Cell::new(0),
        }
    }

    pub(super) fn is_bad(&self) -> bool {
        self.is_bad.get()
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.get() > 0
    }
}
