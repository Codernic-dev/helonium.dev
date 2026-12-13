// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::{RunSummary, StopReason, run_steps, run_steps_with_cost, run_steps_with_executor};
pub use ports::{AgentExecutor, StepAction, StepError};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_cleanly_when_depth_is_zero() {
        let summary = run_steps(0, 100);
        assert_eq!(summary.steps_executed, 0);
        assert_eq!(summary.tokens_spent, 0);
        assert_eq!(summary.remaining_depth, 0);
        assert_eq!(summary.remaining_budget, 100);
        assert_eq!(summary.stop_reason, StopReason::DepthExhausted);
    }

    #[test]
    fn stops_cleanly_when_budget_is_zero() {
        let summary = run_steps(10, 0);
        assert_eq!(summary.steps_executed, 0);
        assert_eq!(summary.tokens_spent, 0);
        assert_eq!(summary.remaining_depth, 10);
        assert_eq!(summary.remaining_budget, 0);
        assert_eq!(summary.stop_reason, StopReason::BudgetExhausted);
    }

    #[test]
    fn stops_when_both_bounds_are_zero() {
        let summary = run_steps(0, 0);
        assert_eq!(summary.steps_executed, 0);
        assert_eq!(summary.tokens_spent, 0);
        assert_eq!(summary.stop_reason, StopReason::BudgetExhausted);
    }

    #[test]
    fn stops_at_max_depth_before_budget_runs_out() {
        let summary = run_steps(3, 10);
        assert_eq!(summary.steps_executed, 3);
        assert_eq!(summary.tokens_spent, 3);
        assert_eq!(summary.remaining_depth, 0);
        assert_eq!(summary.remaining_budget, 7);
        assert_eq!(summary.stop_reason, StopReason::DepthExhausted);
    }

    #[test]
    fn stops_at_budget_before_depth_runs_out() {
        let summary = run_steps_with_cost(10, 25, 10);
        assert_eq!(summary.steps_executed, 3);
        assert_eq!(summary.tokens_spent, 25);
        assert_eq!(summary.remaining_depth, 7);
        assert_eq!(summary.remaining_budget, 0);
        assert_eq!(summary.stop_reason, StopReason::BudgetExhausted);
    }

    #[test]
    fn handles_zero_step_cost_without_infinite_loop() {
        let summary = run_steps_with_cost(4, 50, 0);
        assert_eq!(summary.steps_executed, 4);
        assert_eq!(summary.tokens_spent, 0);
        assert_eq!(summary.remaining_depth, 0);
        assert_eq!(summary.remaining_budget, 50);
        assert_eq!(summary.stop_reason, StopReason::DepthExhausted);
    }
}
