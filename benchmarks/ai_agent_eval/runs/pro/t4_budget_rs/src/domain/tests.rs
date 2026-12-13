// SPDX-License-Identifier: Apache-2.0

use core::fmt;

use crate::domain::budget::{ChargeResult, TokenBudget};
use crate::domain::model::{RunLimits, StepContext, StepOutcome, StopReason};
use crate::domain::runner::run_steps;
use crate::ports::{FnStepEvaluator, StepEvaluator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnitError(&'static str);

impl fmt::Display for UnitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

struct PreflightEvaluator {
    estimate: u64,
    actual: u64,
    calls: u32,
}

impl StepEvaluator for PreflightEvaluator {
    type State = u32;
    type Output = u32;
    type Error = UnitError;

    fn estimate_tokens(&self, _ctx: &StepContext<'_, Self::State>) -> u64 {
        self.estimate
    }

    fn evaluate_step(
        &mut self,
        ctx: &StepContext<'_, Self::State>,
    ) -> Result<StepOutcome<Self::State, Self::Output>, Self::Error> {
        self.calls += 1;
        Ok(StepOutcome::continue_with(*ctx.state + 1, self.actual))
    }
}

#[test]
fn token_budget_within_and_exact_exhaustion() {
    let mut budget = TokenBudget::new(100);
    assert_eq!(budget.remaining(), 100);
    assert!(!budget.is_exhausted());

    let first = budget.charge(40);
    assert_eq!(first, ChargeResult::WithinBudget { charged: 40, remaining: 60 });
    assert_eq!(budget.used(), 40);

    let second = budget.charge(60);
    assert_eq!(second, ChargeResult::WithinBudget { charged: 60, remaining: 0 });
    assert!(budget.is_exhausted());
    assert_eq!(budget.overshoot(), 0);
}

#[test]
fn token_budget_overshoot_clamps_without_overflow() {
    let mut budget = TokenBudget::new(50);
    let first = budget.charge(20);
    assert!(!first.is_overshoot());

    let overflow_attempt = budget.charge(u64::MAX);
    assert_eq!(
        overflow_attempt,
        ChargeResult::Exhausted {
            charged: 30,
            overshoot: u64::MAX - 30,
        }
    );
    assert_eq!(budget.used(), 50);
    assert_eq!(budget.remaining(), 0);
    assert_eq!(budget.overshoot(), u64::MAX - 30);
}

#[test]
fn run_steps_stops_immediately_when_depth_zero() {
    let mut called = 0_u32;
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        called += 1;
        Ok::<_, UnitError>(StepOutcome::complete(*ctx.state, 10))
    });

    let Ok(report) = run_steps(&mut eval, 7, RunLimits::new(0, 100)) else {
        panic!("depth 0 must return clean report");
    };
    assert_eq!(called, 0);
    assert_eq!(report.stop_reason, StopReason::DepthExhausted);
    assert_eq!(report.steps_executed, 0);
    assert_eq!(report.final_state, 7);
    assert!(report.trace.is_empty());
}

#[test]
fn run_steps_stops_immediately_when_budget_zero() {
    let mut called = 0_u32;
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        called += 1;
        Ok::<_, UnitError>(StepOutcome::complete(*ctx.state, 0))
    });

    let Ok(report) = run_steps(&mut eval, 9, RunLimits::new(5, 0)) else {
        panic!("budget 0 must return clean report");
    };
    assert_eq!(called, 0);
    assert_eq!(report.stop_reason, StopReason::BudgetExhausted);
    assert_eq!(report.steps_executed, 0);
    assert_eq!(report.remaining_depth, 5);
}

#[test]
fn run_steps_stops_when_preflight_estimate_exceeds_remaining() {
    let mut eval = PreflightEvaluator {
        estimate: 40,
        actual: 30,
        calls: 0,
    };
    let Ok(report) = run_steps(&mut eval, 0, RunLimits::new(5, 50)) else {
        panic!("preflight limit check must stop cleanly");
    };

    assert_eq!(eval.calls, 1);
    assert_eq!(report.steps_executed, 1);
    assert_eq!(report.budget.used(), 30);
    assert_eq!(report.budget.remaining(), 20);
    assert_eq!(report.stop_reason, StopReason::BudgetExhausted);
}

#[test]
fn run_steps_rejects_completion_that_overshoots_budget() {
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        Ok::<_, UnitError>(StepOutcome::complete(*ctx.state + 1, 80))
    });

    let Ok(report) = run_steps(&mut eval, 1, RunLimits::new(3, 50)) else {
        panic!("overshoot must stop cleanly");
    };
    assert_eq!(report.stop_reason, StopReason::BudgetExhausted);
    assert_eq!(report.steps_executed, 1);
    assert_eq!(report.budget.used(), 50);
    assert_eq!(report.budget.overshoot(), 30);
    assert!(!report.trace[0].completed);
}

#[test]
fn run_steps_accepts_completion_on_exact_last_token_and_depth() {
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        Ok::<_, UnitError>(StepOutcome::complete(*ctx.state * 2, 50))
    });

    let Ok(report) = run_steps(&mut eval, 21, RunLimits::new(1, 50)) else {
        panic!("exact budget and depth completion should succeed");
    };
    assert_eq!(report.stop_reason, StopReason::Completed(42));
    assert_eq!(report.steps_executed, 1);
    assert_eq!(report.remaining_depth, 0);
    assert_eq!(report.budget.remaining(), 0);
    assert!(report.trace[0].completed);
}

#[test]
fn run_steps_preserves_partial_progress_on_evaluator_error() {
    let mut eval = FnStepEvaluator::new(|ctx: &StepContext<'_, u32>| {
        if ctx.step_index == 2 {
            return Err(UnitError("step failure"));
        }
        Ok(StepOutcome::<u32, ()>::continue_with(*ctx.state + 10, 15))
    });

    let Err(err) = run_steps(&mut eval, 5, RunLimits::new(5, 100)) else {
        panic!("expected evaluator error at step 2");
    };
    assert_eq!(err.step_index, 2);
    assert_eq!(err.remaining_depth, 3);
    assert_eq!(err.budget.used(), 30);
    assert_eq!(err.state, 25);
    assert_eq!(err.source, UnitError("step failure"));
}
