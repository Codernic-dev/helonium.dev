// SPDX-License-Identifier: Apache-2.0

use t4_budget_rs::{
    AgentExecutor, RunSummary, StepAction, StepError, StopReason, run_steps_with_executor,
};

struct ScriptedExecutor {
    responses: Vec<Result<StepAction, StepError>>,
    cursor: usize,
}

impl ScriptedExecutor {
    fn new(responses: Vec<Result<StepAction, StepError>>) -> Self {
        Self {
            responses,
            cursor: 0,
        }
    }
}

impl AgentExecutor for ScriptedExecutor {
    fn execute_step(
        &mut self,
        _step_index: u32,
        _remaining_depth: u32,
        _remaining_budget: u64,
    ) -> Result<StepAction, StepError> {
        let next = self
            .responses
            .get(self.cursor)
            .cloned()
            .unwrap_or(Ok(StepAction::Complete { tokens_used: 0 }));
        self.cursor += 1;
        next
    }
}

#[test]
fn executor_completes_before_limits() {
    let mut exec = ScriptedExecutor::new(vec![
        Ok(StepAction::Continue { tokens_used: 12 }),
        Ok(StepAction::Complete { tokens_used: 8 }),
    ]);

    let summary = run_steps_with_executor(&mut exec, 5, 100).expect("must succeed");
    assert_eq!(
        summary,
        RunSummary {
            steps_executed: 2,
            tokens_spent: 20,
            remaining_depth: 3,
            remaining_budget: 80,
            stop_reason: StopReason::Completed,
        }
    );
}

#[test]
fn executor_overspend_clamps_cleanly_at_zero() {
    let mut exec = ScriptedExecutor::new(vec![Ok(StepAction::Continue { tokens_used: 500 })]);

    let summary = run_steps_with_executor(&mut exec, 4, 40).expect("must succeed");
    assert_eq!(summary.steps_executed, 1);
    assert_eq!(summary.tokens_spent, 40);
    assert_eq!(summary.remaining_budget, 0);
    assert_eq!(summary.remaining_depth, 3);
    assert_eq!(summary.stop_reason, StopReason::BudgetExhausted);
}

#[test]
fn executor_error_propagates_cleanly() {
    let mut exec = ScriptedExecutor::new(vec![
        Ok(StepAction::Continue { tokens_used: 5 }),
        Err(StepError::ExecutorFailed("tool timeout".to_string())),
    ]);

    let err = run_steps_with_executor(&mut exec, 4, 40).expect_err("must fail");
    assert_eq!(err, StepError::ExecutorFailed("tool timeout".to_string()));
}
