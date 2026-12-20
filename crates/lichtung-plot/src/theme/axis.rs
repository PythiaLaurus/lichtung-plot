//! Complete axis chrome and exact role-local spacing construction.

use crate::layout::kernel::{FeedbackRound, SpatialRounding};
use crate::{Error, Result};

use super::spacing::ExactLength;
use super::{LocalMetric, RelativeSpacing, StrokeTheme};

pub(crate) fn stroke_style(stroke: &StrokeTheme) -> Result<crate::render::backend::LineStyle> {
    stroke.validate()?;
    let width = crate::layout::kernel::LayoutScalar::from_css_pixels(
        f64::from(stroke.get_width()),
        SpatialRounding::NearestEven,
    )?;
    if width.quanta() == 0 {
        return Err(Error::Render("axis stroke collapses in CSS quanta".into()));
    }
    Ok(stroke.backend_style())
}

/// Nonempty set of physical coordinate-frame sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameSides {
    bits: u8,
}

macro_rules! side_field {
    ($field:ident, $get:ident, $bit:literal) => {
        #[doc = concat!("Inspect whether the physical `", stringify!($field), "` side is present.")]
        pub fn $get(&self) -> bool {
            self.bits & $bit != 0
        }
        #[doc = concat!("Replace only the `", stringify!($field), "` side; at least one side must remain.")]
        pub fn $field(mut self, value: bool) -> Result<Self> {
            self.bits = if value {
                self.bits | $bit
            } else {
                self.bits & !$bit
            };
            self.validate()?;
            Ok(self)
        }
    };
}

impl FrameSides {
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "the complete constructor explicitly names the four independent frame sides"
    )]
    /// Construct a present frame's physical side set; at least one must be true.
    pub fn new(top: bool, right: bool, bottom: bool, left: bool) -> Result<Self> {
        let value = Self {
            bits: u8::from(top)
                | (u8::from(right) << 1)
                | (u8::from(bottom) << 2)
                | (u8::from(left) << 3),
        };
        value.validate()?;
        Ok(value)
    }

    fn validate(&self) -> Result<()> {
        if self.bits != 0 && self.bits & !15 == 0 {
            Ok(())
        } else {
            Err(Error::Data(
                "a present frame requires at least one side".into(),
            ))
        }
    }

    side_field!(top, get_top, 1);
    side_field!(right, get_right, 2);
    side_field!(bottom, get_bottom, 4);
    side_field!(left, get_left, 8);

    /// Existing standard drawing order: bottom, right, top, left.
    pub(crate) fn drawing_order(&self) -> [bool; 4] {
        [
            self.get_bottom(),
            self.get_right(),
            self.get_top(),
            self.get_left(),
        ]
    }
}

/// Complete frame sides and independent stroke appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameTheme {
    pub(crate) sides: FrameSides,
    pub(crate) stroke: StrokeTheme,
}

impl FrameTheme {
    /// Construct a nonempty side set and complete stroke.
    pub fn new(sides: FrameSides, stroke: StrokeTheme) -> Result<Self> {
        let value = Self { sides, stroke };
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        self.sides.validate()?;
        self.stroke.validate()
    }
    /// Borrow the physical side set.
    pub fn get_sides(&self) -> &FrameSides {
        &self.sides
    }
    /// Borrow the complete frame stroke.
    pub fn get_stroke(&self) -> &StrokeTheme {
        &self.stroke
    }
    /// Replace only the nonempty physical side set.
    pub fn sides(self, sides: FrameSides) -> Result<Self> {
        Self::new(sides, self.stroke)
    }
    /// Replace only the complete frame stroke.
    pub fn stroke(self, stroke: StrokeTheme) -> Result<Self> {
        Self::new(self.sides, stroke)
    }
}

/// Direction a standard axis tick extends relative to its axis spine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TickDirection {
    /// Extend outward from the plot area, toward the axis labels (default).
    #[default]
    Outward,
    /// Extend inward into the plot area, opposite the axis labels.
    Inward,
    /// Split the total tick length evenly between inward and outward sides.
    Both,
}

impl TickDirection {
    /// Split `total` length into `(outward, inward)` extents where `outward + inward == total`.
    #[must_use]
    pub(crate) fn split(self, total: f64) -> (f64, f64) {
        match self {
            Self::Outward => (total, 0.0),
            Self::Inward => (0.0, total),
            Self::Both => {
                let half = total / 2.0;
                (half, half)
            }
        }
    }
}

