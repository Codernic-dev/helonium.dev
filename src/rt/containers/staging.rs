// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;

thread_local! {
    static STAGING_BUFFER: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub fn stage_clear() {
    STAGING_BUFFER.with(|b| b.borrow_mut().clear());
}

pub fn stage_push(val: u64) {
    STAGING_BUFFER.with(|b| b.borrow_mut().push(val));
}

pub fn stage_read(idx: usize) -> u64 {
    STAGING_BUFFER.with(|b| b.borrow().get(idx).copied().unwrap_or(0))
}

pub fn stage_len() -> usize {
    STAGING_BUFFER.with(|b| b.borrow().len())
}

pub fn stage_take() -> Vec<u64> {
    STAGING_BUFFER.with(|b| {
        let mut buf = b.borrow_mut();
        std::mem::take(&mut *buf)
    })
}

pub fn stage_set(slots: &[u64]) {
    STAGING_BUFFER.with(|b| {
        let mut buf = b.borrow_mut();
        buf.clear();
        buf.extend_from_slice(slots);
    });
}
