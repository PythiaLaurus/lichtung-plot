//! Accepted pairwise shelves in page coordinates.

use super::{SignificancePlacement, SignificancePlan};
use crate::{builder::PlotDescription, render::coordinates::CanonicalPoint, Result};

/// A comparison on one panel, indexed by the original annotation slot.
/// Coordinates are top-down CSS pixels on the accepted page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignificanceComparison {
    source_index: usize,
    placement: SignificancePlacement,
    geometry: Option<Geometry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    level: usize,
    line: [(f64, f64); 2],
    tips: [(f64, f64); 2],
}

impl SignificanceComparison {
    /// Original declaration index, including attached or hidden results.
    pub const fn source_index(&self) -> usize {
        self.source_index
    }

    /// Inside the data area or on the outer value-axis band.
    pub const fn placement(&self) -> SignificancePlacement {
        self.placement
    }

    /// True when the entire bracket was omitted.
    pub const fn is_hidden(&self) -> bool {
        self.geometry.is_none()
    }

    /// Zero-based packed level from the data towards the margin.
    pub fn level(&self) -> Option<usize> {
        self.geometry.map(|g| g.level)
    }

    /// Accepted endpoints of the main line in category anchor order.
    pub fn line(&self) -> Option<[(f64, f64); 2]> {
        self.geometry.map(|g| g.line)
    }

    /// Corresponding ends of the two ticks, towards the data.
    pub fn tips(&self) -> Option<[(f64, f64); 2]> {
        self.geometry.map(|g| g.tips)
    }
}

pub(crate) fn visible(source: &PlotDescription) -> bool {
    crate::elements::primary_emit::resolve_primary_role_override(
        source,
        crate::elements::ElementRole::Significance,
        None,
        None,
    )
    .visible
    .unwrap_or(true)
}

impl SignificancePlan {
    pub(crate) fn report(
        &self,
        source: &PlotDescription,
        root_height: f64,
    ) -> Result<Box<[SignificanceComparison]>> {
        if !source.primary_present_spec() || (self.brackets.is_empty() && self.hidden.is_empty()) {
            return Ok(Box::default());
        }
        let placement = source
            .payload
            .significance_layout
            .unwrap_or_default()
            .get_placement();
        let page = |point: CanonicalPoint| -> Result<_> {
            let point = point.inverted(root_height)?.value();
            Ok((point.x, point.y))
        };
        let shown = visible(source);
        let mut items = crate::data::source::collect_source(
            self.brackets
                .iter()
                .map(|bracket| {
                    let geometry = if shown {
                        let b = crate::render::backend::validate_bracket(
                            &bracket.geometry,
                            &bracket.style,
                        )?;
                        Some(Geometry {
                            level: bracket.level,
                            line: [page(b.line_start)?, page(b.line_end)?],
                            tips: [page(b.first_tick_end)?, page(b.second_tick_end)?],
                        })
                    } else {
                        None
                    };
                    Ok(SignificanceComparison {
                        source_index: bracket.source_index,
                        placement,
                        geometry,
                    })
                })
                .chain(self.hidden.iter().map(|&source_index| {
                    Ok(SignificanceComparison {
                        source_index,
                        placement,
                        geometry: None,
                    })
                })),
        )?;
        items.sort_unstable_by_key(SignificanceComparison::source_index);
        Ok(items.into_boxed_slice())
    }
}
