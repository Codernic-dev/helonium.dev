// SPDX-License-Identifier: Apache-2.0

use core::fmt;
use std::error::Error;

use t4_budget_rs::{
    run_steps, FnStepEvaluator, RunLimits, StepContext, StepEvaluator, StepOutcome, StepRunner,
    StopReason,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentError(&'static str);

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for AgentError {}

struct CountingAgent {
    target: u32,
    cost_per_step: u64,
}

impl StepEvaluator for CountingAgent {
    type State = u32;
    type Output = u32;
    type Error = AgentError;

    fn evaluate_step(
        &mut self,
        ctx: &StepContext<'_, Self::State>,
    ) -> Result<StepOutcome<Self::State, Self::Output>, Self::Error> {
        let next = *ctx.state + 1;
        if next >= self.target {
            return Ok(StepOutcome::complete(next, self.cost_per_step));
        }
        Ok(StepOutcome::continue_with(next, self.cost_per_step))
    }
}

#[test]
fn agent_completes_within_depth_and_budget() {
    let mut agent = CountingAgent {
        target: 3,
        cost_per_step: 25,
    };
    let Ok(report) = run_steps(&mut agent, 0, RunLimits::new(5, 100)) else {
        panic!("expected clean completion");
    };

    assert_eq!(report.stop_reason, StopReason::Completed(3));
    assert_eq!(report.steps_executed, 3);
    assert_eq!(report.remaining_depth, 2);
    assert_eq!(report.budget.used(), 75);
    assert_eq!(report.budget.remaining(), 25);
}

#[test]
fn agent_stops_cleanly_at_depth_limit() {
    let mut agent = CountingAgent {
        target: 10,
        cost_per_step: 10,
    };
    let Ok(report) = run_steps(&mut agent, 0, RunLimits::new(4, 500)) else {
        panic!("expected clean depth exhaustion");
    };

    assert!(report.stop_reason.is_depth_exhausted());
    assert_eq!(report.steps_executed, 4);
    assert_eq!(report.remaining_depth, 0);
    assert_eq!(report.final_state, 4);
    assert_eq!(report.budget.used(), 40);
}

#[test]
fn agent_stops_cleanly_when_budget_exhausted_mid_run() {
    let mut agent = CountingAgent {
        target: 10,
        cost_per_step: 30,
    };
    let Ok(report) = run_steps(&mut agent, 0, RunLimits::new(10, 60)) else {
        panic!("expected clean budget exhaustion");
    };

    assert!(report.stop_reason.is_budget_exhausted());
    assert_eq!(report.steps_executed, 2);
    assert_eq!(report.remaining_depth, 8);
    assert_eq!(report.final_state, 2);
    assert_eq!(report.budget.used(), 60);
    assert_eq!(report.budget.remaining(), 0);
}

#[test]
fn iterative_runner_handles_deep_step_count_without_overflow() {
    let mut agent = CountingAgent {
        target: 25_000,
        cost_per_step: 1,
    };
    let Ok(report) = run_steps(&mut agent, 0, RunLimits::new(20_000, 100_000)) else {
        panic!("deep iterative execution must not panic or overflow stack");
    };

    assert_eq!(report.stop_reason, StopReason::DepthExhausted);
    assert_eq!(report.steps_executed, 20_000);
    assert_eq!(report.remaining_depth, 0);
    assert_eq!(report.final_state, 20_000);
    assert_eq!(report.budget.used(), 20_000);
}

#[test]
fn step_runner_service_and_closure_adapter_work() {
    let evaluator = FnStepEvaluator::new(|ctx: &StepContext<'_, i32>| {
        if ctx.remaining_depth == 1 {
            return Ok::<_, AgentError>(StepOutcome::complete(*ctx.state + 1, 5));
        }
        Ok(StepOutcome::continue_with(*ctx.state + 1, 5))
    });
    let mut runner = StepRunner::new(evaluator);
    let Ok(report) = runner.run(0, RunLimits::new(3, 50)) else {
        panic!("service run should succeed");
    };

    assert_eq!(report.stop_reason, StopReason::Completed(3));
    assert_eq!(report.steps_executed, 3);
    assert_eq!(report.budget.used(), 15);
}

#[test]
fn run_error_displays_context_without_panicking() {
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        if ctx.step_index == 1 {
            return Err(AgentError("tool timeout"));
        }
        Ok(StepOutcome::<u32, ()>::continue_with(*ctx.state + 1, 12))
    });

    let Err(err) = run_steps(&mut eval, 0, RunLimits::new(4, 100)) else {
        panic!("expected AgentError");
    };
    let rendered = err.to_string();
    assert!(rendered.contains("step 1 failed"));
    assert!(rendered.contains("remaining depth 3"));
    assert!(rendered.contains("tool timeout"));
    assert!(err.source().is_some());
}
