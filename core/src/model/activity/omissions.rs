use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;

use crate::model::{CollectOptions, IncompleteReason};

/// Known omissions by UTC day, including days with no entries.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Omissions(pub BTreeMap<NaiveDate, BTreeSet<IncompleteReason>>);

impl Omissions {
    pub fn record(&mut self, span: &CollectOptions, reason: IncompleteReason) {
        let (first, last) = span.utc_days();
        for day in first.iter_days().take_while(|day| *day <= last) {
            self.record_day(day, reason);
        }
    }

    pub fn record_day(&mut self, day: NaiveDate, reason: IncompleteReason) {
        self.0.entry(day).or_default().insert(reason);
    }
}
