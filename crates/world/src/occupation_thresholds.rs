use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActiveThreshold {
    pub id: String,
    pub threshold_raw: i64,
}

impl Saveable for ActiveThreshold {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self);
    }
}

/// Increasing, unique raw thresholds; IDs identify the selected definitions.
/// Persisting this value does not by itself establish a World save schema.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveThresholds {
    pub entries: Vec<ActiveThreshold>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Enable,
    Disable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransitionError {
    InvalidActive,
    Unknown { id: String, input: &'static str },
    DefinitionMismatch { id: String },
    Arithmetic { id: String },
    Effect { id: String, transition: Transition, message: String },
}

impl ActiveThresholds {
    pub fn from_entries(entries: Vec<ActiveThreshold>) -> Result<Self, TransitionError> {
        let active = Self { entries };
        active.validate()?;
        Ok(active)
    }

    pub fn from_entries_unchecked(entries: Vec<ActiveThreshold>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[ActiveThreshold] {
        &self.entries
    }

    pub fn entries_mut(&mut self) -> &mut Vec<ActiveThreshold> {
        &mut self.entries
    }

    pub fn validate(&self) -> Result<(), TransitionError> {
        let mut ids = std::collections::BTreeSet::new();
        if self.entries.windows(2).any(|w| matches!(w, [a, b] if a.threshold_raw >= b.threshold_raw))
            || self.entries.iter().any(|entry| entry.id.is_empty() || !ids.insert(entry.id.as_str()))
        {
            return Err(TransitionError::InvalidActive);
        }
        Ok(())
    }
}

impl Saveable for ActiveThresholds {
    fn state(&mut self, b: &mut Bin) {
        b.vec(&mut self.entries);
        if self.validate().is_err() {
            b.fail("invalid active occupation thresholds");
        }
    }
}
