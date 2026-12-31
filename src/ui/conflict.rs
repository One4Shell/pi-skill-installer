use std::path::PathBuf;

use crate::catalog::SkillEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Skip,
    Overwrite,
    Abort,
}

impl ConflictChoice {
    pub(crate) const ALL: [Self; 3] = [Self::Skip, Self::Overwrite, Self::Abort];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Skip => "Skip",
            Self::Overwrite => "Overwrite",
            Self::Abort => "Abort",
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            Self::Skip => Self::Overwrite,
            Self::Overwrite => Self::Abort,
            Self::Abort => Self::Skip,
        }
    }

    pub(crate) fn previous(self) -> Self {
        match self {
            Self::Skip => Self::Abort,
            Self::Overwrite => Self::Skip,
            Self::Abort => Self::Overwrite,
        }
    }
}

#[derive(Debug)]
pub(crate) struct PendingConflict {
    pub(crate) slot: usize,
    pub(crate) entry: SkillEntry,
    pub(crate) paths: Vec<PathBuf>,
}
