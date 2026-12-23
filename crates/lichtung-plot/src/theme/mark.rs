//! Complete validated mark roles, independent of axes and scientific presence.

use super::component::{sourced_component, validated_component};
use super::origin::{Preset, Source};
use super::{
    AccentPalette, Color, DataFillTheme, DataLineTheme, DataOutlineTheme, FixedFillTheme,
    OpaqueColor, OutlineTheme, PointOutlineTheme, PointTheme, RelativeSpacing, StrokeTheme,
};
use crate::render::backend::PointStyle;
use crate::style::LinePattern;
use crate::{style::PointShape, Error, Result};

fn positive_radius(radius: u32) -> Result<()> {
    if radius == 0 {
        Err(Error::Data(
            "point radius must be positive CSS pixels".into(),
        ))
    } else {
        Ok(())
    }
}

fn fraction(value: &RelativeSpacing, limit: &RelativeSpacing, positive: bool) -> Result<()> {
    if (positive && value.is_zero()) || value.compare(limit).is_gt() {
        Err(Error::Data(
            "mark relationship is outside its admitted fraction".into(),
        ))
    } else {
        Ok(())
    }
}

sourced_component!(SizedPointTheme, SizedPointOrigins {
    (appearance: PointTheme => get_appearance)
    copy radius: u32 => get_radius,
} validate |value| {
    value.get_appearance().validate()?;
    positive_radius(value.get_radius())?;
});

impl SizedPointTheme {
    pub(crate) fn backend_style(
        &self,
        color: (u8, u8, u8),
        outline_visible: bool,
        backdrop: Option<OpaqueColor>,
    ) -> PointStyle {
        self.get_appearance()
            .backend_style(color, self.get_radius(), outline_visible, backdrop)
    }
}

sourced_component!(SupplementalPointTheme, SupplementalOrigins {
    copy radius: u32 => get_radius,
    alpha fill_alpha: f64 => get_fill_alpha,
} validate |value| { positive_radius(value.get_radius())?; });

sourced_component!(PointRadii, RadiusOrigins {
    copy scatter: u32 => get_scatter,
    copy path: u32 => get_path,
    copy trajectory: u32 => get_trajectory,
    copy regression: u32 => get_regression,
    copy qq: u32 => get_qq,
    copy marginal: u32 => get_marginal,
    copy matrix: u32 => get_matrix,
    copy interval_estimate: u32 => get_interval_estimate,
    copy dumbbell: u32 => get_dumbbell,
    copy interaction: u32 => get_interaction,
    copy beeswarm: u32 => get_beeswarm,
    copy box_flier: u32 => get_box_flier,
} validate |value| {
    for radius in [value.get_scatter(), value.get_path(), value.get_trajectory(), value.get_regression(),
        value.get_qq(), value.get_marginal(), value.get_matrix(), value.get_interval_estimate(),
        value.get_dumbbell(), value.get_interaction(), value.get_beeswarm(), value.get_box_flier()] {
        positive_radius(radius)?;
    }
});

validated_component!(PointRoles {
    borrow primary: PointTheme => get_primary,
    borrow raw_overlay: SizedPointTheme => get_raw_overlay,
    borrow mandatory_strip: SizedPointTheme => get_mandatory_strip,
    borrow radii: PointRadii => get_radii,
    borrow supplemental: SupplementalPointTheme => get_supplemental,
} validate |value| {
    value.get_primary().validate()?;
    value.get_raw_overlay().validate()?;
    value.get_mandatory_strip().validate()?;
    value.get_radii().validate()?;
    value.get_supplemental().validate()?;
});

