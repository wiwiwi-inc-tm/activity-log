use serde::{Deserialize, Deserializer, de::Error};

/// A version's id: its spelling, which the next page's `before` sends back as Figma wrote it,
/// and the number it names, which orders versions saved in the same instant (`00142` is 142).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FigmaVersionId {
    spelling: String,
    number: u64,
}

impl FigmaVersionId {
    pub(crate) fn as_str(&self) -> &str {
        &self.spelling
    }

    pub(crate) fn number(&self) -> u64 {
        self.number
    }
}

impl<'de> Deserialize<'de> for FigmaVersionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let spelling = String::deserialize(deserializer)?;
        let number = spelling
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| spelling.parse::<u64>().ok())
            .flatten()
            .ok_or_else(|| D::Error::custom("expected a numeric Figma version id"))?;
        Ok(Self { spelling, number })
    }
}