/// Complete tick stroke, positive integral CSS length, and independent X/Y major/minor directions.
#[derive(Clone, Debug, PartialEq)]
pub struct TickTheme {
    pub(crate) stroke: StrokeTheme,
    pub(crate) length: u32,
    pub(crate) x_major_direction: TickDirection,
    pub(crate) x_minor_direction: TickDirection,
    pub(crate) y_major_direction: TickDirection,
    pub(crate) y_minor_direction: TickDirection,
}

impl TickTheme {
    /// Construct the tick stroke and positive CSS length with outward X/Y major and minor ticks.
    pub fn new(stroke: StrokeTheme, length: u32) -> Result<Self> {
        Self::from_parts(
            stroke,
            length,
            TickDirection::Outward,
            TickDirection::Outward,
            TickDirection::Outward,
            TickDirection::Outward,
        )
    }

    pub(crate) fn from_parts(
        stroke: StrokeTheme,
        length: u32,
        x_major_direction: TickDirection,
        x_minor_direction: TickDirection,
        y_major_direction: TickDirection,
        y_minor_direction: TickDirection,
    ) -> Result<Self> {
        let value = Self {
            stroke,
            length,
            x_major_direction,
            x_minor_direction,
            y_major_direction,
            y_minor_direction,
        };
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        self.stroke.validate()?;
        if self.length == 0 {
            return Err(Error::Data(
                "tick length must be positive CSS pixels".into(),
            ));
        }
        Ok(())
    }
    /// Borrow the complete tick stroke.
    pub fn get_stroke(&self) -> &StrokeTheme {
        &self.stroke
    }
    /// Inspect the positive tick length in CSS pixels.
    pub fn get_length(&self) -> u32 {
        self.length
    }
    /// Inspect the X-axis major tick direction.
    pub fn get_x_major_direction(&self) -> TickDirection {
        self.x_major_direction
    }
    /// Inspect the X-axis minor tick direction.
    pub fn get_x_minor_direction(&self) -> TickDirection {
        self.x_minor_direction
    }
    /// Inspect the Y-axis major tick direction.
    pub fn get_y_major_direction(&self) -> TickDirection {
        self.y_major_direction
    }
    /// Inspect the Y-axis minor tick direction.
    pub fn get_y_minor_direction(&self) -> TickDirection {
        self.y_minor_direction
    }

    pub(crate) fn major_direction_for(&self, side: crate::layout::AxisSide) -> TickDirection {
        match side {
            crate::layout::AxisSide::Bottom => self.x_major_direction,
            crate::layout::AxisSide::Left => self.y_major_direction,
        }
    }

    pub(crate) fn minor_direction_for(&self, side: crate::layout::AxisSide) -> TickDirection {
        match side {
            crate::layout::AxisSide::Bottom => self.x_minor_direction,
            crate::layout::AxisSide::Left => self.y_minor_direction,
        }
    }

    pub(crate) fn minor_length(&self) -> f64 {
        (f64::from(self.length) * 0.6).max(2.)
    }

    /// Outward extent past the spine centerline for major ticks on `side`, clearing `frame_half`.
    pub(crate) fn major_outward(
        &self,
        side: crate::layout::AxisSide,
        frame_half: &ExactLength,
    ) -> Result<ExactLength> {
        let stroke_half = f64::from(self.stroke.get_width()) / 2.0;
        match self.major_direction_for(side) {
            TickDirection::Outward => frame_half
                .add_pixels(f64::from(self.length))?
                .add_pixels(stroke_half),
            TickDirection::Inward => Ok(frame_half.clone()),
            TickDirection::Both => {
                let tick_out =
                    ExactLength::pixels(f64::from(self.length) / 2.0)?.add_pixels(stroke_half)?;
                Ok(if tick_out.compare(frame_half).is_gt() {
                    tick_out
                } else {
                    frame_half.clone()
                })
            }
        }
    }

