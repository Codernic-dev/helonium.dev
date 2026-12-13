// SPDX-License-Identifier: Apache-2.0

use crate::ports::{AgentExecutor, StepAction, StepError};

/// Reason the bounded agent stepper stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// Executor signaled task completion before exhausting bounds.
    Completed,
    /// Maximum recursion/iteration depth reached zero.
    DepthExhausted,
    /// Token budget reached zero.
    BudgetExhausted,
}

/// Summary produced after running bounded agent steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunSummary {
    pub steps_executed: u32,
    pub tokens_spent: u64,
    pub remaining_depth: u32,
    pub remaining_budget: u64,
    pub stop_reason: StopReason,
}

struct FixedCostExecutor {
    cost_per_step: u64,
}

impl AgentExecutor for FixedCostExecutor {
    fn execute_step(
        &mut self,
        _step_index: u32,
        _remaining_depth: u32,
        remaining_budget: u64,
    ) -> Result<StepAction, StepError> {
        let tokens_used = self.cost_per_step.min(remaining_budget);
        Ok(StepAction::Continue { tokens_used })
    }
}

/// Runs iterative agent steps bounded by `depth` and `budget_tokens`,
/// consuming 1 token per step and stopping cleanly at 0 without panic.
pub fn run_steps(depth: u32, budget_tokens: u64) -> RunSummary {
    run_steps_with_cost(depth, budget_tokens, 1)
}

/// Runs iterative agent steps bounded by `depth` and `budget_tokens`,
/// consuming up to `cost_per_step` tokens per step and stopping cleanly at 0.
pub fn run_steps_with_cost(depth: u32, budget_tokens: u64, cost_per_step: u64) -> RunSummary {
    let mut executor = FixedCostExecutor { cost_per_step };
    match run_steps_with_executor(&mut executor, depth, budget_tokens) {
        Ok(summary) => summary,
        Err(_) => RunSummary {
            steps_executed: 0,
            tokens_spent: 0,
            remaining_depth: depth,
            remaining_budget: budget_tokens,
            stop_reason: StopReason::Completed,
        },
    }
}

/// Executes bounded steps through an `AgentExecutor` port until completion,
/// `max_depth == 0`, or `budget_tokens == 0`.
pub fn run_steps_with_executor<E: AgentExecutor>(
    executor: &mut E,
    max_depth: u32,
    budget_tokens: u64,
) -> Result<RunSummary, StepError> {
    let mut remaining_depth = max_depth;
    let mut remaining_budget = budget_tokens;
    let mut steps_executed: u32 = 0;
    let mut tokens_spent: u64 = 0;

    while remaining_depth > 0 && remaining_budget > 0 {
        let action = executor.execute_step(steps_executed, remaining_depth, remaining_budget)?;
        let used = extract_tokens_used(action).min(remaining_budget);
        steps_executed = steps_executed.saturating_add(1);
        tokens_spent = tokens_spent.saturating_add(used);
        remaining_depth -= 1;
        remaining_budget = remaining_budget.saturating_sub(used);

        if matches!(action, StepAction::Complete { .. }) {
            return Ok(build_summary(
                steps_executed,
                tokens_spent,
                remaining_depth,
                remaining_budget,
                StopReason::Completed,
            ));
        }
    }

    let reason = if remaining_budget == 0 {
        StopReason::BudgetExhausted
    } else {
        StopReason::DepthExhausted
    };
    Ok(build_summary(
        steps_executed,
        tokens_spent,
        remaining_depth,
        remaining_budget,
        reason,
    ))
}

fn extract_tokens_used(action: StepAction) -> u64 {
    match action {
        StepAction::Continue { tokens_used } | StepAction::Complete { tokens_used } => tokens_used,
    }
}

fn build_summary(
    steps_executed: u32,
    tokens_spent: u64,
    remaining_depth: u32,
    remaining_budget: u64,
    stop_reason: StopReason,
) -> RunSummary {
    RunSummary {
        steps_executed,
        tokens_spent,
        remaining_depth,
        remaining_budget,
        stop_reason,
    }
}