validated_component!(BodyFillRoles {
    borrow bar_body: DataFillTheme => get_bar_body,
    borrow box_body: DataFillTheme => get_box_body,
    borrow violin_body: DataFillTheme => get_violin_body,
    borrow inner_summary: FixedFillTheme => get_inner_summary,
    borrow histogram_bin: DataFillTheme => get_histogram_bin,
    borrow waterfall_bar: DataFillTheme => get_waterfall_bar,
} validate |value| {
    for fill in [value.get_bar_body(), value.get_box_body(), value.get_violin_body(),
        value.get_histogram_bin(), value.get_waterfall_bar()] { fill.validate()?; }
    value.get_inner_summary().validate()?;
});

validated_component!(BandFillRoles {
    borrow line_band: DataFillTheme => get_line_band,
    borrow regression_band: DataFillTheme => get_regression_band,
} validate |value| {
    value.get_line_band().validate()?;
    value.get_regression_band().validate()?;
});

validated_component!(DensityFillRoles {
    borrow density_area: DataFillTheme => get_density_area,
    borrow marginal_density: DataFillTheme => get_marginal_density,
    borrow matrix_density: DataFillTheme => get_matrix_density,
} validate |value| {
    for fill in [value.get_density_area(), value.get_marginal_density(), value.get_matrix_density()] {
        fill.validate()?;
    }
});

validated_component!(FillRoles {
    borrow bodies: BodyFillRoles => get_bodies,
    borrow bands: BandFillRoles => get_bands,
    borrow densities: DensityFillRoles => get_densities,
} validate |value| {
    value.get_bodies().validate()?;
    value.get_bands().validate()?;
    value.get_densities().validate()?;
});

validated_component!(DataLineRoles {
    borrow series_line: DataLineTheme => get_series_line,
    borrow path_line: DataLineTheme => get_path_line,
    borrow density_line: DataLineTheme => get_density_line,
    borrow interaction_interval: DataLineTheme => get_interaction_interval,
    borrow interaction_connector: DataLineTheme => get_interaction_connector,
} validate |value| {
    for line in [value.get_series_line(), value.get_path_line(), value.get_density_line(),
        value.get_interaction_interval(), value.get_interaction_connector()] { line.validate()?; }
});

sourced_component!(NeutralPaintRoles, NeutralOrigins {
    copy path: OpaqueColor => get_path,
    copy box_flier: OpaqueColor => get_box_flier,
} validate |_value| {});

validated_component!(ReferenceStrokeRoles {
    borrow bar_zero: StrokeTheme => get_bar_zero,
    borrow waterfall_reference: StrokeTheme => get_waterfall_reference,
    borrow beeswarm_reference: StrokeTheme => get_beeswarm_reference,
    borrow point_interval_reference: StrokeTheme => get_point_interval_reference,
    borrow estimate_reference: StrokeTheme => get_estimate_reference,
    borrow qq_reference: StrokeTheme => get_qq_reference,
} validate |value| {
    for stroke in [value.get_bar_zero(), value.get_waterfall_reference(), value.get_beeswarm_reference(),
        value.get_point_interval_reference(), value.get_estimate_reference(), value.get_qq_reference()] {
        stroke.validate()?;
    }
});

validated_component!(ConnectorStrokeRoles {
    borrow waterfall_connector: StrokeTheme => get_waterfall_connector,
    borrow dumbbell_connector: StrokeTheme => get_dumbbell_connector,
} validate |value| {
    value.get_waterfall_connector().validate()?;
    value.get_dumbbell_connector().validate()?;
});

validated_component!(SummaryStrokeRoles {
    borrow uncertainty: StrokeTheme => get_uncertainty,
    borrow summary: StrokeTheme => get_summary,
    borrow estimate_interval: StrokeTheme => get_estimate_interval,
    borrow median: StrokeTheme => get_median,
} validate |value| {
    for stroke in [value.get_uncertainty(), value.get_summary(), value.get_estimate_interval(), value.get_median()] {
        stroke.validate()?;
    }
});

validated_component!(CurveStrokeRoles {
    borrow histogram_curve: StrokeTheme => get_histogram_curve,
    borrow histogram_rug: StrokeTheme => get_histogram_rug,
    borrow regression_fit: StrokeTheme => get_regression_fit,
} validate |value| {
    for stroke in [value.get_histogram_curve(), value.get_histogram_rug(), value.get_regression_fit()] {
        stroke.validate()?;
    }
});

