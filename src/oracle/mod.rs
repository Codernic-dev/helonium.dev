// SPDX-License-Identifier: Apache-2.0

mod anticheat;
mod budget;
pub mod compliance;
mod complexity;
mod contracts;
mod custom_rules;
mod driver;
mod driver_audit_fn;
mod driver_fn;
mod graph;
pub mod json;
pub mod kernel_purity;
pub mod portability;
mod models;
mod pretty;
mod reachability;
mod sovereign;
mod sovereign_caps;
pub mod sys_confinement;
pub mod ui;
mod visitor;
mod visitor_calls;
mod visitor_rtop;
mod wiring_ports;
mod wiring_structs;

pub use driver::run_oracles;
pub use json::render_oracle_report_json;
pub use models::{FileAuditRow, OracleCounts, OracleLimits, OracleReport};
pub use sovereign::check_sovereign_oracles;
