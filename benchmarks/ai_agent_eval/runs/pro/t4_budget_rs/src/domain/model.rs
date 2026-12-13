// SPDX-License-Identifier: Apache-2.0

use core::fmt;
use std::error::Error;

use crate::domain::budget::TokenBudget;

/// Hard depth and token budget limits for an evaluation run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunLimits {
    /// Maximum number of iterative steps allowed (`0` executes zero steps).
    pub max_depth: u32,
    /// Maximum total tokens allowed (`0` executes zero steps).
    pub token_budget: u64,
}

impl RunLimits {
    /// Creates run limits with explicit depth and token bounds.
    pub fn new(max_depth: u32, token_budget: u64) -> Self {
        Self {
            max_depth,
            token_budget,
        }
    }
}

/// Read-only context passed to a step evaluator on each iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepContext<'a, S> {
    pub step_index: u32,
    pub remaining_depth: u32,
    pub remaining_budget: u64,
    pub tokens_used: u64,
    pub state: &'a S,
}

/// Transition decision produced by evaluating a single step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepDecision<S, O> {
    /// Proceed to the next iteration with updated state.
    Continue { next_state: S },
    /// Finish evaluation cleanly with a final output.
    Complete { output: O },
}

/// Result of a single step evaluation including its token consumption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepOutcome<S, O> {
    pub tokens_used: u64,
    pub decision: StepDecision<S, O>,
}

impl<S, O> StepOutcome<S, O> {
    /// Constructs an outcome that transitions to `next_state`.
    pub fn continue_with(next_state: S, tokens_used: u64) -> Self {
        Self {
            tokens_used,
            decision: StepDecision::Continue { next_state },
        }
    }

    /// Constructs an outcome that completes evaluation with `output`.
    pub fn complete(output: O, tokens_used: u64) -> Self {
        Self {
            tokens_used,
            decision: StepDecision::Complete { output },
        }
    }
}

/// Audit entry recorded for each executed step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepRecord {
    pub step_index: u32,
    pub remaining_depth: u32,
    pub tokens_reported: u64,
    pub tokens_charged: u64,
    pub completed: bool,
}

/// Reason why the bounded step evaluator stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason<O> {
    /// Evaluator returned [`StepDecision::Complete`] within budget.
    Completed(O),
    /// Remaining depth reached `0`.
    DepthExhausted,
    /// Remaining token budget was exhausted or exceeded.
    BudgetExhausted,
}

impl<O> StopReason<O> {
    /// Returns `true` when evaluation finished with an output.
    pub fn is_completed(&self) -> bool {
        matches!(self, Self::Completed(_))
    }

    /// Returns `true` when evaluation stopped due to `depth == 0`.
    pub fn is_depth_exhausted(&self) -> bool {
        matches!(self, Self::DepthExhausted)
    }

    /// Returns `true` when evaluation stopped due to token budget exhaustion.
    pub fn is_budget_exhausted(&self) -> bool {
        matches!(self, Self::BudgetExhausted)
    }

    /// Borrows the final output if evaluation completed.
    pub fn output(&self) -> Option<&O> {
        match self {
            Self::Completed(output) => Some(output),
            Self::DepthExhausted | Self::BudgetExhausted => None,
        }
    }

    /// Unwraps the final output if evaluation completed.
    pub fn into_output(self) -> Option<O> {
        match self {
            Self::Completed(output) => Some(output),
            Self::DepthExhausted | Self::BudgetExhausted => None,
        }
    }
}

/// Summary produced when bounded evaluation stops cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport<S, O> {
    pub stop_reason: StopReason<O>,
    pub final_state: S,
    pub steps_executed: u32,
    pub remaining_depth: u32,
    pub budget: TokenBudget,
    pub trace: Vec<StepRecord>,
}

/// Error returned when an evaluator fails during a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunError<S, E> {
    pub step_index: u32,
    pub remaining_depth: u32,
    pub budget: TokenBudget,
    pub state: S,
    pub source: E,
}

/// Outcome of executing a bounded agent step evaluation run.
pub type RunResult<S, O, E> = Result<RunReport<S, O>, RunError<S, E>>;

impl<S, E: fmt::Display> fmt::Display for RunError<S, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "step {} failed with remaining depth {}: {}",
            self.step_index, self.remaining_depth, self.source
        )
    }
}

impl<S: fmt::Debug, E: Error + 'static> Error for RunError<S, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}
