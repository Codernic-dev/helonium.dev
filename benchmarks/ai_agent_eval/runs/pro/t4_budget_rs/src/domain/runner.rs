// SPDX-License-Identifier: Apache-2.0

use crate::domain::budget::{ChargeResult, TokenBudget};
use crate::domain::model::{
    RunError, RunLimits, RunReport, RunResult, StepContext, StepDecision, StepRecord, StopReason,
};
use crate::ports::StepEvaluator;

enum StepProgress<O> {
    Continue,
    Stop(StopReason<O>),
}

struct RunnerState<S> {
    state: S,
    remaining_depth: u32,
    steps_executed: u32,
    budget: TokenBudget,
    trace: Vec<StepRecord>,
}

impl<S> RunnerState<S> {
    fn new(initial_state: S, limits: RunLimits) -> Self {
        Self {
            state: initial_state,
            remaining_depth: limits.max_depth,
            steps_executed: 0,
            budget: TokenBudget::new(limits.token_budget),
            trace: Vec::new(),
        }
    }

    fn context(&self) -> StepContext<'_, S> {
        StepContext {
            step_index: self.steps_executed,
            remaining_depth: self.remaining_depth,
            remaining_budget: self.budget.remaining(),
            tokens_used: self.budget.used(),
            state: &self.state,
        }
    }

    fn check_budget<E>(&self, evaluator: &E) -> Option<StopReason<E::Output>>
    where
        E: StepEvaluator<State = S>,
    {
        if self.budget.is_exhausted() {
            return Some(StopReason::BudgetExhausted);
        }
        let estimated = evaluator.estimate_tokens(&self.context());
        if !self.budget.can_afford(estimated) {
            return Some(StopReason::BudgetExhausted);
        }
        None
    }

    fn advance_one_step<E>(&mut self, evaluator: &mut E) -> Result<StepProgress<E::Output>, E::Error>
    where
        E: StepEvaluator<State = S>,
    {
        let outcome = {
            let ctx = self.context();
            evaluator.evaluate_step(&ctx)?
        };
        let charge = self.budget.charge(outcome.tokens_used);
        let completed =
            matches!(outcome.decision, StepDecision::Complete { .. }) && !charge.is_overshoot();
        self.record_step(outcome.tokens_used, charge.charged(), completed);
        Ok(self.apply_decision(outcome.decision, charge))
    }

    fn record_step(&mut self, tokens_reported: u64, tokens_charged: u64, completed: bool) {
        self.trace.push(StepRecord {
            step_index: self.steps_executed,
            remaining_depth: self.remaining_depth,
            tokens_reported,
            tokens_charged,
            completed,
        });
        self.steps_executed = self.steps_executed.saturating_add(1);
        self.remaining_depth = self.remaining_depth.saturating_sub(1);
    }

    fn apply_decision<O>(
        &mut self,
        decision: StepDecision<S, O>,
        charge: ChargeResult,
    ) -> StepProgress<O> {
        match decision {
            StepDecision::Continue { next_state } => {
                self.state = next_state;
                if charge.is_overshoot() {
                    StepProgress::Stop(StopReason::BudgetExhausted)
                } else {
                    StepProgress::Continue
                }
            }
            StepDecision::Complete { output } => {
                if charge.is_overshoot() {
                    StepProgress::Stop(StopReason::BudgetExhausted)
                } else {
                    StepProgress::Stop(StopReason::Completed(output))
                }
            }
        }
    }

    fn into_report<O>(self, stop_reason: StopReason<O>) -> RunReport<S, O> {
        RunReport {
            stop_reason,
            final_state: self.state,
            steps_executed: self.steps_executed,
            remaining_depth: self.remaining_depth,
            budget: self.budget,
            trace: self.trace,
        }
    }

    fn into_error<E>(self, source: E) -> RunError<S, E> {
        RunError {
            step_index: self.steps_executed,
            remaining_depth: self.remaining_depth,
            budget: self.budget,
            state: self.state,
            source,
        }
    }
}

/// Runs bounded iterative step evaluation until completion, depth 0, or budget exhaustion.
pub fn run_steps<E>(
    evaluator: &mut E,
    initial_state: E::State,
    limits: RunLimits,
) -> RunResult<E::State, E::Output, E::Error>
where
    E: StepEvaluator,
{
    let mut runner = RunnerState::new(initial_state, limits);
    for _ in 0..limits.max_depth {
        if let Some(reason) = runner.check_budget(evaluator) {
            return Ok(runner.into_report(reason));
        }
        match runner.advance_one_step(evaluator) {
            Ok(StepProgress::Continue) => {}
            Ok(StepProgress::Stop(reason)) => return Ok(runner.into_report(reason)),
            Err(source) => return Err(runner.into_error(source)),
        }
    }
    Ok(runner.into_report(StopReason::DepthExhausted))
}

/// Service wrapper injecting a [`StepEvaluator`] port for bounded execution.
#[derive(Debug)]
pub struct StepRunner<E> {
    evaluator: E,
}

impl<E: StepEvaluator> StepRunner<E> {
    /// Creates a bounded step runner service around the given evaluator port.
    pub fn new(evaluator: E) -> Self {
        Self { evaluator }
    }

    /// Executes bounded iterative steps using the injected evaluator.
    pub fn run(
        &mut self,
        initial_state: E::State,
        limits: RunLimits,
    ) -> RunResult<E::State, E::Output, E::Error> {
        run_steps(&mut self.evaluator, initial_state, limits)
    }

    /// Consumes the service and returns the underlying evaluator port.
    pub fn into_inner(self) -> E {
        self.evaluator
    }
}
