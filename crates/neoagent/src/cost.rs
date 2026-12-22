//! What requests cost, and the limit a person sets for a month.
//!
//! Providers charge the person's own account; these are estimates from the providers' public
//! prices, so a person sees what they are spending as they go.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// When the built-in prices were looked up.
pub const PRICES_FROM: &str = "2026-12-22";

/// Tokens used, by how they are charged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Read for the first time.
    pub input: u64,
    /// Read for the first time and kept for next time.
    pub kept: u64,
    /// Read again from what was kept.
    pub reread: u64,
    pub output: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, o: Self) {
        self.input += o.input;
        self.kept += o.kept;
        self.reread += o.reread;
        self.output += o.output;
    }
}

impl Usage {
    /// Everything the model read.
    pub fn read(&self) -> u64 {
        self.input + self.kept + self.reread
    }
}

/// Dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub kept: f64,
    pub reread: f64,
    pub output: f64,
}

impl Price {
    const fn new(input: f64, kept: f64, reread: f64, output: f64) -> Self {
        Self { input, kept, reread, output }
    }

    /// What `u` costs, in dollars.
    pub fn of(&self, u: Usage) -> f64 {
        let part = |n: u64, p: f64| n as f64 * p / 1e6;
        part(u.input, self.input) + part(u.kept, self.kept) + part(u.reread, self.reread) + part(u.output, self.output)
    }
}

/// The public prices, by how model ids begin; the longest match counts.
const PRICES: &[(&str, Price)] = &[
    ("claude-opus-5-6", Price::new(4.0, 5.0, 0.2, 20.0)),
    ("claude-opus-5-5", Price::new(4.0, 5.0, 0.2, 20.0)),
    ("claude-opus-5", Price::new(5.0, 6.25, 0.5, 25.0)),
    ("claude-opus-4", Price::new(5.0, 6.25, 0.5, 25.0)),
    ("claude-fable-5-2", Price::new(8.0, 10.0, 0.2, 40.0)),
    ("claude-fable-5", Price::new(10.0, 12.5, 1.0, 50.0)),
    ("claude-sonnet-5-6", Price::new(2.0, 2.5, 0.1, 10.0)),
    ("claude-sonnet-5", Price::new(2.0, 2.5, 0.2, 10.0)),
    ("claude-sonnet-4", Price::new(3.0, 3.75, 0.3, 15.0)),
    // Prompts of over 100,000 tokens cost more; NeoAgent's stay far below.
    ("claude-haiku-5-5", Price::new(0.1, 0.125, 0.01, 0.5)),
    ("claude-haiku-4-5", Price::new(1.0, 1.25, 0.1, 5.0)),
    ("gemini-4-carbon", Price::new(4.0, 4.0, 0.2, 20.0)),
    ("gemini-4-neon", Price::new(3.0, 3.0, 0.15, 15.0)),
    ("gemini-4-hydrogen", Price::new(1.5, 1.5, 0.075, 7.5)),
    ("gemini-helium", Price::new(1.5, 1.5, 0.075, 7.5)),
    // The full price; until the end of 2026 it is half.
    ("gemini-3.8-flash", Price::new(1.5, 1.5, 0.15, 7.5)),
    ("gemini-3.6-flash", Price::new(1.5, 1.5, 0.15, 7.5)),
    ("gemini-3.5-flash-lite", Price::new(0.3, 0.3, 0.03, 2.5)),
    ("gemini-3.1-pro", Price::new(2.0, 2.0, 0.2, 12.0)),
];

/// The public price of a model, if it is known.
pub fn price_of(model: &str) -> Option<Price> {
    let model = model.trim_start_matches("models/");
    PRICES.iter().filter(|(id, _)| model.starts_with(id)).max_by_key(|(id, _)| id.len()).map(|(_, p)| *p)
}

/// What to reckon with when the price of a model is not known: as much as the dearer ones cost, so
/// a limit errs on the safe side.
pub const UNKNOWN: Price = Price::new(5.0, 6.25, 0.5, 25.0);

/// Dollars as people read them: "$0.04", "under 1¢".
pub fn dollars(x: f64) -> String {
    if x <= 0.0 {
        "$0".into()
    } else if x < 0.01 {
        "under 1¢".into()
    } else {
        format!("${x:.2}")
    }
}

/// What was spent, month by month.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ledger {
    /// Dollars by month ("2026-12").
    pub months: BTreeMap<String, f64>,
    /// How many requests, by month.
    pub requests: BTreeMap<String, u32>,
    /// The most to spend in a month, if a person set one.
    pub limit: Option<f64>,
}

impl Ledger {
    pub fn spent(&self, month: &str) -> f64 {
        self.months.get(month).copied().unwrap_or(0.0)
    }

    pub fn add(&mut self, month: &str, dollars: f64) {
        *self.months.entry(month.to_owned()).or_default() += dollars.max(0.0);
        while self.months.len() > 24 {
            self.months.pop_first();
        }
    }

    pub fn count(&mut self, month: &str) {
        *self.requests.entry(month.to_owned()).or_default() += 1;
        while self.requests.len() > 24 {
            self.requests.pop_first();
        }
    }

    /// What may still be spent this month (`None`: there is no limit).
    pub fn left(&self, month: &str) -> Option<f64> {
        self.limit.map(|l| (l - self.spent(month)).max(0.0))
    }
}

/// The month of a time given in seconds since 1970 (UTC), as "2026-12".
pub fn month(unix: u64) -> String {
    // Civil date from days, after Howard Hinnant's public-domain `civil_from_days`.
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_price_counts() {
        assert_eq!(price_of("claude-opus-5-6").map(|p| p.input), Some(4.0));
        assert_eq!(price_of("claude-opus-5-20260101").map(|p| p.input), Some(5.0));
        assert_eq!(price_of("models/gemini-3.8-flash-001").map(|p| p.output), Some(7.5));
        assert_eq!(price_of("someone-elses-model"), None);
        let u = Usage { input: 1_000_000, kept: 0, reread: 1_000_000, output: 100_000 };
        assert!((Price::new(4.0, 5.0, 0.2, 20.0).of(u) - 6.2).abs() < 1e-9);
    }

    #[test]
    fn months_and_limits() {
        assert_eq!(month(0), "1970-01");
        assert_eq!(month(1_798_761_599), "2026-12");
        assert_eq!(month(1_798_761_600), "2027-01");
        assert_eq!(month(1_709_164_800), "2024-02");
        let mut l = Ledger { limit: Some(1.0), ..Ledger::default() };
        l.add("2026-12", 0.75);
        assert_eq!(l.left("2026-12"), Some(0.25));
        assert_eq!(l.left("2027-01"), Some(1.0));
        l.add("2026-12", 5.0);
        assert_eq!(l.left("2026-12"), Some(0.0));
    }
}
