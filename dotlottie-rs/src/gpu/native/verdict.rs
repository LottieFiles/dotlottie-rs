use std::rc::Rc;

use wgpu::ErrorFilter;

use crate::gpu::verdict::{Mistakes, Verdict};
use crate::webgpu::native::now;

impl Mistakes {
    pub(in crate::gpu) fn check<T>(
        &self,
        device: &wgpu::Device,
        of: &str,
        make: impl FnOnce() -> T,
    ) -> (T, Rc<Verdict>) {
        let filters = [ErrorFilter::Validation, ErrorFilter::OutOfMemory];
        let scopes = filters.map(|filter| device.push_error_scope(filter));
        let made = make();
        let verdict = Verdict::default();
        for scope in scopes.into_iter().rev() {
            if let Some(error) = now(scope.pop()).flatten() {
                verdict.is_bad.set(true);
                self.add(of, &error.to_string());
            }
        }

        (made, Rc::new(verdict))
    }
}
