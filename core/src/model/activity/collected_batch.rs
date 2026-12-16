use crate::model::{ActivityEntry, Omissions};

/// One connection's result before projection.
#[derive(Debug, Clone, Default)]
pub struct CollectedBatch {
    pub entries: Vec<ActivityEntry>,
    pub omissions: Omissions,
}

impl From<Vec<ActivityEntry>> for CollectedBatch {
    fn from(entries: Vec<ActivityEntry>) -> Self {
        Self {
            entries,
            omissions: Omissions::default(),
        }
    }
}
