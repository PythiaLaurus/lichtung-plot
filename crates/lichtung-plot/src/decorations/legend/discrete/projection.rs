//! Project explicit source bindings, preserving component alpha and geometry.

use crate::decorations::legend::source::{
    GuideExplanation, GuideExplanationMask, Projection, RgbBinding, RgbExplanation, SourceMapping,
    StyleBinding, StyleExplanation,
};
use crate::decorations::legend::ResolvedGuideKey;
use crate::theme::{Color, OpaqueColor};
use crate::{Error, Result};

pub(super) fn project(
    complete: &ResolvedGuideKey,
    source: &SourceMapping,
    projection: Projection,
    neutral: Option<OpaqueColor>,
) -> Result<ResolvedGuideKey> {
    if !matches!(complete.explanation, GuideExplanation::Complete(_)) {
        return Err(Error::Render(
            "guide projection requires a complete source key".into(),
        ));
    }
    if neutral.is_some() != (projection == Projection::GroupStyle) {
        return Err(Error::Render(
            "guide projection has inconsistent neutral-paint inputs".into(),
        ));
    }
    if projection == Projection::Complete {
        return Ok(complete.clone());
    }
    let mut key = complete.clone();
    let paints = &source.paint_bindings;
    let styles = &source.style_bindings;
    let point_fill = paint(
        paints.point_fill.as_ref(),
        key.point.as_mut().map(|point| &mut point.color),
        projection,
        neutral,
    )?;
    let point_outline = paint(
        paints.point_outline.as_ref(),
        key.point
            .as_mut()
            .and_then(|point| point.outline.as_mut())
            .map(|outline| &mut outline.color),
        projection,
        neutral,
    )?;
    let line_stroke = paint(
        paints.line_stroke.as_ref(),
        key.line.as_mut().map(|line| &mut line.color),
        projection,
        neutral,
    )?;
    let fill_paint = paint(
        paints.fill_paint.as_ref(),
        key.fill.as_mut().map(|fill| &mut fill.color),
        projection,
        neutral,
    )?;
    let fill_outline = paint(
        paints.fill_outline.as_ref(),
        key.fill
            .as_mut()
            .filter(|fill| fill.stroke_width > 0.0)
            .map(|fill| &mut fill.stroke),
        projection,
        neutral,
    )?;
    let point_shape = style(styles.point_shape.as_ref(), projection);
    let line_pattern = style(styles.line_pattern.as_ref(), projection);
    let area_hatch = style(styles.area_hatch.as_ref(), projection);
    if matches!(
        point_shape,
        Some(StyleExplanation::NeutralizedGroup | StyleExplanation::NeutralizedHueAuxiliary)
    ) {
        key.point
            .as_mut()
            .ok_or_else(|| Error::Render("projected point style has no point".into()))?
            .shape = crate::style::PointShape::Circle;
    }
    if matches!(
        line_pattern,
        Some(StyleExplanation::NeutralizedGroup | StyleExplanation::NeutralizedHueAuxiliary)
    ) {
        key.line
            .as_mut()
            .ok_or_else(|| Error::Render("projected line style has no line".into()))?
            .pattern = crate::style::LinePattern::Solid;
    }
    if matches!(
        area_hatch,
        Some(StyleExplanation::NeutralizedGroup | StyleExplanation::NeutralizedHueAuxiliary)
    ) {
        key.fill
            .as_mut()
            .ok_or_else(|| Error::Render("projected fill style has no fill".into()))?
            .hatch = None;
    }
    key.explanation = GuideExplanation::Projected(GuideExplanationMask {
        alpha: source.alpha_bindings.explanation(),
        point_fill,
        point_outline,
        line_stroke,
        fill_paint,
        fill_outline,
        point_shape,
        line_pattern,
        area_hatch,
    });
    Ok(key)
}

fn paint(
    binding: Option<&RgbBinding>,
    paint: Option<&mut Color>,
    projection: Projection,
    neutral: Option<OpaqueColor>,
) -> Result<Option<RgbExplanation>> {
    match (binding, paint) {
        (None, None) => Ok(None),
        (Some(RgbBinding::Mapped { .. }), Some(paint)) => {
            if projection == Projection::GroupStyle {
                let neutral = neutral.ok_or_else(|| {
                    Error::Render("group projection requires its owning label RGB".into())
                })?;
                *paint =
                    crate::theme::color_from_rgb(neutral.as_rgb()).with_alpha(paint.get_alpha());
                Ok(Some(RgbExplanation::NeutralizedColor))
            } else {
                Ok(Some(RgbExplanation::ExplainedColor))
            }
        }
        (Some(_), Some(_)) => Ok(Some(RgbExplanation::Constant)),
        _ => Err(Error::Render(
            "projected RGB binding disagrees with component presence".into(),
        )),
    }
}

