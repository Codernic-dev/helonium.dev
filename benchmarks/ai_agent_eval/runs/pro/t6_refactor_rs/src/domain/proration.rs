// SPDX-License-Identifier: Apache-2.0

use super::error::DomainError;
use super::types::{ProrationRatio, RoundingMode};

#[cfg(test)]
#[path = "proration_tests.rs"]
mod tests;

/// Sums a slice of `i64` cent values using checked addition.
pub(crate) fn checked_sum_i64(values: &[i64]) -> Result<i64, DomainError> {
    values
        .iter()
        .try_fold(0_i64, |acc, &v| acc.checked_add(v).ok_or(DomainError::ArithmeticOverflow))
}

/// Validates allocation weights and returns their checked positive sum.
pub(crate) fn validate_weights(weights: &[i64]) -> Result<i64, DomainError> {
    if weights.is_empty() {
        return Err(DomainError::EmptyWeights);
    }
    for (index, &weight) in weights.iter().enumerate() {
        if weight < 0 {
            return Err(DomainError::NegativeWeight { index, weight });
        }
    }
    let total = checked_sum_i64(weights)?;
    if total <= 0 {
        return Err(DomainError::NonPositiveTotalWeight(total));
    }
    Ok(total)
}

fn div_rounded_i128(num: i128, den: i128, rounding: RoundingMode) -> i128 {
    let quot = num / den;
    let rem = num % den;
    if rounding == RoundingMode::HalfUp && rem != 0 {
        let doubled = rem.unsigned_abs().saturating_mul(2);
        if doubled >= den as u128 {
            return quot + num.signum();
        }
    }
    quot
}

/// Prorates a single integer cent amount by `numerator / divisor`.
///
/// Guards against `divisor <= 0` and integer overflow using checked arithmetic.
pub fn prorate_cents(
    amount_cents: i64,
    numerator: i64,
    divisor: i64,
    rounding: RoundingMode,
) -> Result<i64, DomainError> {
    if divisor <= 0 {
        return Err(DomainError::InvalidDivisor(divisor));
    }
    let product = (amount_cents as i128)
        .checked_mul(numerator as i128)
        .ok_or(DomainError::ArithmeticOverflow)?;
    let quot = div_rounded_i128(product, divisor as i128, rounding);
    i64::try_from(quot).map_err(|_| DomainError::ArithmeticOverflow)
}

fn compute_quotients_and_remainders(
    amounts: &[i64],
    numerator: i64,
    divisor: i64,
) -> Result<(Vec<i64>, Vec<i128>), DomainError> {
    let mut quotients = Vec::with_capacity(amounts.len());
    let mut remainders = Vec::with_capacity(amounts.len());
    let den = divisor as i128;
    for &amount in amounts {
        let product = (amount as i128)
            .checked_mul(numerator as i128)
            .ok_or(DomainError::ArithmeticOverflow)?;
        let quot = i64::try_from(product / den).map_err(|_| DomainError::ArithmeticOverflow)?;
        quotients.push(quot);
        remainders.push(product % den);
    }
    Ok((quotients, remainders))
}

fn apply_remainder_adjustments(
    quotients: &mut [i64],
    remainders: &[i128],
    delta: i64,
) -> Result<(), DomainError> {
    if delta == 0 {
        return Ok(());
    }
    let positive = delta > 0;
    let count = usize::try_from(delta.unsigned_abs()).map_err(|_| DomainError::ArithmeticOverflow)?;
    let step: i64 = if positive { 1 } else { -1 };
    let mut candidates: Vec<(usize, u128)> = remainders
        .iter()
        .enumerate()
        .filter_map(|(idx, &rem)| {
            let matches = (positive && rem > 0) || (!positive && rem < 0);
            matches.then_some((idx, rem.unsigned_abs()))
        })
        .collect();
    if candidates.len() < count {
        return Err(DomainError::ArithmeticOverflow);
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (idx, _) in candidates.into_iter().take(count) {
        quotients[idx] = quotients[idx]
            .checked_add(step)
            .ok_or(DomainError::ArithmeticOverflow)?;
    }
    Ok(())
}

/// Prorates line amounts by `numerator / divisor` with deterministic remainder distribution.
///
/// Guarantees that the sum of returned line amounts equals `prorate_cents(sum(amounts), ...)`.
pub fn prorate_amounts(
    amounts: &[i64],
    numerator: i64,
    divisor: i64,
    rounding: RoundingMode,
) -> Result<Vec<i64>, DomainError> {
    if divisor <= 0 {
        return Err(DomainError::InvalidDivisor(divisor));
    }
    if amounts.is_empty() {
        return Ok(Vec::new());
    }
    let total = checked_sum_i64(amounts)?;
    let target_total = prorate_cents(total, numerator, divisor, rounding)?;
    let (mut quotients, remainders) = compute_quotients_and_remainders(amounts, numerator, divisor)?;
    let base_sum = checked_sum_i64(&quotients)?;
    let delta = target_total
        .checked_sub(base_sum)
        .ok_or(DomainError::ArithmeticOverflow)?;
    apply_remainder_adjustments(&mut quotients, &remainders, delta)?;
    Ok(quotients)
}

/// Sequentially applies multiple proration stages, reconciling cent totals at every stage.
pub fn prorate_multi_stage(
    amounts: &[i64],
    stages: &[ProrationRatio],
    rounding: RoundingMode,
) -> Result<Vec<i64>, DomainError> {
    let mut current = amounts.to_vec();
    for stage in stages {
        current = prorate_amounts(&current, stage.numerator(), stage.divisor(), rounding)?;
    }
    Ok(current)
}

/// Allocates `total_cents` across weighted buckets with deterministic remainder distribution.
pub fn allocate_by_weights(
    total_cents: i64,
    weights: &[i64],
    rounding: RoundingMode,
) -> Result<Vec<i64>, DomainError> {
    let total_weight = validate_weights(weights)?;
    prorate_amounts(weights, total_cents, total_weight, rounding)
}