    /// Inward extent past the spine centerline for major ticks on `side`, clearing `frame_half`.
    pub(crate) fn major_inward(
        &self,
        side: crate::layout::AxisSide,
        frame_half: &ExactLength,
    ) -> Result<ExactLength> {
        let stroke_half = f64::from(self.stroke.get_width()) / 2.0;
        match self.major_direction_for(side) {
            TickDirection::Outward => Ok(frame_half.clone()),
            TickDirection::Inward => frame_half
                .add_pixels(f64::from(self.length))?
                .add_pixels(stroke_half),
            TickDirection::Both => {
                let tick_in =
                    ExactLength::pixels(f64::from(self.length) / 2.0)?.add_pixels(stroke_half)?;
                Ok(if tick_in.compare(frame_half).is_gt() {
                    tick_in
                } else {
                    frame_half.clone()
                })
            }
        }
    }

    /// Outward extent past the spine centerline for minor ticks on `side`, clearing `frame_half`.
    pub(crate) fn minor_outward(
        &self,
        side: crate::layout::AxisSide,
        frame_half: &ExactLength,
    ) -> Result<ExactLength> {
        let stroke_half = f64::from(self.stroke.get_width()) / 2.0;
        match self.minor_direction_for(side) {
            TickDirection::Outward => {
                let tick_out = ExactLength::pixels(self.minor_length())?.add_pixels(stroke_half)?;
                Ok(if tick_out.compare(frame_half).is_gt() {
                    tick_out
                } else {
                    frame_half.clone()
                })
            }
            TickDirection::Inward => Ok(frame_half.clone()),
            TickDirection::Both => {
                let tick_out =
                    ExactLength::pixels(self.minor_length() / 2.0)?.add_pixels(stroke_half)?;
                Ok(if tick_out.compare(frame_half).is_gt() {
                    tick_out
                } else {
                    frame_half.clone()
                })
            }
        }
    }

    /// Replace only the complete tick stroke.
    pub fn stroke(self, stroke: StrokeTheme) -> Result<Self> {
        Self::from_parts(
            stroke,
            self.length,
            self.x_major_direction,
            self.x_minor_direction,
            self.y_major_direction,
            self.y_minor_direction,
        )
    }
    /// Replace only the positive CSS tick length.
    pub fn length(self, length: u32) -> Result<Self> {
        Self::from_parts(
            self.stroke,
            length,
            self.x_major_direction,
            self.x_minor_direction,
            self.y_major_direction,
            self.y_minor_direction,
        )
    }
    /// Replace only the X-axis major tick direction.
    pub fn x_major_direction(self, x_major_direction: TickDirection) -> Result<Self> {
        Self::from_parts(
            self.stroke,
            self.length,
            x_major_direction,
            self.x_minor_direction,
            self.y_major_direction,
            self.y_minor_direction,
        )
    }
    /// Replace only the X-axis minor tick direction.
    pub fn x_minor_direction(self, x_minor_direction: TickDirection) -> Result<Self> {
        Self::from_parts(
            self.stroke,
            self.length,
            self.x_major_direction,
            x_minor_direction,
            self.y_major_direction,
            self.y_minor_direction,
        )
    }
    /// Replace only the Y-axis major tick direction.
    pub fn y_major_direction(self, y_major_direction: TickDirection) -> Result<Self> {
        Self::from_parts(
            self.stroke,
            self.length,
            self.x_major_direction,
            self.x_minor_direction,
            y_major_direction,
            self.y_minor_direction,
        )
    }
    /// Replace only the Y-axis minor tick direction.
    pub fn y_minor_direction(self, y_minor_direction: TickDirection) -> Result<Self> {
        Self::from_parts(
            self.stroke,
            self.length,
            self.x_major_direction,
            self.x_minor_direction,
            self.y_major_direction,
            y_minor_direction,
        )
    }
}