fn style(binding: Option<&StyleBinding>, projection: Projection) -> Option<StyleExplanation> {
    binding.map(|binding| match binding {
        StyleBinding::Role(_) => StyleExplanation::Constant,
        StyleBinding::InteractionGroup { .. } if projection == Projection::GroupStyle => {
            StyleExplanation::ExplainedGroup
        }
        StyleBinding::InteractionGroup { .. } => StyleExplanation::NeutralizedGroup,
        StyleBinding::HueAuxiliary { .. } if projection == Projection::HueColor => {
            StyleExplanation::ExplainedHueAuxiliary
        }
        StyleBinding::HueAuxiliary { .. } => StyleExplanation::NeutralizedHueAuxiliary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::category::{RawCategory, RawField};
    use crate::decorations::legend::discrete::PreparedGuide;
    use crate::decorations::legend::source::{LineRole, PointRole};
    use crate::decorations::legend::{GuideEntryIdentity, GuideSourceKey};
    use crate::guides::LegendComposition;
    use crate::layout::ComponentAddress;
    use crate::orchestrator::registration::PlotScopePolicy;
    use crate::render::backend::{LineStyle, PointStyle};
    use crate::style::{LinePattern, PointShape};
    use crate::{CategoryValues, NumericValues, Plot, Theme};
    use std::sync::Arc;

    fn pair_key(
        fields: (&RawField, &RawField),
        values: (&str, &str),
        color: Color,
        shape: PointShape,
        pattern: LinePattern,
        plot: &crate::builder::PlotDescription,
    ) -> Result<GuideSourceKey> {
        let (group_field, hue_field) = fields;
        let (group, hue) = values;
        let identity = GuideEntryIdentity::Pair {
            group_field: group_field.clone(),
            group_value: RawCategory::from_shared(Arc::from(group)),
            hue_field: hue_field.clone(),
            hue_value: RawCategory::from_shared(Arc::from(hue)),
        };
        let point = PointStyle {
            color,
            radius: 4,
            shape,
            outline: None,
        };
        let line = LineStyle {
            color,
            width: 2.0,
            pattern,
        };
        // InteractionGroup owns point_shape; HueAuxiliary owns line_pattern.
        let mut key = GuideSourceKey::collective(identity, plot, true)?
            .with_point(point, PointRole::Primary)
            .with_line(line, LineRole::SeriesLine);
        key.mapping.style_bindings.point_shape = Some(StyleBinding::InteractionGroup {
            field: group_field.clone(),
            value: RawCategory::from_shared(Arc::from(group)),
        });
        key.mapping.style_bindings.line_pattern = Some(StyleBinding::HueAuxiliary {
            field: hue_field.clone(),
            value: RawCategory::from_shared(Arc::from(hue)),
        });
        Ok(key)
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "verifies Combined, Separate GroupStyle, Separate HueColor, and InteractionGroup precedence"
    )]
    fn hue_auxiliary_projection_in_combined_and_separate_preserves_ownership() -> Result<()> {
        let theme = Theme::publication().resolve()?;
        let plot = Plot::interaction(
            CategoryValues::new("cond", ["c1", "c1", "c1"])?,
            NumericValues::new("y", [1.0, 2.0, 3.0]),
            CategoryValues::new("g", ["g1", "g1", "g2"])?,
            crate::spec::Bounds::new(
                NumericValues::new("lo", [0.5, 1.5, 2.5]),
                NumericValues::new("hi", [1.5, 2.5, 3.5]),
            ),
        )
        .hue(CategoryValues::new("h", ["h1", "h2", "h1"])?)
        .styles([
            crate::plots::InteractionStyle::new("g1")?.point_shape(PointShape::Circle)?,
            crate::plots::InteractionStyle::new("g2")?.point_shape(PointShape::Square)?,
        ]);
        let desc = plot.description();
        let gf = RawField::from_shared(Arc::from("g"));
        let hf = RawField::from_shared(Arc::from("h"));
        let blue = Color::rgb(0, 114, 178);
        let orange = Color::rgb(213, 94, 0);

        // Sparse observed pairs: (g1,h1), (g1,h2), (g2,h1) — no 4th pair (g2,h2)!
        let make_keys = || -> Result<Vec<GuideSourceKey>> {
            Ok(vec![
                pair_key(
                    (&gf, &hf),
                    ("g1", "h1"),
                    blue,
                    PointShape::Circle,
                    LinePattern::Solid,
                    desc,
                )?,
                pair_key(
                    (&gf, &hf),
                    ("g1", "h2"),
                    orange,
                    PointShape::Circle,
                    LinePattern::Dashed,
                    desc,
                )?,
                pair_key(
                    (&gf, &hf),
                    ("g2", "h1"),
                    blue,
                    PointShape::Square,
                    LinePattern::Solid,
                    desc,
                )?,
            ])
        };

        let mut policy = PlotScopePolicy::for_source(desc, None);
        policy.guide_composition = LegendComposition::Combined;
        let combined = PreparedGuide::prepare(
            desc,
            &policy,
            &theme,
            &ComponentAddress::root(),
            make_keys()?,
            None,
            Vec::new(),
        )?
        .expect("combined guide");
        assert_eq!(combined.sections.len(), 1);
        let entries = combined.sections[0].entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries[1].key.line.as_ref().unwrap().pattern,
            LinePattern::Dashed
        );
        assert_eq!(
            entries[2].key.point.as_ref().unwrap().shape,
            PointShape::Square
        );

        policy.guide_composition = LegendComposition::Separate;
        let separate = PreparedGuide::prepare(
            desc,
            &policy,
            &theme,
            &ComponentAddress::root(),
            make_keys()?,
            None,
            Vec::new(),
        )?
        .expect("separate guide");
        assert_eq!(separate.sections.len(), 2);
        let group_entries = separate.sections[0].entries();
        assert_eq!(group_entries.len(), 2);
        assert_eq!(
            group_entries[0].key.point.as_ref().unwrap().shape,
            PointShape::Circle
        );
        assert_eq!(
            group_entries[1].key.point.as_ref().unwrap().shape,
            PointShape::Square
        );
        assert!(group_entries
            .iter()
            .all(|e| e.key.line.as_ref().unwrap().pattern == LinePattern::Solid));

        let hue_entries = separate.sections[1].entries();
        assert_eq!(hue_entries.len(), 2);
        assert_eq!(
            hue_entries[0].key.line.as_ref().unwrap().pattern,
            LinePattern::Solid
        );
        assert_eq!(
            hue_entries[1].key.line.as_ref().unwrap().pattern,
            LinePattern::Dashed
        );
        assert!(hue_entries
            .iter()
            .all(|e| e.key.point.as_ref().unwrap().shape == PointShape::Circle));

        let protected = GuideSourceKey::collective(
            GuideEntryIdentity::Pair {
                group_field: gf,
                group_value: RawCategory::from_shared(Arc::from("g2")),
                hue_field: hf,
                hue_value: RawCategory::from_shared(Arc::from("h2")),
            },
            desc,
            true,
        )?
        .with_point(
            PointStyle {
                color: orange,
                radius: 4,
                shape: PointShape::Square,
                outline: None,
            },
            PointRole::Primary,
        )
        .with_interaction_group_style()?
        .with_hue_auxiliary_point_shape()?;
        assert!(matches!(
            protected.mapping.style_bindings.point_shape,
            Some(StyleBinding::InteractionGroup { .. })
        ));
        protected.validate(desc)?;

        // HueAuxiliary area_hatch: preserved in Combined and Separate HueColor,
        // neutralized to solid (hatch = None) in Separate GroupStyle.
        let hatch =
            crate::theme::CategoryColors::auxiliary_area_hatch(1, orange)?.expect("hatched slot");
        let fill_style =
            crate::render::backend::FillStyle::new(orange, Color::rgb(255, 255, 255), 0.8)
                .with_hatch(Some(hatch.clone()))
                .inner_stroke();
        let area_key = GuideSourceKey::collective(
            GuideEntryIdentity::Pair {
                group_field: RawField::from_shared(Arc::from("g")),
                group_value: RawCategory::from_shared(Arc::from("g1")),
                hue_field: RawField::from_shared(Arc::from("h")),
                hue_value: RawCategory::from_shared(Arc::from("h2")),
            },
            desc,
            true,
        )?
        .with_fill_style(
            fill_style,
            false,
            crate::decorations::legend::source::FillRole::BarBody,
        )
        .with_hue_auxiliary_area_hatch()?;
        assert!(matches!(
            area_key.mapping.style_bindings.area_hatch,
            Some(StyleBinding::HueAuxiliary { .. })
        ));
        let neutral = OpaqueColor::rgb(40, 40, 40);
        let group_proj = project(
            &area_key.key,
            &area_key.mapping,
            Projection::GroupStyle,
            Some(neutral),
        )?;
        assert!(group_proj.fill.as_ref().unwrap().hatch.is_none());
        let hue_proj = project(&area_key.key, &area_key.mapping, Projection::HueColor, None)?;
        assert_eq!(hue_proj.fill.as_ref().unwrap().hatch.as_ref(), Some(&hatch));
        Ok(())
    }
}