validated_component!(StrokeRoles {
    borrow references: ReferenceStrokeRoles => get_references,
    borrow connectors: ConnectorStrokeRoles => get_connectors,
    borrow summaries: SummaryStrokeRoles => get_summaries,
    borrow curves: CurveStrokeRoles => get_curves,
} validate |value| {
    value.get_references().validate()?;
    value.get_connectors().validate()?;
    value.get_summaries().validate()?;
    value.get_curves().validate()?;
});

sourced_component!(CellMarkRoles, CellOrigins {
    alpha fill_alpha: f64 => get_fill_alpha,
    optional cell_outline: OutlineTheme => get_cell_outline,
    copy missing_fill: Color => get_missing_fill,
    optional missing_row_outline: OutlineTheme => get_missing_row_outline,
    optional missing_key_outline: OutlineTheme => get_missing_key_outline,
} children {
    missing_cross: StrokeTheme => get_missing_cross,
    missing_cross_inset: RelativeSpacing => get_missing_cross_inset,
} validate |value| {
    for outline in [value.get_cell_outline(), value.get_missing_row_outline(), value.get_missing_key_outline()]
        .into_iter().flatten() { outline.validate()?; }
    value.get_missing_cross().validate()?;
    if value.get_missing_cross_inset().compare(&RelativeSpacing::ratio(1, 2)?).is_ge() {
        return Err(Error::Data("missing-cell cross inset must be smaller than one half".into()));
    }
});

validated_component!(CategoryMarkGeometry {
    borrow vertical_body_breadth: RelativeSpacing => get_vertical_body_breadth,
    borrow horizontal_body_breadth: RelativeSpacing => get_horizontal_body_breadth,
    borrow vertical_group_span: RelativeSpacing => get_vertical_group_span,
    borrow horizontal_group_span: RelativeSpacing => get_horizontal_group_span,
    borrow uncertainty_cap_ratio: RelativeSpacing => get_uncertainty_cap_ratio,
} validate |value| {
    let one = RelativeSpacing::ratio(1, 1)?;
    for extent in [value.get_vertical_body_breadth(), value.get_horizontal_body_breadth(),
        value.get_vertical_group_span(), value.get_horizontal_group_span()] {
        fraction(extent, &one, true)?;
    }
    fraction(value.get_uncertainty_cap_ratio(), &RelativeSpacing::ratio(1, 2)?, true)?;
});

validated_component!(MarkExtentTheme {
    borrow categories: CategoryMarkGeometry => get_categories,
    borrow waterfall_body_category_breadth: RelativeSpacing => get_waterfall_body_category_breadth,
    copy point_interval_cap_half_height: u32 => get_point_interval_cap_half_height,
    borrow sampled_rug_height: RelativeSpacing => get_sampled_rug_height,
    borrow marginal_density_fraction: RelativeSpacing => get_marginal_density_fraction,
    borrow matrix_density_fraction: RelativeSpacing => get_matrix_density_fraction,
} validate |value| {
    value.get_categories().validate()?;
    positive_radius(value.get_point_interval_cap_half_height())?;
    let one = RelativeSpacing::ratio(1, 1)?;
    for extent in [value.get_waterfall_body_category_breadth(), value.get_marginal_density_fraction(),
        value.get_matrix_density_fraction()] { fraction(extent, &one, true)?; }
});

impl CategoryMarkGeometry {
    pub(crate) fn group_span(&self, horizontal: bool) -> f64 {
        if horizontal {
            self.get_horizontal_group_span()
        } else {
            self.get_vertical_group_span()
        }
        .as_f64()
    }

