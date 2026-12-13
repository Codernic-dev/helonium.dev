// SPDX-License-Identifier: Apache-2.0

use core::fmt;
use core::marker::PhantomData;

use crate::domain::model::{StepContext, StepOutcome};

type EvalMarker<S, O, E> = PhantomData<fn(&StepContext<'_, S>) -> Result<StepOutcome<S, O>, E>>;

/// Port interface implemented by bounded agent step evaluators.
pub trait StepEvaluator {
    /// State carried across iterative step evaluations.
    type State;
    /// Output produced when evaluation finishes before limits expire.
    type Output;
    /// Error type returned if an individual step evaluation fails.
    type Error;

    /// Optional pre-flight token estimate checked before executing a step.
    fn estimate_tokens(&self, _ctx: &StepContext<'_, Self::State>) -> u64 {
        0
    }

    /// Evaluates one iterative step using the provided context.
    fn evaluate_step(
        &mut self,
        ctx: &StepContext<'_, Self::State>,
    ) -> Result<StepOutcome<Self::State, Self::Output>, Self::Error>;
}

/// Adapter that wraps an `FnMut` closure as a [`StepEvaluator`].
pub struct FnStepEvaluator<F, S, O, E> {
    func: F,
    _marker: EvalMarker<S, O, E>,
}

impl<F, S, O, E> FnStepEvaluator<F, S, O, E>
where
    F: FnMut(&StepContext<'_, S>) -> Result<StepOutcome<S, O>, E>,
{
    /// Creates a closure-backed step evaluator adapter.
    pub fn new(func: F) -> Self {
        Self {
            func,
            _marker: PhantomData,
        }
    }
}

impl<F, S, O, E> StepEvaluator for FnStepEvaluator<F, S, O, E>
where
    F: FnMut(&StepContext<'_, S>) -> Result<StepOutcome<S, O>, E>,
{
    type State = S;
    type Output = O;
    type Error = E;

    fn evaluate_step(
        &mut self,
        ctx: &StepContext<'_, Self::State>,
    ) -> Result<StepOutcome<Self::State, Self::Output>, Self::Error> {
        (self.func)(ctx)
    }
}

impl<F, S, O, E> fmt::Debug for FnStepEvaluator<F, S, O, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FnStepEvaluator").finish_non_exhaustive()
    }
}
