use std::ops::{Index, IndexMut};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::Refused;

const MAX_ROWS: usize = 1 << 14;

const MAX_OF_ALL: usize = 3 * MAX_ROWS;

pub(crate) struct Rows<T> {
    rows: Vec<T>,
    free: Vec<u16>,
    of_all: &'static AtomicUsize,
}

impl<T> Rows<T> {
    pub(crate) const fn new(of_all: &'static AtomicUsize) -> Self {
        Self {
            rows: Vec::new(),
            free: Vec::new(),
            of_all,
        }
    }

    pub(crate) fn put(&mut self, row: T, many: Refused) -> Result<u16, Refused> {
        if let Some(index) = self.free.pop() {
            self.rows[usize::from(index)] = row;
            return Ok(index);
        }
        let one_more = |all: usize| (all < MAX_OF_ALL).then_some(all + 1);
        if self.rows.len() == MAX_ROWS
            || self
                .of_all
                .fetch_update(Relaxed, Relaxed, one_more)
                .is_err()
        {
            return Err(many);
        }
        self.rows.push(row);

        Ok((self.rows.len() - 1) as u16)
    }

    pub(crate) fn end(&mut self, index: u16) {
        self.free.push(index);
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.rows.iter()
    }

    pub(super) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.rows.iter_mut()
    }
}

impl<T> Drop for Rows<T> {
    fn drop(&mut self) {
        self.of_all.fetch_sub(self.rows.len(), Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_scripts_have_so_many_together() {
        static OF_ALL: AtomicUsize = AtomicUsize::new(0);
        let full = || {
            let mut rows = Rows::new(&OF_ALL);
            while rows.put((), "many").is_ok() {}
            rows
        };

        let mut each = [full(), full(), full()];
        assert_eq!(each.each_ref().map(|rows| rows.rows.len()), [MAX_ROWS; 3]);
        assert_eq!(full().rows.len(), 0);

        each[0].end(7);
        assert_eq!(each[0].put((), "many"), Ok(7));
        each[1] = Rows::new(&OF_ALL);
        assert_eq!(full().rows.len(), MAX_ROWS);
    }
}
