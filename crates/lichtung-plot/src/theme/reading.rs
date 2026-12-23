//! Reading sizes resolve into existing theme components before layout.
use super::{StrokeTheme, Theme};
use crate::Result;

/// Select a reading distance independently of palette and output dimensions.
/// Apply before fine-grained size overrides. Recipes preserve the source of automatic sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingContext {
    /// Compact text for a figure laid out directly at its printed dimensions.
    Paper,
    /// Desktop reading, including notebooks.
    Screen,
    /// Projected slides.
    Presentation,
    /// Large-format display viewed from a distance.
    Poster,
}

impl ReadingContext {
    // Nominal scale relative to desktop tick text. Absolute assignments ensure
    // switching contexts or reapplying one never compounds previous scaling.
    pub(crate) fn sizes(self) -> Sizes {
        match self {
            Self::Paper => Sizes {
                tick: 8.5,
                small: 7.5,
                heading: 9.25,
                axis: 9.,
                tag: 32. / 3.,
                pen: 0.75,
                radius: 2,
                tick_length: 3,
            },
            Self::Screen => Sizes {
                tick: 16.,
                small: 14.,
                heading: 20.,
                axis: 17.,
                tag: 20.,
                pen: 1.,
                radius: 3,
                tick_length: 5,
            },
            Self::Presentation => Sizes {
                tick: 24.,
                small: 22.,
                heading: 32.,
                axis: 26.,
                tag: 30.,
                pen: 1.6,
                radius: 5,
                tick_length: 8,
            },
            Self::Poster => Sizes {
                tick: 36.,
                small: 32.,
                heading: 48.,
                axis: 40.,
                tag: 46.,
                pen: 2.4,
                radius: 8,
                tick_length: 12,
            },
        }
    }
}

pub(crate) struct Sizes {
    pub tick: f64,
    pub small: f64,
    pub heading: f64,
    pub axis: f64,
    pub tag: f64,
    pub pen: f32,
    pub radius: u32,
    pub tick_length: u32,
}

impl Theme {
    /// Replace reading sizes without changing the palette, typefaces, weights,
    /// line patterns, visible frame sides or optional marks. Relative spacing
    /// follows its owning text role; explicit pixel spacing stays fixed.
    pub fn for_reading(&self, context: ReadingContext) -> Result<Self> {
        let mut theme = self.clone();
        theme.reading = Some(context);
        theme.apply_sizes(&context.sizes())?;
        Ok(theme)
    }

    pub(super) fn apply_sizes(&mut self, sizes: &Sizes) -> Result<()> {
        let t = &mut self.typography;
        for role in [
            &mut t.root.title,
            &mut t.composition.composition_header,
            &mut t.composition.text_panel_title,
        ] {
            role.font_size = sizes.heading;
        }
        for role in [&mut t.axes.axis_title, &mut t.composition.body] {
            role.font_size = sizes.axis;
        }
        for role in [
            &mut t.root.subtitle,
            &mut t.axes.tick_label,
            &mut t.guides.legend_title,
            &mut t.composition.facet_header,
            &mut t.annotations.significance_label,
        ] {
            role.font_size = sizes.tick;
        }
        t.annotations.panel_tag.font_size = sizes.tag;
        for role in [
            &mut t.root.caption,
            &mut t.guides.legend_label,
            &mut t.annotations.estimate_detail,
            &mut t.annotations.waterfall_total,
            &mut t.annotations.point_layer_label,
            &mut t.annotations.panel_text,
            &mut t.annotations.contrast.light,
            &mut t.annotations.contrast.dark,
        ] {
            role.font_size = sizes.small;
        }
        let pen = sizes.pen;
        let set_width = |style: &mut StrokeTheme, width| -> Result<()> {
            *style = style.clone().width(width)?;
            Ok(())
        };
        for frame in [&mut self.axes.frame, &mut self.axes.cell_frame]
            .into_iter()
            .flatten()
        {
            set_width(&mut frame.stroke, pen)?;
        }
        if let Some(ticks) = &mut self.axes.ticks {
            set_width(&mut ticks.stroke, pen)?;
            ticks.length = sizes.tick_length;
        }
        if let Some(grid) = &mut self.axes.grid {
            set_width(grid, pen * 0.6)?;
        }
        self.marks.apply_sizes(sizes, self.preset, self.reading)?;
        self.annotations.apply_sizes(sizes)?;
        self.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_preserves_encoding_and_sets_absolute_dimensions() -> Result<()> {
        use ReadingContext::{Paper, Poster, Presentation, Screen};
        let base = Theme::publication();
        let mut previous = 0.0;
        for context in [Paper, Screen, Presentation, Poster] {
            let sized = base.for_reading(context)?;
            assert_eq!(sized, sized.for_reading(context)?);
            assert_eq!(sized.color_scales(), base.color_scales());
            assert_eq!(sized, base.for_reading(Poster)?.for_reading(context)?);
            let reference = sized
                .marks()
                .get_strokes()
                .get_references()
                .get_estimate_reference();
            assert_eq!(reference.get_color(), crate::Color::rgb(128, 128, 128));
            assert_eq!(
                reference.get_pattern(),
                crate::style::LinePattern::MediumDash
            );
            let expected = match context {
                Paper => 0.75,
                Screen => 1.0,
                Presentation => 1.6,
                Poster => 2.4,
            };
            assert!((reference.get_width() - expected).abs() < 1e-6);
            let points = sized.marks().get_points();
            let dot = points.get_radii().get_scatter().saturating_sub(1).max(2);
            assert_eq!(points.get_radii().get_matrix(), dot);
            assert_eq!(points.get_radii().get_box_flier(), dot);
            assert_eq!(points.get_raw_overlay().get_radius(), dot);
            assert_eq!(points.get_mandatory_strip().get_radius(), dot);
            let tick = sized
                .typography()
                .get_axes()
                .get_tick_label()
                .get_font_size();
            assert!(tick > previous);
            previous = tick;
            let bodies = sized.marks().get_fills().get_bodies();
            for body in [
                bodies.get_bar_body(),
                bodies.get_histogram_bin(),
                bodies.get_waterfall_bar(),
            ] {
                assert!(body.get_outline().is_none());
            }
        }
        Ok(())
    }
}
