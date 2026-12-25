use serde::Serialize;
use std::collections::BTreeMap;

const BASE: f64 = 0.1;
const GROWTH: f64 = 1.01;

pub fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Latency histogram with 1% wide buckets: small, fixed memory, about 0.5% error.
#[derive(Default)]
pub struct Histogram {
    buckets: BTreeMap<i32, u64>,
    count: u64,
    sum: f64,
    min: f64,
    max: f64,
}

impl Histogram {
    pub fn record(&mut self, ms: f64) {
        let index = if ms <= BASE { 0 } else { ((ms / BASE).ln() / GROWTH.ln()).ceil() as i32 };
        *self.buckets.entry(index).or_default() += 1;
        self.min = if self.count == 0 { ms } else { self.min.min(ms) };
        self.max = self.max.max(ms);
        self.count += 1;
        self.sum += ms;
    }

    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        let target = ((p / 100.0 * self.count as f64).ceil() as u64).max(1);
        if target == self.count {
            return Some(self.max);
        }
        let mut seen = 0;
        for (index, count) in &self.buckets {
            seen += count;
            if seen >= target {
                return Some((BASE * GROWTH.powf(f64::from(*index) - 0.5)).clamp(self.min, self.max));
            }
        }
        Some(self.max)
    }

    fn some(&self, value: f64) -> Option<f64> {
        (self.count > 0).then(|| round2(value))
    }
}

/// One finished attempt. `ms` is None when no response time exists (for example, connection refused).
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub ms: Option<f64>,
    pub status: Option<u16>,
    pub bytes: u64,
    pub error: Option<String>,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub requests: u64,
    pub errors: u64,
    pub error_rate_pct: f64,
    pub rps: f64,
    pub bytes: u64,
    pub avg: Option<f64>,
    pub min: Option<f64>,
    pub p50: Option<f64>,
    pub p90: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Default)]
pub struct Counter {
    pub requests: u64,
    pub errors: u64,
    bytes: u64,
    latency: Histogram,
}

impl Counter {
    pub fn record(&mut self, outcome: &Outcome) {
        self.requests += 1;
        self.bytes += outcome.bytes;
        self.errors += u64::from(outcome.error.is_some());
        if let Some(ms) = outcome.ms {
            self.latency.record(ms);
        }
    }

    pub fn summary(&self, seconds: f64) -> Summary {
        let l = &self.latency;
        let percentile = |p| l.percentile(p).map(round2);
        Summary {
            requests: self.requests,
            errors: self.errors,
            error_rate_pct: if self.requests == 0 { 0.0 } else { round2(self.errors as f64 / self.requests as f64 * 100.0) },
            rps: if seconds > 0.0 { round2(self.requests as f64 / seconds) } else { 0.0 },
            bytes: self.bytes,
            avg: l.some(l.sum / l.count.max(1) as f64),
            min: l.some(l.min),
            p50: percentile(50.0),
            p90: percentile(90.0),
            p95: percentile(95.0),
            p99: percentile(99.0),
            max: l.some(l.max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_within_one_percent() {
        let mut h = Histogram::default();
        assert_eq!(h.percentile(95.0), None);
        (1..=10_000).for_each(|i| h.record(f64::from(i) / 10.0));
        for p in [50.0, 90.0, 95.0, 99.0] {
            let got = h.percentile(p).unwrap();
            assert!((got - p * 10.0).abs() <= p * 0.1, "p{p} was {got}");
        }
        assert_eq!(h.percentile(100.0), Some(1000.0));
    }

    #[test]
    fn an_empty_counter_has_no_times() {
        let s = Counter::default().summary(1.0);
        assert_eq!((s.requests, s.error_rate_pct, s.avg, s.min, s.p95), (0, 0.0, None, None, None));
    }
}
