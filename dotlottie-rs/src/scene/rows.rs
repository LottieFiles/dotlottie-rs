//! What some kinds of nodes have that others do not, in a row each.

use std::ops::{Index, IndexMut};

use super::Refused;

/// Rows of one kind, next to each other. One that ended is the next one's.
pub(crate) struct Rows<T> {
    rows: Vec<T>,
    free: Vec<u16>,
}

impl<T> Rows<T> {
    pub(crate) const fn new() -> Self {
        Self {
            rows: Vec::new(),
            free: Vec::new(),
        }
    }

    /// Where it is from now on. `many` is why there may be no more.
    pub(crate) fn put(&mut self, row: T, many: Refused) -> Result<u16, Refused> {
        if let Some(index) = self.free.pop() {
            self.rows[usize::from(index)] = row;
            return Ok(index);
        }
        let index = u16::try_from(self.rows.len()).map_err(|_| many)?;
        self.rows.push(row);

        Ok(index)
    }

    /// Has the place be another's. What is there stays until then.
    pub(crate) fn end(&mut self, index: u16) {
        self.free.push(index);
    }

    #[cfg(feature = "script-gpu")]
    pub(super) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.rows.iter()
    }

    pub(super) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.rows.iter_mut()
    }
}

impl<T> Index<u16> for Rows<T> {
    type Output = T;

    fn index(&self, index: u16) -> &T {
        &self.rows[usize::from(index)]
    }
}

impl<T> IndexMut<u16> for Rows<T> {
    fn index_mut(&mut self, index: u16) -> &mut T {
        &mut self.rows[usize::from(index)]
    }
}