    pub(crate) fn body_breadth(&self, horizontal: bool) -> f64 {
        if horizontal {
            self.get_horizontal_body_breadth()
        } else {
            self.get_vertical_body_breadth()
        }
        .as_f64()
    }
}

sourced_component!(MarkTheme, MarkOrigins {
    borrow accents: AccentPalette => get_accents,
} children {
    points: PointRoles => get_points,
    fills: FillRoles => get_fills,
    data_lines: DataLineRoles => get_data_lines,
    neutral_paints: NeutralPaintRoles => get_neutral_paints,
    strokes: StrokeRoles => get_strokes,
    cells: CellMarkRoles => get_cells,
    extents: MarkExtentTheme => get_extents,
} validate |value| {
    value.get_points().validate()?;
    value.get_fills().validate()?;
    value.get_data_lines().validate()?;
    value.get_neutral_paints().validate()?;
    value.get_strokes().validate()?;
    value.get_cells().validate()?;
    value.get_extents().validate()?;
});

impl MarkTheme {
    #[expect(
        clippy::too_many_lines,
        reason = "one construction table retains the approved complete built-in mark defaults"
    )]
    pub(crate) fn builtin(
        accents: AccentPalette,
        foreground: OpaqueColor,
        axis_width: f32,
    ) -> Result<Self> {
        let paint = Color::from(foreground);
        let stroke = |width, pattern| StrokeTheme::new(paint, width, pattern);
        // Estimate-family null references use one neutral medium gray across presets;
        // other reference roles retain their independent foreground/baseline paints.
        let estimate_reference = Color::rgb(128, 128, 128);
        let filled = |alpha, width| {
            DataFillTheme::new(
                alpha,
                Some(DataOutlineTheme::fixed(OutlineTheme::new(paint, width)?)),
            )
        };
        let primary_point = PointTheme::new(
            0.8,
            PointShape::Circle,
            Some(PointOutlineTheme::publication()?),
        )?;
        let overlay_point = || {
            PointTheme::new(
                0.65,
                PointShape::Circle,
                Some(PointOutlineTheme::publication()?),
            )
        };
        let relative = RelativeSpacing::new;
        Self::new(
            accents,
            PointRoles::new(
                primary_point,
                SizedPointTheme::new(overlay_point()?, 2)?,
                SizedPointTheme::new(overlay_point()?, 2)?,
                PointRadii::new(3, 3, 4, 3, 3, 3, 2, 4, 4, 4, 3, 2)?,
                SupplementalPointTheme::new(4, 204.0 / 255.0)?,
            )?,
            FillRoles::new(
                BodyFillRoles::new(
                    DataFillTheme::new(1.0, None)?,
                    filled(1.0, 1.0)?,
                    filled(178.0 / 255.0, 1.0)?,
                    FixedFillTheme::new(
                        Color::rgb(255, 255, 255),
                        Some(OutlineTheme::new(paint, 1.0)?),
                    )?,
                    DataFillTheme::new(209.0 / 255.0, None)?,
                    DataFillTheme::new(1.0, None)?,
                )?,
                BandFillRoles::new(
                    DataFillTheme::new(46.0 / 255.0, None)?,
                    DataFillTheme::new(64.0 / 255.0, None)?,
                )?,
                DensityFillRoles::new(
                    DataFillTheme::new(56.0 / 255.0, None)?,
                    DataFillTheme::new(115.0 / 255.0, Some(DataOutlineTheme::mapped(1.0, 1.0)?))?,
                    DataFillTheme::new(102.0 / 255.0, Some(DataOutlineTheme::mapped(1.0, 1.0)?))?,
                )?,
            )?,
            DataLineRoles::new(
                DataLineTheme::new(1.8, 1.0, LinePattern::Solid)?,
                DataLineTheme::new(1.4, 1.0, LinePattern::Solid)?,
                DataLineTheme::new(1.6, 1.0, LinePattern::Solid)?,
                DataLineTheme::new(1.2, 1.0, LinePattern::Solid)?,
                DataLineTheme::new(1.8, 1.0, LinePattern::Solid)?,
            )?,
            NeutralPaintRoles::new(foreground, foreground)?,
            StrokeRoles::new(
                ReferenceStrokeRoles::new(
                    stroke(0.8, LinePattern::Solid)?,
                    stroke(0.7, LinePattern::MediumDash)?,
                    stroke(0.8, LinePattern::Solid)?,
                    stroke(0.8, LinePattern::Solid)?,
                    StrokeTheme::new(estimate_reference, 1.0, LinePattern::MediumDash)?,
                    stroke(1.2, LinePattern::Solid)?,
                )?,
                ConnectorStrokeRoles::new(
                    stroke(0.7, LinePattern::ShortDash)?,
                    stroke(1.2, LinePattern::Solid)?,
                )?,
                SummaryStrokeRoles::new(
                    stroke(axis_width, LinePattern::Solid)?,
                    stroke(axis_width, LinePattern::Solid)?,
                    stroke(1.4, LinePattern::Solid)?,
                    stroke(1.5, LinePattern::Solid)?,
                )?,
                CurveStrokeRoles::new(
                    stroke(1.0, LinePattern::Solid)?,
                    stroke(0.7, LinePattern::Solid)?,
                    stroke(1.5, LinePattern::Solid)?,
                )?,
            )?,
            CellMarkRoles::new(
                1.0,
                None,
                Color::rgb(224, 224, 224),
                None,
                Some(OutlineTheme::new(Color::rgb(120, 120, 120), 0.8)?),
                StrokeTheme::new(Color::rgb(120, 120, 120), 1.0, LinePattern::Solid)?,
                relative(0.16)?,
            )?,
            MarkExtentTheme::new(
                CategoryMarkGeometry::new(
                    relative(0.6)?,
                    relative(0.55)?,
                    relative(0.76)?,
                    relative(0.74)?,
                    relative(0.2)?,
                )?,
                relative(0.6)?,
                4,
                relative(0.035)?,
                relative(0.90)?,
                relative(0.85)?,
            )?,
        )
    }
}

