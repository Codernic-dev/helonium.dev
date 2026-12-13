// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

pub mod domain;
pub mod ports;

pub use domain::{extract_window, window_checksum, ByteWindow, Fnv1a64, WindowChecksumService};
pub use ports::{ChecksumAlgorithm, WindowChecksumPort, WindowError};
