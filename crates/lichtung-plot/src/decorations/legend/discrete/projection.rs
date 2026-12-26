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

    #[test]
    fn separate_guide_explains_only_each_channels_own_style() -> Result<()> {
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
        // The same group occurs with two line patterns, and the same hue
        // with two point shapes. Neither marginal may copy the first pair.
        let pair = |group, hue, shape, color, pattern| {
            let identity = GuideEntryIdentity::pair(
                RawField::new("g")?,
                RawCategory::new(group)?,
                RawField::new("h")?,
                RawCategory::new(hue)?,
            );
            GuideSourceKey::collective(identity, desc, true)?
                .with_point(
                    PointStyle {
                        color,
                        radius: 4,
                        shape,
                        outline: None,
                    },
                    PointRole::Primary,
                )
                .with_interaction_group_style()?
                .with_line(
                    LineStyle {
                        color,
                        width: 2.,
                        pattern,
                    },
                    LineRole::SeriesLine,
                )
                .with_hue_auxiliary_line_pattern()
        };
        let blue = Color::rgb(0, 114, 178);
        let orange = Color::rgb(213, 94, 0);
        let keys = vec![
            pair("g1", "h1", PointShape::Circle, blue, LinePattern::Solid)?,
            pair("g1", "h2", PointShape::Circle, orange, LinePattern::Dashed)?,
            pair("g2", "h1", PointShape::Square, blue, LinePattern::Solid)?,
        ];
        let mut policy = PlotScopePolicy::for_source(desc, None);
        policy.guide_composition = LegendComposition::Separate;
        let separate = PreparedGuide::prepare(
            desc,
            &policy,
            &theme,
            &ComponentAddress::root(),
            keys,
            None,
            Vec::new(),
        )?
        .expect("separate guide");
        let [groups, hues] = &separate.sections[..] else {
            panic!("expected separate group and hue sections");
        };
        let [g1, g2] = groups.entries() else {
            panic!("two distinct groups")
        };
        let [h1, h2] = hues.entries() else {
            panic!("two distinct hues")
        };
        assert_eq!(g1.key.point.as_ref().unwrap().shape, PointShape::Circle);
        assert_eq!(g2.key.point.as_ref().unwrap().shape, PointShape::Square);
        assert_eq!(h1.key.line.as_ref().unwrap().pattern, LinePattern::Solid);
        assert_eq!(h2.key.line.as_ref().unwrap().pattern, LinePattern::Dashed);
        assert!(groups
            .entries()
            .iter()
            .all(|e| e.key.line.as_ref().unwrap().pattern == LinePattern::Solid));
        assert!(hues
            .entries()
            .iter()
            .all(|e| e.key.point.as_ref().unwrap().shape == PointShape::Circle));
        Ok(())
    }
}
