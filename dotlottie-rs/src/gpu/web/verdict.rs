use std::cell::Cell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use web_sys::{GpuDevice, GpuError, GpuErrorFilter};

use crate::gpu::verdict::{Mistakes, Verdict};

#[wasm_bindgen]
extern "C" {
    type Asked;

    #[wasm_bindgen(method)]
    fn then(this: &Asked, told: &JsValue, failed: &JsValue);
}

impl Mistakes {
    pub(in crate::gpu) fn check<T>(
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
