// SPDX-License-Identifier: Apache-2.0

/// Action returned by an agent step execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepAction {
    /// Continue execution after consuming the reported token count.
    Continue { tokens_used: u64 },
    /// Finish early because the agent reached a terminal answer.
    Complete { tokens_used: u64 },
}

/// Error returned when an executor fails to run a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// Underlying step execution failed with a non-sensitive diagnostic message.
    ExecutorFailed(String),
}

/// Hexagonal port abstracting single-step agent execution.
pub trait AgentExecutor {
    /// Executes a single step given the zero-based step index, remaining depth,
    /// and remaining token budget.
    fn execute_step(
        &mut self,
        step_index: u32,
        remaining_depth: u32,
        remaining_budget: u64,
    ) -> Result<StepAction, StepError>;
}
