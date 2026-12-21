//! Declaration provenance lives on the immutable component, never on a mark
//! produced for an observation. A missing source denotes an authored leaf.

use super::{ReadingContext, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Publication,
    Nature,
    Science,
    Chi,
}

impl Preset {
    pub(crate) fn theme(self) -> Theme {
        match self {
            Self::Publication => Theme::publication(),
            Self::Nature => Theme::nature(),
            Self::Science => Theme::science(),
            Self::Chi => Theme::chi(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Preset(Preset, super::mark::Role),
    Reading(Preset, ReadingContext, super::mark::Role),
    // An outline pen is the same in every role, including authored outlines
    // absent from the selected preset.
    Pen(ReadingContext),
}

impl Source {
    pub(super) fn preset(self) -> Option<Preset> {
        match self {
            Self::Preset(preset, _) | Self::Reading(preset, _, _) => Some(preset),
            Self::Pen(_) => None,
        }
    }
}