macro_rules! axis_spacing {
    ($($field:ident => $get:ident : $metric:literal),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        /// Exact independent axis gaps, resolved from tick-label or axis-title em.
        pub struct AxisSpacing { $(pub(crate) $field: RelativeSpacing),+ }

        impl AxisSpacing {
            /// Construct all six nonnegative local spacing relationships.
            pub fn new($($field: RelativeSpacing),+) -> Result<Self> { Ok(Self { $($field),+ }) }
            $(
                #[doc = concat!("Borrow the exact `", stringify!($field), "` relationship.")]
                pub fn $get(&self) -> &RelativeSpacing { &self.$field }
                #[doc = concat!("Replace only the `", stringify!($field), "` relationship.")]
                pub fn $field(mut self, value: RelativeSpacing) -> Result<Self> {
                    self.$field = value;
                    self.revalidated()
                }
            )+
            fn revalidated(self) -> Result<Self> { Self::new($(self.$field),+) }
            pub(crate) fn relationships(&self) -> [&RelativeSpacing; 6] { [$(&self.$field),+] }
            pub(crate) fn lengths(&self, tick: f64, title: f64) -> Result<AxisLengths> {
                let metrics = [LocalMetric::css_pixels(tick)?, LocalMetric::css_pixels(title)?];
                Ok(AxisLengths { $($field: self.$get().product(metrics[$metric])),+ })
            }
        }

        /// Post-selection exact products; never a second stored appearance value.
        #[derive(Debug)]
        pub(crate) struct AxisLengths { $(pub(crate) $field: ExactLength),+ }
    };
}

axis_spacing! {
    x_tick_label_gap => get_x_tick_label_gap: 0,
    y_tick_label_gap => get_y_tick_label_gap: 0,
    x_title_tick_label_gap => get_x_title_tick_label_gap: 1,
    x_title_without_tick_labels_gap => get_x_title_without_tick_labels_gap: 1,
    y_title_tick_label_gap => get_y_title_tick_label_gap: 1,
    y_title_edge_padding => get_y_title_edge_padding: 1,
}

/// Complete coordinate/cell frame, tick, grid and local spacing appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct AxisTheme {
    pub(crate) frame: Option<FrameTheme>,
    pub(crate) cell_frame: Option<FrameTheme>,
    pub(crate) ticks: Option<TickTheme>,
    pub(crate) grid: Option<StrokeTheme>,
    pub(crate) spacing: AxisSpacing,
}

/// Borrowed chrome selected for a coordinate-axis consumer, not another theme.
pub(crate) struct AxisChrome<'a> {
    pub(crate) frame: Option<&'a FrameTheme>,
    pub(crate) grid: Option<&'a StrokeTheme>,
    ticks: Option<&'a TickTheme>,
}

impl AxisChrome<'_> {
    fn frame_half(&self, side: crate::layout::AxisSide) -> Result<ExactLength> {
        let frame = self.frame.filter(|frame| match side {
            crate::layout::AxisSide::Bottom => frame.get_sides().get_bottom(),
            crate::layout::AxisSide::Left => frame.get_sides().get_left(),
        });
        ExactLength::pixels(
            frame.map_or(0.0, |frame| f64::from(frame.get_stroke().get_width()) / 2.0),
        )
    }

    pub(crate) fn outward(
        &self,
        side: crate::layout::AxisSide,
        present_ticks: bool,
    ) -> Result<ExactLength> {
        let frame_half = self.frame_half(side)?;
        let Some(ticks) = self.ticks.filter(|_| present_ticks) else {
            return Ok(frame_half);
        };
        ticks.major_outward(side, &frame_half)
    }

    pub(crate) fn inward(
        &self,
        side: crate::layout::AxisSide,
        present_ticks: bool,
    ) -> Result<ExactLength> {
        let frame_half = self.frame_half(side)?;
        let Some(ticks) = self.ticks.filter(|_| present_ticks) else {
            return Ok(frame_half);
        };
        ticks.major_inward(side, &frame_half)
    }
}

