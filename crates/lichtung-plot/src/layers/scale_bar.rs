//! An x-axis difference belongs to the declaration. Only its projected span
//! depends on the receiving panel, display target and current layout.
use super::{GuideGeometry, GuideSpec};
use crate::{
    coordinates::{AxisBound, AxisValue, DataAreaCorner},
    elements::ViewTarget,
    units::{IntoUnit, Unit, UnitFormat},
    Error, Result, Text,
};

/// Placement and optional explicit unit for a horizontal scale bar.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleBarOptions {
    anchor: DataAreaCorner,
    unit: Option<Unit>,
    target: Option<ViewTarget>,
}

impl Default for ScaleBarOptions {
    fn default() -> Self {
        Self {
            anchor: DataAreaCorner::BottomLeft,
            unit: None,
            target: None,
        }
    }
}

impl ScaleBarOptions {
    /// Interpret a bare length in this unit, independently of axis edits.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.unit = Some(unit.into_unit()?);
        Ok(self)
    }

    /// Choose the corner from which the bar extends into the panel.
    #[must_use]
    pub const fn anchor(mut self, anchor: DataAreaCorner) -> Self {
        self.anchor = anchor;
        self
    }

    /// Select a particular facet.
    #[must_use]
    pub fn facet(self, cell: impl Into<crate::layout::FacetCell>) -> Self {
        self.target(ViewTarget::Facet(cell.into()))
    }

    /// Select receiving panels using the ordinary guide addressing rules.
    #[must_use]
    pub fn target(mut self, target: impl Into<ViewTarget>) -> Self {
        self.target = Some(target.into());
        self
    }
}

impl GuideSpec {
    /// Declare a positive x difference. A bare length binds when attached to
    /// an axis with a fixed target or unique source. A Quantity is independent
    /// of that reference and cannot also specify an options unit.
    pub(crate) fn scale_bar(
        length: impl Into<AxisBound>,
        options: ScaleBarOptions,
    ) -> Result<Self> {
        let AxisBound(AxisValue::Numeric(length), unit) = length.into() else {
            return Err(Error::Data(
                "scale_bar requires a numeric x difference".into(),
            ));
        };
        if !length.is_finite() || length <= 0. {
            return Err(Error::Data(
                "scale_bar length must be finite and positive".into(),
            ));
        }
        if unit.is_some() && options.unit.is_some() {
            return Err(Error::Data(
                "scale_bar: supply either a Quantity or unit, not both".into(),
            ));
        }
        let mut guide = Self::new(GuideGeometry::ScaleBar {
            length,
            anchor: options.anchor,
        });
        guide.scale_bar_unit = unit.or(options.unit);
        guide.target = options.target;
        Ok(guide)
    }

    /// Original reference captured for the length, including a fixed target
    /// active at declaration. None for unbound values and other guide kinds.
    #[must_use]
    pub fn get_scale_bar_unit(&self) -> Option<&Unit> {
        self.scale_bar_unit.as_ref()
    }

    pub(crate) fn is_scale_bar(&self) -> bool {
        matches!(self.geometry, GuideGeometry::ScaleBar { .. })
    }

    pub(crate) fn scale_bar_delta(&self, axis: &Unit) -> Result<f64> {
        let GuideGeometry::ScaleBar { length, .. } = self.geometry else {
            unreachable!()
        };
        let reference = self.scale_bar_unit.as_ref().ok_or_else(|| {
            Error::Data("scale_bar: unresolved x difference; give a Quantity or set x_unit".into())
        })?;
        let conversion = reference
            .difference()?
            .converter_to(&axis.difference()?)
            .map_err(|error| error.with_prefix("scale_bar x difference"))?;
        if !conversion.is_affine() {
            return Err(Error::Data(
                "scale_bar: x units do not admit a constant additive difference".into(),
            ));
        }
        conversion.convert(length)
    }

    pub(crate) fn scale_bar_label(&self) -> Result<Text> {
        let GuideGeometry::ScaleBar { length, .. } = self.geometry else {
            unreachable!()
        };
        let unit = self.scale_bar_unit.as_ref().ok_or_else(|| {
            Error::Data(
                "scale_bar requires a measured x axis; declare x_unit or supply a measured column"
                    .into(),
            )
        })?;
        let symbol = unit.difference()?.format(UnitFormat::Unicode)?;
        Ok(Text::new(format!("{length} {symbol}")))
    }
}
