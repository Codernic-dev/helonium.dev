// SPDX-License-Identifier: Apache-2.0

//! Pure integer-cent proration helpers with deterministic remainder distribution.

use crate::ports::ProrationError;

/// Validates that `weights` is non-empty, non-negative, and has positive sum.
pub fn validate_weights(weights: &[i64]) -> Result<i64, ProrationError> {
    if weights.is_empty() {
        return Err(ProrationError::EmptyAllocation);
    }
    let mut total_weight: i64 = 0;
    for &weight in weights {
        if weight < 0 {
            return Err(ProrationError::InvalidWeight);
        }
        total_weight = total_weight
            .checked_add(weight)
            .ok_or(ProrationError::ArithmeticOverflow)?;
    }
    if total_weight <= 0 {
        return Err(ProrationError::InvalidDivisor);
    }
    Ok(total_weight)
}

/// Prorates `total_cents` evenly across `divisor` buckets.
///
/// Remainder cents are assigned deterministically to the earliest buckets.
pub fn prorate_equal(total_cents: i64, divisor: i64) -> Result<Vec<i64>, ProrationError> {
    if divisor <= 0 {
        return Err(ProrationError::InvalidDivisor);
    }
    let count = usize::try_from(divisor).map_err(|_| ProrationError::ArithmeticOverflow)?;
    let abs_total = i128::from(total_cents).abs();
    let sign = i128::from(total_cents.signum());
    let div = i128::from(divisor);
    let base = abs_total / div;
    let remainder = abs_total % div;
    let mut shares = Vec::with_capacity(count);
    for idx in 0..divisor {
        let extra = i128::from(i128::from(idx) < remainder);
        let value = (base + extra) * sign;
        shares.push(i64::try_from(value).map_err(|_| ProrationError::ArithmeticOverflow)?);
    }
    Ok(shares)
}

/// Computes a single proportional share `amount_cents * numerator / denominator`
/// rounded toward zero using checked `i128` intermediate arithmetic.
pub fn prorate_ratio(
    amount_cents: i64,
    numerator: i64,
    denominator: i64,
) -> Result<i64, ProrationError> {
    if denominator <= 0 {
        return Err(ProrationError::InvalidDivisor);
    }
    let product = i128::from(amount_cents)
        .checked_mul(i128::from(numerator))
        .ok_or(ProrationError::ArithmeticOverflow)?;
    let quotient = product / i128::from(denominator);
    i64::try_from(quotient).map_err(|_| ProrationError::ArithmeticOverflow)
}

struct BaseShares {
    bases: Vec<i128>,
    remainders: Vec<(usize, i128)>,
    leftover: i128,
}

fn compute_base_and_remainders(
    abs_total: i128,
    weights: &[i64],
    total_weight: i128,
) -> Result<BaseShares, ProrationError> {
    let mut bases = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    let mut sum_base: i128 = 0;
    for (idx, &weight) in weights.iter().enumerate() {
        let product = abs_total
            .checked_mul(i128::from(weight))
            .ok_or(ProrationError::ArithmeticOverflow)?;
        let base = product / total_weight;
        let rem = product % total_weight;
        bases.push(base);
        remainders.push((idx, rem));
        sum_base = sum_base
            .checked_add(base)
            .ok_or(ProrationError::ArithmeticOverflow)?;
    }
    Ok(BaseShares {
        bases,
        remainders,
        leftover: abs_total - sum_base,
    })
}

/// Prorates `total_cents` proportionally across `weights` using Hamilton's
/// largest-remainder method with deterministic lowest-index tie-breaking.
pub fn prorate_weighted(total_cents: i64, weights: &[i64]) -> Result<Vec<i64>, ProrationError> {
    let total_weight = i128::from(validate_weights(weights)?);
    let abs_total = i128::from(total_cents).abs();
    let sign = i128::from(total_cents.signum());
    let mut split = compute_base_and_remainders(abs_total, weights, total_weight)?;
    let leftover_count =
        usize::try_from(split.leftover).map_err(|_| ProrationError::ArithmeticOverflow)?;
    split
        .remainders
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for &(idx, _) in split.remainders.iter().take(leftover_count) {
        split.bases[idx] = split.bases[idx]
            .checked_add(1)
            .ok_or(ProrationError::ArithmeticOverflow)?;
    }
    split
        .bases
        .into_iter()
        .map(|val| i64::try_from(val * sign).map_err(|_| ProrationError::ArithmeticOverflow))
        .collect()
}
