//! A directed pair of scientific positions. Only the endpoints are data;
//! the construction between their projections is in final page CSS pixels.
use super::{Element, ElementEdit, ElementKind};
use crate::coordinates::{DataPosition, IntoDataPosition};
use crate::{Error, Result, Text};

/// Shape drawn between the two projected anchors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BracketShape {
    /// Two curved arms meeting in a central cusp.
    #[default]
    Curly,
    /// Two perpendicular ends and a straight crosspiece.
    Square,
}

/// Side of the directed chord, as viewed on the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BracketSide {
    /// Above a left-to-right chord.
    #[default]
    Left,
    /// Below a left-to-right chord.
    Right,
}

/// Original scientific declaration, before projection or application of defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct BracketSpec {
    /// Ordered source pair, or `None` to read [`super::Layer::endpoints`].
    pub endpoints: Option<[DataPosition; 2]>,
    /// Arm shape.
    pub shape: BracketShape,
    /// Directed page side.
    pub side: BracketSide,
    /// Explicit normal depth (default 15 CSS px).
    pub bracket_depth_px: Option<f64>,
    /// Explicit signed normal displacement (default 0 CSS px).
    pub bracket_offset_px: Option<f64>,
    pub(crate) text: Text,
}

impl Default for BracketSpec {
    fn default() -> Self {
        Self {
            endpoints: None,
            shape: BracketShape::default(),
            side: BracketSide::default(),
            bracket_depth_px: None,
            bracket_offset_px: None,
            text: Text::UNSET,
        }
    }
}

impl BracketSpec {
    /// Explicit label, absent when the layer supplies labels or the bracket is unlabelled.
    #[must_use]
    pub fn get_text(&self) -> Option<&Text> {
        self.text.provided()
    }
}

impl Element {
    /// Bracket two typed scientific positions without performing a comparison.
    pub fn bracket(start: impl IntoDataPosition, end: impl IntoDataPosition) -> Result<Self> {
        let start = start
            .into_data_position()
            .map_err(|e| e.with_prefix("bracket start"))?;
        let end = end
            .into_data_position()
            .map_err(|e| e.with_prefix("bracket end"))?;
        Ok(Self::new(ElementKind::Bracket {
            spec: Box::new(BracketSpec {
                endpoints: Some([start, end]),
                ..BracketSpec::default()
            }),
        }))
    }

    /// One bracket for each retained pair in [`super::Layer::endpoints`].
    #[must_use]
    pub fn bracket_template() -> Self {
        Self::new(ElementKind::Bracket {
            spec: Box::default(),
        })
    }

    /// Borrow the declaration with both original endpoints in source order.
    #[must_use]
    pub fn get_bracket(&self) -> Option<&BracketSpec> {
        match &self.kind {
            ElementKind::Bracket { spec } => Some(spec),
            _ => None,
        }
    }

    fn bracket_mut(&mut self) -> Result<&mut BracketSpec> {
        match &mut self.kind {
            ElementKind::Bracket { spec } => Ok(spec),
            _ => Err(Error::Data(
                "expected an Element::bracket declaration".into(),
            )),
        }
    }

    /// Set one literal or structured label. Without this request a bound
    /// template reads the owning layer's optional text column.
    pub fn bracket_text(mut self, text: impl Into<Text>) -> Result<Self> {
        self.bracket_mut()?.text.replace_from(text.into())?;
        Ok(self)
    }

    /// Choose square or curly arms.
    pub fn bracket_shape(mut self, shape: BracketShape) -> Result<Self> {
        self.bracket_mut()?.shape = shape;
        Ok(self)
    }

    /// Change the side without reversing the endpoints.
    pub fn bracket_side(mut self, side: BracketSide) -> Result<Self> {
        self.bracket_mut()?.side = side;
        Ok(self)
    }

    /// Explicit normal depth, absent before a request or after clearing it.
    #[must_use]
    pub fn get_bracket_depth_px(&self) -> Option<f64> {
        self.get_bracket()?.bracket_depth_px
    }

    /// Explicit signed normal displacement.
    #[must_use]
    pub fn get_bracket_offset_px(&self) -> Option<f64> {
        self.get_bracket()?.bracket_offset_px
    }

    fn dimension_error(&self, error: Error) -> Error {
        if let Some(name) = self.get_name() {
            error.with_prefix(&format!("native bracket {name:?}"))
        } else {
            error
        }
    }

    /// Set the positive perpendicular depth, independent of stroke thickness.
    pub fn bracket_depth_px(mut self, depth: f64) -> Result<Self> {
        ElementEdit::bracket_depth_px(depth).map_err(|e| self.dimension_error(e))?;
        self.bracket_mut()?.bracket_depth_px = Some(depth);
        Ok(self)
    }

    /// Set the signed displacement along the selected normal in CSS pixels.
    pub fn bracket_offset_px(mut self, offset: f64) -> Result<Self> {
        ElementEdit::bracket_offset_px(offset).map_err(|e| self.dimension_error(e))?;
        self.bracket_mut()?.bracket_offset_px = Some(offset);
        Ok(self)
    }

    pub(crate) fn apply_bracket_record(&mut self, rec: &super::model::LocalEditRecord) {
        if let ElementKind::Bracket { spec } = &mut self.kind {
            spec.bracket_depth_px = rec.bracket_depth_px.or(spec.bracket_depth_px);
            spec.bracket_offset_px = rec.bracket_offset_px.or(spec.bracket_offset_px);
        }
    }
}
