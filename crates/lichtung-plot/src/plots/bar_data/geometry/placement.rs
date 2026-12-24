//! Bar placement changes the geometry of a prepared series, never its grouping.
use super::{error, BarMode, PlotDescription, Result};
use crate::{
    data::{GroupDimension, GroupDimensionRef},
    plots::{PlotKind, PositionKind, PositionOffset},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Placement {
    pub(super) grouped: bool,
    pub(super) compact: bool,
    pub(super) span: Option<PositionOffset>,
}

impl PlotDescription {
    pub(super) fn bar_placement(&self) -> Result<Placement> {
        let mut placement = Placement {
            grouped: crate::plots::bar_data::mode(self) == BarMode::Grouped,
            ..Placement::default()
        };
        let mut dodge = None;
        let steps = self.payload.position.steps();
        for step in steps {
            step.validate()?;
            match step.kind() {
                PositionKind::Identity => {}
                PositionKind::Dodge if dodge.is_none() => dodge = Some(step),
                _ => return Err(error("bar position accepts identity or one dodge")),
            }
        }
        let Some(step) = dodge else {
            placement.grouped &= steps.is_empty();
            return Ok(placement);
        };
        let series = self
            .legend_group_values()
            .ok_or_else(|| error("bar dodge requires a bound series"))?;
        if let Some(by) = step.get_by() {
            let matches = match by {
                [GroupDimensionRef::Role(GroupDimension::Series)] => true,
                [GroupDimensionRef::Named(key)] => series.original_field() == *key,
                _ => false,
            };
            if !matches {
                return Err(error(format!(
                    "bar dodge by {by:?} must select the bound Series ({:?})",
                    series.original_field()
                )));
            }
        }
        let [x, y] = step.offsets();
        placement.span = match (self.kind(), x, y) {
            (PlotKind::Bar, x, None) => x,
            (PlotKind::HorizontalBar, None, y) => y,
            _ => return Err(error(
                "bar dodge span must follow the category axis (x for bar, y for horizontal_bar)",
            )),
        };
        placement.compact = step.get_compact();
        Ok(placement)
    }

    pub(crate) fn validate_bar_placement(&self) -> Result<()> {
        self.bar_placement().map(|_| ())
    }
}