impl AxisTheme {
    /// Construct complete axis chrome, using None for absent frame/ticks/grid.
    pub fn new(
        frame: Option<FrameTheme>,
        cell_frame: Option<FrameTheme>,
        ticks: Option<TickTheme>,
        grid: Option<StrokeTheme>,
        spacing: AxisSpacing,
    ) -> Result<Self> {
        let value = Self {
            frame,
            cell_frame,
            ticks,
            grid,
            spacing,
        };
        value.validate()?;
        Ok(value)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(value) = self.get_frame() {
            value.validate()?;
        }
        if let Some(value) = self.get_cell_frame() {
            value.validate()?;
        }
        if let Some(value) = self.get_ticks() {
            value.validate()?;
        }
        if let Some(value) = self.get_grid() {
            value.validate()?;
        }
        Ok(())
    }
    /// Borrow the optional ordinary coordinate frame.
    pub fn get_frame(&self) -> Option<&FrameTheme> {
        self.frame.as_ref()
    }
    /// Borrow the independent optional variable-grid cell frame.
    pub fn get_cell_frame(&self) -> Option<&FrameTheme> {
        self.cell_frame.as_ref()
    }
    /// Borrow the optional tick appearance.
    pub fn get_ticks(&self) -> Option<&TickTheme> {
        self.ticks.as_ref()
    }
    /// Borrow the optional grid stroke.
    pub fn get_grid(&self) -> Option<&StrokeTheme> {
        self.grid.as_ref()
    }
    /// Borrow all independent exact axis relationships.
    pub fn get_spacing(&self) -> &AxisSpacing {
        &self.spacing
    }
    pub(crate) fn coordinate_chrome(&self) -> AxisChrome<'_> {
        AxisChrome {
            frame: self.get_frame(),
            grid: self.get_grid(),
            ticks: self.get_ticks(),
        }
    }
    /// Cell outlines belong to the native grid; common cell axes paint only ticks
    /// and text. Natural sizing and Matrix planning share this same selection.
    pub(crate) fn cell_axis_chrome(&self) -> AxisChrome<'_> {
        AxisChrome {
            frame: None,
            grid: None,
            ticks: self.get_ticks(),
        }
    }
    /// Replace only the optional coordinate frame.
    pub fn frame(self, frame: Option<FrameTheme>) -> Result<Self> {
        Self::new(frame, self.cell_frame, self.ticks, self.grid, self.spacing)
    }
    /// Replace only the optional variable-grid cell frame.
    pub fn cell_frame(self, cell_frame: Option<FrameTheme>) -> Result<Self> {
        Self::new(self.frame, cell_frame, self.ticks, self.grid, self.spacing)
    }
    /// Replace only the optional tick appearance.
    pub fn ticks(self, ticks: Option<TickTheme>) -> Result<Self> {
        Self::new(self.frame, self.cell_frame, ticks, self.grid, self.spacing)
    }
    /// Replace only the optional grid stroke.
    pub fn grid(self, grid: Option<StrokeTheme>) -> Result<Self> {
        Self::new(self.frame, self.cell_frame, self.ticks, grid, self.spacing)
    }
    /// Replace only the complete local axis relationships.
    pub fn spacing(self, spacing: AxisSpacing) -> Result<Self> {
        Self::new(self.frame, self.cell_frame, self.ticks, self.grid, spacing)
    }

    pub(crate) fn same_validated(&self, other: &Self) -> Result<bool> {
        self.validate()?;
        other.validate()?;

        if self.frame != other.frame
            || self.cell_frame != other.cell_frame
            || self.ticks != other.ticks
            || self.grid != other.grid
        {
            return Ok(false);
        }
        for (left, right) in self
            .get_spacing()
            .relationships()
            .into_iter()
            .zip(other.get_spacing().relationships())
        {
            if !left.same(right) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn observe_feedback(&self, round: &mut FeedbackRound) -> Result<()> {
        for stroke in [
            self.get_frame().map(FrameTheme::get_stroke),
            self.get_cell_frame().map(FrameTheme::get_stroke),
            self.get_ticks().map(TickTheme::get_stroke),
            self.get_grid(),
        ] {
            round.observe_count(usize::from(stroke.is_some()))?;
            if let Some(stroke) = stroke {
                round.observe_number(f64::from(stroke.get_width()))?;
                let pat_tag = match stroke.get_pattern() {
                    crate::style::LinePattern::Solid => 0_usize,
                    crate::style::LinePattern::ShortDash => 1,
                    crate::style::LinePattern::MediumDash => 2,
                    crate::style::LinePattern::Dashed => 3,
                    crate::style::LinePattern::Dashes(_) => 4,
                };
                round.observe_count(pat_tag)?;
                if let Some(dp) = stroke.get_pattern().dash_pattern() {
                    round.observe_count(dp.lengths().len())?;
                    for &len in dp.lengths() {
                        round.observe_number(len)?;
                    }
                    round.observe_number(dp.offset())?;
                }
                for channel in [
                    stroke.get_color().red(),
                    stroke.get_color().green(),
                    stroke.get_color().blue(),
                ] {
                    round.observe_count(usize::from(channel))?;
                }
                round.observe_number(stroke.get_color().get_alpha())?;
            }
        }
        for frame in [self.get_frame(), self.get_cell_frame()]
            .into_iter()
            .flatten()
        {
            for side in frame.get_sides().drawing_order() {
                round.observe_count(usize::from(side))?;
            }
        }
        if let Some(ticks) = self.get_ticks() {
            round.observe_count(ticks.get_length() as usize)?;
            round.observe_count(ticks.get_x_major_direction() as usize)?;
            round.observe_count(ticks.get_x_minor_direction() as usize)?;
            round.observe_count(ticks.get_y_major_direction() as usize)?;
            round.observe_count(ticks.get_y_minor_direction() as usize)?;
        }
        for spacing in self.get_spacing().relationships() {
            spacing.observe_feedback(round)?;
        }
        Ok(())
    }
}

impl AxisLengths {
    pub(crate) fn before(value: &ExactLength, anchor: f64) -> Result<f64> {
        Self::pixels(value.before(anchor)?)
    }
    pub(crate) fn after(value: &ExactLength, anchor: f64) -> Result<f64> {
        value.after_pixels(anchor)
    }
    pub(crate) fn hard(value: &ExactLength) -> Result<f64> {
        Self::pixels(value.round(SpatialRounding::Ceil)?)
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the checked quanta bound guarantees exact integer conversion"
    )]
    fn pixels(value: crate::layout::kernel::LayoutScalar) -> Result<f64> {
        if value.quanta().unsigned_abs() > (1_u64 << 53) {
            return Err(Error::Render(
                "axis length cannot retain exact CSS quanta".into(),
            ));
        }
        Ok(value.quanta() as f64 / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{style::LinePattern, Color};

    fn stroke(width: f32) -> StrokeTheme {
        StrokeTheme::new(Color::rgb(0, 0, 0), width, LinePattern::Solid).unwrap()
    }

    #[test]
    fn tick_direction_defaults_split_and_outward_inward_reserves() {
        use crate::layout::AxisSide;

        let base = TickTheme::new(stroke(0.8), 5).unwrap();
        assert_eq!(base.get_x_major_direction(), TickDirection::Outward);
        assert_eq!(base.get_x_minor_direction(), TickDirection::Outward);
        assert_eq!(base.get_y_major_direction(), TickDirection::Outward);
        assert_eq!(base.get_y_minor_direction(), TickDirection::Outward);
        assert_eq!(TickDirection::Outward.split(5.0), (5.0, 0.0));
        assert_eq!(TickDirection::Inward.split(5.0), (0.0, 5.0));
        assert_eq!(TickDirection::Both.split(5.0), (2.5, 2.5));

        let mixed = base
            .clone()
            .x_major_direction(TickDirection::Inward)
            .unwrap()
            .x_minor_direction(TickDirection::Both)
            .unwrap()
            .y_major_direction(TickDirection::Both)
            .unwrap()
            .y_minor_direction(TickDirection::Inward)
            .unwrap();
        assert_eq!(mixed.get_x_major_direction(), TickDirection::Inward);
        assert_eq!(mixed.get_x_minor_direction(), TickDirection::Both);
        assert_eq!(mixed.get_y_major_direction(), TickDirection::Both);
        assert_eq!(mixed.get_y_minor_direction(), TickDirection::Inward);
        // Editing stroke or length preserves all four configured directions.
        let edited = mixed
            .clone()
            .length(6)
            .unwrap()
            .stroke(stroke(1.2))
            .unwrap();
        assert_eq!(edited.get_length(), 6);
        assert_eq!(edited.get_x_major_direction(), TickDirection::Inward);
        assert_eq!(edited.get_x_minor_direction(), TickDirection::Both);
        assert_eq!(edited.get_y_major_direction(), TickDirection::Both);
        assert_eq!(edited.get_y_minor_direction(), TickDirection::Inward);

        let frame = ExactLength::pixels(0.4).unwrap();
        assert_eq!(
            AxisLengths::hard(&base.major_outward(AxisSide::Bottom, &frame).unwrap()).unwrap(),
            5.800_781_25
        );
        assert_eq!(
            AxisLengths::hard(&base.major_inward(AxisSide::Bottom, &frame).unwrap()).unwrap(),
            0.400_390_625
        );
        // X is Inward (outward=frame, inward=frame+5+0.4), Y is Both (2.9 on both sides).
        assert_eq!(
            AxisLengths::hard(&mixed.major_outward(AxisSide::Bottom, &frame).unwrap()).unwrap(),
            0.400_390_625
        );
        assert_eq!(
            AxisLengths::hard(&mixed.major_inward(AxisSide::Bottom, &frame).unwrap()).unwrap(),
            5.800_781_25
        );
        assert_eq!(
            AxisLengths::hard(&mixed.major_outward(AxisSide::Left, &frame).unwrap()).unwrap(),
            2.900_390_625
        );
        assert_eq!(
            AxisLengths::hard(&mixed.major_inward(AxisSide::Left, &frame).unwrap()).unwrap(),
            2.900_390_625
        );
        // A frame thicker than half the tick length still governs outward clearance.
        let thick = ExactLength::pixels(4.0).unwrap();
        assert_eq!(
            AxisLengths::hard(&mixed.major_outward(AxisSide::Left, &thick).unwrap()).unwrap(),
            4.0
        );
    }

    #[test]
    fn tick_direction_recipe_round_trip_and_inheritance() {
        use crate::recipe::codec::{Codec, TryEncode};
        use crate::Theme;

        let default_theme = Theme::publication();
        let edited_ticks = default_theme
            .axes()
            .get_ticks()
            .unwrap()
            .clone()
            .x_major_direction(TickDirection::Inward)
            .unwrap()
            .x_minor_direction(TickDirection::Both)
            .unwrap()
            .y_major_direction(TickDirection::Both)
            .unwrap()
            .y_minor_direction(TickDirection::Inward)
            .unwrap();
        let custom = default_theme
            .customize()
            .axes(
                default_theme
                    .axes()
                    .clone()
                    .ticks(Some(edited_ticks.clone()))
                    .unwrap(),
            )
            .build()
            .unwrap();

        let encoded = custom.try_encode(None).unwrap();
        let doc: toml_edit::DocumentMut = format!("theme = {encoded}\n").parse().unwrap();
        let decoded = Theme::decode(&doc["theme"], None).unwrap();
        assert_eq!(decoded.axes().get_ticks(), Some(&edited_ticks));

        // Partial override inherits stroke/length/other directions from preset.
        let partial: toml_edit::DocumentMut =
            r#"theme = { preset = "publication", axes = { ticks = { x_major_direction = "both", y_minor_direction = "inward" } } }"#
                .parse()
                .unwrap();
        let inherited = Theme::decode(&partial["theme"], None).unwrap();
        let ticks = inherited.axes().get_ticks().unwrap();
        assert_eq!(ticks.get_x_major_direction(), TickDirection::Both);
        assert_eq!(ticks.get_x_minor_direction(), TickDirection::Outward);
        assert_eq!(ticks.get_y_major_direction(), TickDirection::Outward);
        assert_eq!(ticks.get_y_minor_direction(), TickDirection::Inward);
        assert_eq!(ticks.get_length(), 5);

        // Standalone tick table without direction fields defaults to outward.
        let legacy: toml_edit::DocumentMut =
            r##"ticks = { stroke = { color = "#000000", width = 1.0, pattern = "solid" }, length = 4 }"##
                .parse()
                .unwrap();
        let decoded_ticks = TickTheme::decode(&legacy["ticks"], None).unwrap();
        assert_eq!(
            decoded_ticks.get_x_major_direction(),
            TickDirection::Outward
        );
        assert_eq!(
            decoded_ticks.get_x_minor_direction(),
            TickDirection::Outward
        );
        assert_eq!(
            decoded_ticks.get_y_major_direction(),
            TickDirection::Outward
        );
        assert_eq!(
            decoded_ticks.get_y_minor_direction(),
            TickDirection::Outward
        );

        // Unknown directions and removed non-axis-specific keys are rejected.
        for bad in [
            r#"theme = { preset = "publication", axes = { ticks = { x_major_direction = "sideways" } } }"#,
            r#"theme = { preset = "publication", axes = { ticks = { major_direction = "inward" } } }"#,
        ] {
            let invalid: toml_edit::DocumentMut = bad.parse().unwrap();
            assert!(Theme::decode(&invalid["theme"], None).is_err());
        }
    }
}