impl MarkTheme {
    pub(super) fn apply_sizes(
        &mut self,
        sizes: &super::reading::Sizes,
        preset: Preset,
        reading: Option<super::ReadingContext>,
    ) -> Result<()> {
        let radius = sizes.radius;
        let dot = radius.saturating_sub(1).max(1);
        let large = radius + 1;
        self.points.radii = PointRadii::new(
            radius, radius, large, radius, radius, radius, dot, large, large, large, radius, dot,
        )?;
        let source = |role, origin: Option<Source>| {
            let preset = origin.and_then(Source::preset).unwrap_or(preset);
            reading.map(|context| Source::Reading(preset, context, role))
        };
        if let Some(origin) = source(Role::Radii, None) {
            self.points.radii.inherit(origin);
        }
        self.points.raw_overlay.origins.radius = source(Role::RawOverlay, None);
        self.points.mandatory_strip.origins.radius = source(Role::MandatoryStrip, None);
        self.points.supplemental.origins.radius = source(
            Role::Supplemental,
            self.points.supplemental.origins.fill_alpha,
        );
        // At paper size the inherited 20% rim needs a two-pixel radius
        // to stay above 0.25 pt. Keep smaller box fliers independent.
        self.points.raw_overlay.radius = dot.max(2);
        self.points.mandatory_strip.radius = dot.max(2);
        self.points.supplemental.radius = large;
        self.extents.point_interval_cap_half_height = large;
        let pen = sizes.pen;
        let lines = &mut self.data_lines;
        for (style, role, factor) in [
            (&mut lines.series_line, Role::SeriesLine, 1.7),
            (&mut lines.path_line, Role::PathLine, 1.4),
            (&mut lines.density_line, Role::DensityLine, 1.6),
            (
                &mut lines.interaction_interval,
                Role::InteractionInterval,
                1.2,
            ),
            (
                &mut lines.interaction_connector,
                Role::InteractionConnector,
                1.7,
            ),
        ] {
            style.width = pen * factor;
            style.origins.width = source(role, style.origins.alpha.or(style.origins.pattern));
        }
        let refs = &mut self.strokes.references;
        let summaries = &mut self.strokes.summaries;
        let connections = &mut self.strokes.connectors;
        let curves = &mut self.strokes.curves;
        for (style, role, factor) in [
            (&mut refs.bar_zero, Role::BarZero, 1.),
            (&mut refs.waterfall_reference, Role::WaterfallReference, 1.),
            (&mut refs.beeswarm_reference, Role::BeeswarmReference, 1.),
            (
                &mut refs.point_interval_reference,
                Role::PointIntervalReference,
                1.,
            ),
            (&mut refs.estimate_reference, Role::EstimateReference, 1.),
            (&mut refs.qq_reference, Role::QqReference, 1.2),
            (&mut summaries.uncertainty, Role::Uncertainty, 1.),
            (&mut summaries.summary, Role::Summary, 1.),
            (
                &mut summaries.estimate_interval,
                Role::EstimateInterval,
                1.4,
            ),
            (&mut summaries.median, Role::Median, 1.5),
            (
                &mut connections.waterfall_connector,
                Role::WaterfallConnector,
                1.,
            ),
            (
                &mut connections.dumbbell_connector,
                Role::DumbbellConnector,
                1.2,
            ),
            (&mut curves.histogram_curve, Role::HistogramCurve, 1.5),
            (&mut curves.histogram_rug, Role::HistogramRug, 1.),
            (&mut curves.regression_fit, Role::RegressionFit, 1.7),
            (&mut self.cells.missing_cross, Role::MissingCross, 1.),
        ] {
            style.width = pen * factor;
            style.origins.width = source(role, style.origins.color.or(style.origins.pattern));
        }
        self.resize_outlines(pen, reading.map(Source::Pen));
        Ok(())
    }

