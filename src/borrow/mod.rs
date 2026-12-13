// SPDX-License-Identifier: Apache-2.0

mod assignments;
mod check_fn;
mod check_stmts;
mod consumption;
mod escape;
mod liveness;
mod liveness_expr;
mod loans;
mod loans_validation;
mod places;
mod reborrow;
mod state;
mod values;
mod values_calls;

pub use check_fn::check_fn;
