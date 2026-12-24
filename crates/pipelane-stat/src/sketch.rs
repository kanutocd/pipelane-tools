//! Percentiles from logarithmic buckets, after DDSketch. See
//! `docs/decisions.md`.

use std::collections::BTreeMap;

/// The relative error of a percentile.
const ACCURACY: f64 = 0.01;
/// Each bucket's upper bound is this many times its lower bound.
const GROWTH: f64 = (1.0 + ACCURACY) / (1.0 - ACCURACY);

/// Counts of values by magnitude. Merging adds counts, so the result does not
/// depend on how the values were split up.
#[derive(Default, Debug)]
pub struct Sketch {
    positive: BTreeMap<i32, u64>,
    negative: BTreeMap<i32, u64>,
    zero: u64,
}

/// Bucket `i` holds magnitudes in `(GROWTH^(i-1), GROWTH^i]`.
fn bucket(magnitude: f64) -> i32 {
    // At most about 37,000 either way for finite, non-zero numbers.
    #[allow(clippy::cast_possible_truncation)]
    let index = (magnitude.ln() / GROWTH.ln()).ceil() as i32;
    index
}

/// The value within `ACCURACY` of everything in a bucket.
fn middle(bucket: i32) -> f64 {
    // In logarithms, as `GROWTH^bucket` alone can overflow.
    (f64::from(bucket) * GROWTH.ln() + (2.0 / (GROWTH + 1.0)).ln()).exp()
}

impl Sketch {
    pub fn add(&mut self, value: f64) {
        if value > 0.0 {
            *self.positive.entry(bucket(value)).or_default() += 1;
        } else if value < 0.0 {
            *self.negative.entry(bucket(-value)).or_default() += 1;
        } else {
            self.zero += 1;
        }
    }

    pub fn merge(&mut self, other: Self) {
        for (bucket, count) in other.positive {
            *self.positive.entry(bucket).or_default() += count;
        }
        for (bucket, count) in other.negative {
            *self.negative.entry(bucket).or_default() += count;
        }
        self.zero += other.zero;
    }

    /// The value at position `ceil(percent / 100 * count)` of the sorted
    /// values, or `None` if there are none.
    pub fn percentile(&self, percent: u8) -> Option<f64> {
        let negative = self.negative.iter().rev().map(|(&b, &n)| (-middle(b), n));
        let zero = std::iter::once((0.0, self.zero));
        let positive = self.positive.iter().map(|(&b, &n)| (middle(b), n));
        let count: u64 = self.negative.values().chain(self.positive.values()).sum();
        let rank = ((count + self.zero) * u64::from(percent)).div_ceil(100);
        let mut seen = 0;
        negative
            .chain(zero)
            .chain(positive)
            .find(|&(_, n)| {
                seen += n;
                n > 0 && seen >= rank
            })
            .map(|(value, _)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sketch(values: &[f64]) -> Sketch {
        let mut sketch = Sketch::default();
        values.iter().for_each(|&v| sketch.add(v));
        sketch
    }

    #[test]
    fn every_percentile_is_within_the_bound_across_magnitudes_and_signs() {
        let mut values: Vec<f64> = (-300..=300)
            .flat_map(|e| [1.0, 3.7, 9.999].map(|m| m * 10f64.powi(e)))
            .flat_map(|v| [v, -v])
            .chain([0.0, 0.0, f64::MAX, f64::MIN])
            .collect();
        let sketch = sketch(&values);
        values.sort_by(f64::total_cmp);
        for percent in 1..=99 {
            let exact = values[(usize::from(percent) * values.len()).div_ceil(100) - 1];
            let got = sketch.percentile(percent).unwrap_or(f64::NAN);
            assert!(
                (got - exact).abs() <= exact.abs() * (ACCURACY + 1e-9),
                "p{percent} is {got}, exactly {exact}"
            );
        }
    }

    #[test]
    fn merging_does_not_depend_on_the_split() {
        let values: Vec<f64> = (-500..1500).map(|i| f64::from(i) * 1.7).collect();
        let whole = sketch(&values);
        for parts in [2, 7, 100] {
            let mut merged = Sketch::default();
            for part in values.chunks(parts).rev() {
                merged.merge(sketch(part));
            }
            for percent in 1..=99 {
                assert_eq!(merged.percentile(percent), whole.percentile(percent));
            }
        }
        assert_eq!(Sketch::default().percentile(50), None);
    }
}