    fn resize_outlines(&mut self, pen: f32, source: Option<Source>) {
        let b = &mut self.fills.bodies;
        let d = &mut self.fills.densities;
        for fill in [
            &mut b.bar_body,
            &mut b.box_body,
            &mut b.violin_body,
            &mut b.histogram_bin,
            &mut b.waterfall_bar,
            &mut d.density_area,
            &mut d.marginal_density,
            &mut d.matrix_density,
            &mut self.fills.bands.line_band,
            &mut self.fills.bands.regression_band,
        ] {
            if let Some(outline) = &mut fill.outline {
                outline.resize(pen, source);
            }
        }
        if let Some(edge) = &mut b.inner_summary.outline {
            edge.width = pen;
            edge.origins.width = source;
        }
        for edge in [
            &mut self.cells.cell_outline,
            &mut self.cells.missing_row_outline,
            &mut self.cells.missing_key_outline,
        ]
        .into_iter()
        .flatten()
        {
            edge.width = pen;
            edge.origins.width = source;
        }
    }
}

// The same closed role table tags built-ins and selects the corresponding
// subcomponent when replaying a transplant. Role identity is independent of
// the current values (or whether two roles happen to look alike).
pub(crate) trait RoleValue: Sized {
    const ROLES: &'static [(Role, &'static str)];
    fn select(theme: &super::Theme, role: Role) -> Option<&Self>;
}

macro_rules! mark_roles {
    ($($ty:ty { $($role:ident => $name:literal: $($path:ident).+),+ $(,)? })+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Role {
            Marks, ColorScales, MissingKeyOutline,
            $($($role,)+)+
        }

        impl MarkTheme {
            pub(super) fn inherit_roles(&mut self, preset: Preset) {
                let source = |role| Source::Preset(preset, role);
                self.inherit(source(Role::Marks));
                $($(self.$($path).+.inherit(source(Role::$role));)+)+
                self.inherit_outlines(preset);
            }
        }

        $(impl RoleValue for $ty {
            const ROLES: &'static [(Role, &'static str)] = &[$((Role::$role, $name)),+];
            fn select(theme: &super::Theme, role: Role) -> Option<&Self> {
                match role {
                    $(Role::$role => Some(&theme.marks.$($path).+),)+
                    _ => None,
                }
            }
        })+
    };
}

