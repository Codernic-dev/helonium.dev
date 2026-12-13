// SPDX-License-Identifier: Apache-2.0

pub mod attributes;
pub mod closure;
pub mod contracts;
pub mod expr_pratt;
pub mod expr_primary;
pub mod functions;
pub mod items;
pub mod patterns;
pub mod state;
pub mod statements;
pub mod type_refs;
pub mod types_ports;
pub mod ui_attrs;

pub use state::Parser;
