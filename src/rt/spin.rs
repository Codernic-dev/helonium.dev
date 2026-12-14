// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, MutexGuard};

pub struct SpinMutex<T> {
    inner: Mutex<T>,
}

pub type SpinGuard<'a, T> = MutexGuard<'a, T>;

impl<T> SpinMutex<T> {
    pub const fn new(val: T) -> Self {
        Self { inner: Mutex::new(val) }
    }

    #[inline(always)]
    pub fn lock(&self) -> SpinGuard<'_, T> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}