mark_roles! {
    PointTheme {
        Primary => "primary": points.primary,
        RawAppearance => "raw_overlay": points.raw_overlay.appearance,
        StripAppearance => "mandatory_strip": points.mandatory_strip.appearance,
    }
    SizedPointTheme {
        RawOverlay => "raw_overlay": points.raw_overlay,
        MandatoryStrip => "mandatory_strip": points.mandatory_strip,
    }
    PointRadii { Radii => "radii": points.radii }
    SupplementalPointTheme { Supplemental => "supplemental": points.supplemental }
    DataFillTheme {
        BarBody => "bar_body": fills.bodies.bar_body,
        BoxBody => "box_body": fills.bodies.box_body,
        ViolinBody => "violin_body": fills.bodies.violin_body,
        HistogramBin => "histogram_bin": fills.bodies.histogram_bin,
        WaterfallBar => "waterfall_bar": fills.bodies.waterfall_bar,
        LineBand => "line_band": fills.bands.line_band,
        RegressionBand => "regression_band": fills.bands.regression_band,
        DensityArea => "density_area": fills.densities.density_area,
        MarginalDensity => "marginal_density": fills.densities.marginal_density,
        MatrixDensity => "matrix_density": fills.densities.matrix_density,
    }
    FixedFillTheme { InnerSummary => "inner_summary": fills.bodies.inner_summary }
    DataLineTheme {
        SeriesLine => "series_line": data_lines.series_line,
        PathLine => "path_line": data_lines.path_line,
        DensityLine => "density_line": data_lines.density_line,
        InteractionInterval => "interaction_interval": data_lines.interaction_interval,
        InteractionConnector => "interaction_connector": data_lines.interaction_connector,
    }
    NeutralPaintRoles { NeutralPaints => "neutral_paints": neutral_paints }
    CellMarkRoles { Cells => "cells": cells }
    StrokeTheme {
        BarZero => "bar_zero": strokes.references.bar_zero,
        WaterfallReference => "waterfall_reference": strokes.references.waterfall_reference,
        BeeswarmReference => "beeswarm_reference": strokes.references.beeswarm_reference,
        PointIntervalReference => "point_interval_reference": strokes.references.point_interval_reference,
        EstimateReference => "estimate_reference": strokes.references.estimate_reference,
        QqReference => "qq_reference": strokes.references.qq_reference,
        WaterfallConnector => "waterfall_connector": strokes.connectors.waterfall_connector,
        DumbbellConnector => "dumbbell_connector": strokes.connectors.dumbbell_connector,
        Uncertainty => "uncertainty": strokes.summaries.uncertainty,
        Summary => "summary": strokes.summaries.summary,
        EstimateInterval => "estimate_interval": strokes.summaries.estimate_interval,
        Median => "median": strokes.summaries.median,
        HistogramCurve => "histogram_curve": strokes.curves.histogram_curve,
        HistogramRug => "histogram_rug": strokes.curves.histogram_rug,
        RegressionFit => "regression_fit": strokes.curves.regression_fit,
        MissingCross => "missing_cross": cells.missing_cross,
    }
}

impl MarkTheme {
    fn inherit_outlines(&mut self, preset: Preset) {
        let points = &mut self.points;
        for point in [
            &mut points.primary,
            &mut points.raw_overlay.appearance,
            &mut points.mandatory_strip.appearance,
        ] {
            if let Some(outline) = &mut point.outline {
                outline.inherit(point.origins.outline.expect("built-in point role"));
            }
        }
        let bodies = &mut self.fills.bodies;
        let densities = &mut self.fills.densities;
        for fill in [
            &mut bodies.box_body,
            &mut bodies.violin_body,
            &mut densities.marginal_density,
            &mut densities.matrix_density,
        ] {
            if let Some(outline) = &mut fill.outline {
                outline.inherit(fill.origins.outline.expect("built-in fill role"));
            }
        }
        if let Some(outline) = &mut bodies.inner_summary.outline {
            outline.inherit(Source::Preset(preset, Role::InnerSummary));
        }
        if let Some(outline) = &mut self.cells.missing_key_outline {
            outline.inherit(Source::Preset(preset, Role::MissingKeyOutline));
        }
    }
}

impl RoleValue for MarkTheme {
    const ROLES: &'static [(Role, &'static str)] = &[(Role::Marks, "marks")];
    fn select(theme: &super::Theme, _: Role) -> Option<&Self> {
        Some(theme.marks())
    }
}

impl RoleValue for super::ColorScales {
    const ROLES: &'static [(Role, &'static str)] = &[(Role::ColorScales, "color_scales")];
    fn select(theme: &super::Theme, _: Role) -> Option<&Self> {
        Some(theme.color_scales())
    }
}

impl RoleValue for PointOutlineTheme {
    const ROLES: &'static [(Role, &'static str)] = PointTheme::ROLES;
    fn select(theme: &super::Theme, role: Role) -> Option<&Self> {
        PointTheme::select(theme, role)?.get_outline()
    }
}

impl RoleValue for DataOutlineTheme {
    const ROLES: &'static [(Role, &'static str)] = &[
        (Role::MarginalDensity, "marginal_density"),
        (Role::MatrixDensity, "matrix_density"),
    ];
    fn select(theme: &super::Theme, role: Role) -> Option<&Self> {
        DataFillTheme::select(theme, role)?.get_outline()
    }
}

impl RoleValue for OutlineTheme {
    const ROLES: &'static [(Role, &'static str)] = &[
        (Role::BoxBody, "box_body"),
        (Role::ViolinBody, "violin_body"),
        (Role::InnerSummary, "inner_summary"),
        (Role::MissingKeyOutline, "missing_key_outline"),
    ];
    fn select(theme: &super::Theme, role: Role) -> Option<&Self> {
        match role {
            Role::InnerSummary => theme.marks.fills.bodies.inner_summary.get_outline(),
            Role::MissingKeyOutline => theme.marks.cells.get_missing_key_outline(),
            _ => DataOutlineTheme::select(theme, role)?.fixed_stroke(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Theme;

    #[test]
    fn preset_points_separate_observations_and_keep_raw_samples_lighter() {
        let overlay_alpha = 0.65_f64.to_bits();
        let check = |name: &str, theme: Theme, expect_outline: bool| {
            let points = theme.marks().get_points();
            let primary = points.get_primary();
            assert_eq!(
                primary.get_fill_alpha().to_bits(),
                0.8_f64.to_bits(),
                "{name} primary point opacity"
            );
            assert_eq!(
                primary.get_outline().is_some(),
                expect_outline,
                "{name} primary outline presence mismatch"
            );
            assert_eq!(
                primary.inherited_outline().is_some(),
                expect_outline,
                "{name} primary inherited outline provenance mismatch"
            );
            assert_eq!(
                points
                    .get_raw_overlay()
                    .get_appearance()
                    .get_fill_alpha()
                    .to_bits(),
                overlay_alpha,
                "{name} raw overlay opacity"
            );
            assert_eq!(
                points
                    .get_mandatory_strip()
                    .get_appearance()
                    .get_fill_alpha()
                    .to_bits(),
                overlay_alpha,
                "{name} mandatory strip opacity"
            );
        };
        check("publication", Theme::publication(), true);
        check("nature", Theme::nature(), true);
        check("science", Theme::science(), false);
        check("chi", Theme::chi(), true);
    }
}
