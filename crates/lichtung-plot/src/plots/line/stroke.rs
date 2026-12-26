//! Apply a stroke channel to the native fitted connector, keeping the
//! original endpoints as its only scientific members.
use super::{LayerSlot, LineMark, PlotDescription, PlotMeasureContext, Point2D};
use crate::{
    data::source::{collect_source, push_source, reserve_source},
    scales::{ColorChannel, PathColor, ScaleChannel},
    Color, Error, Result,
};
use std::collections::HashMap;

pub(super) struct StrokeColors<'a> {
    chart: &'a PlotDescription,
    input: Option<&'a PathColor>,
    segments: HashMap<[usize; 2], usize>,
    numeric: Option<crate::theme::ContinuousColors>,
    categories: Option<&'a crate::theme::CategoryColors>,
}
impl<'a> StrokeColors<'a> {
    pub(super) fn prepare(
        chart: &'a PlotDescription,
        context: &'a PlotMeasureContext<'_, '_>,
        theme: &crate::theme::ResolvedTheme,
    ) -> Result<Self> {
        let input = chart.payload.path_color.as_ref();
        let scales = &context.registered.scope.scales;
        let segments = chart.path_color_indices()?.into_iter().collect();
        let numeric =
            if let Some(ColorChannel::Numeric { values, .. }) = input.map(PathColor::channel) {
                let selection = scales.continuous_selection(
                    chart,
                    theme.color_scales(),
                    ScaleChannel::LineColor,
                )?;
                let domain = crate::orchestrator::coordinates_extras::resolve_numeric_color_domain(
                    chart,
                    Some(scales),
                    LayerSlot::Primary,
                    ScaleChannel::LineColor,
                    values,
                    &selection,
                )?;
                Some(crate::theme::ContinuousColors::selected(
                    domain, &selection,
                )?)
            } else {
                None
            };
        Ok(Self {
            chart,
            input,
            segments,
            numeric,
            categories: scales
                .categorical_colors(LayerSlot::Primary, ScaleChannel::LineColor, None)
                .map(std::sync::Arc::as_ref),
        })
    }

    fn color(&self, channel: &ColorChannel, slot: usize) -> Result<Option<Color>> {
        Ok(match channel {
            ColorChannel::Fixed(c) => Some(*c),
            ColorChannel::Literal(v) => v.get(slot).copied(),
            ColorChannel::Numeric { values, .. } => {
                let scale = self.numeric.as_ref().expect("prepared line scale");
                let value = values.get(slot).flatten();
                if value.is_none() && scale.missing_color().is_none() {
                    None
                } else {
                    Some(scale.color_rgba(value)?)
                }
            }
            ColorChannel::Categorical(cats) => {
                let Some(key) = cats.key_at(slot) else {
                    return Ok(None);
                };
                let (r, g, b) = self
                    .categories
                    .ok_or_else(|| Error::Render("missing line category scale".into()))?
                    .color_key(&key)?;
                Some(Color::rgb(r, g, b))
            }
            ColorChannel::Components { .. } => {
                return Err(Error::Data("expected scalar line colors".into()))
            }
        })
    }

    pub(super) fn paint(
        &self,
        marks: &mut Vec<LineMark>,
        first: usize,
        pair: [usize; 2],
        alpha: Option<crate::alpha::ResolvedAlpha>,
    ) -> Result<()> {
        let Some(input) = self.input else {
            return Ok(());
        };
        let colors = match input {
            PathColor::Vertices(c) => [self.color(c, pair[0])?, self.color(c, pair[1])?],
            PathColor::Segments(c) => {
                let index = self.segments.get(&pair).ok_or_else(|| {
                    Error::Data(format!("line_color: unknown ordered segment {pair:?}").into())
                })?;
                [self.color(c, *index)?; 2]
            }
        }
        .map(|c| c.map(|c| alpha.map_or(c, |v| c.with_alpha(v.alpha))));
        if colors == [None, None] {
            marks.truncate(first);
            return Ok(());
        }
        let [a, b] = pair.map(|i| {
            self.chart
                .source_row_map()
                .and_then(|rows| rows.get(i))
                .unwrap_or_else(|| self.chart.observation_slot(i))
        });
        let mut member = crate::elements::MemberKey::segment(a, b)?;
        if let Some(LineMark::Line {
            group_key: Some(group),
            ..
        }) = marks.get(first)
        {
            member = member.group(group.clone());
        }
        let length = |points: &[Point2D]| {
            points
                .windows(2)
                .map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y))
                .sum::<f64>()
        };
        let mut remaining = marks[first..]
            .iter()
            .map(|mark| match mark {
                LineMark::Line { points, .. } => length(points),
                _ => 0.,
            })
            .sum::<f64>()
            * 0.5;
        let mut index = first;
        let mut disconnected = !connected(marks, first);
        while index < marks.len() {
            crate::operation::check()?;
            let LineMark::Line {
                points,
                style,
                group_key,
                continues,
                member: owner,
            } = &mut marks[index]
            else {
                unreachable!("connector marks only")
            };
            *owner = Some(Box::new(member.clone()));
            let span = length(points);
            let color = colors[usize::from(remaining <= 0.)];
            if disconnected {
                *continues = false;
            }
            if colors[0] != colors[1] && remaining > 0. && remaining < span {
                let tail = split(points, remaining)?;
                let next = LineMark::Line {
                    points: tail,
                    member: None,
                    style: style.clone(),
                    group_key: group_key.clone(),
                    continues: color.is_some(),
                };
                reserve_source(marks, 1)?;
                marks.insert(index + 1, next);
            }
            remaining -= span;
            disconnected = color.is_none();
            if let Some(c) = color {
                if let LineMark::Line { style, .. } = &mut marks[index] {
                    style.color = c;
                }
                index += 1;
            } else {
                marks.remove(index);
            }
        }
        Ok(())
    }
}

fn connected(marks: &[LineMark], first: usize) -> bool {
    match (
        first.checked_sub(1).and_then(|i| marks.get(i)),
        marks.get(first),
    ) {
        (
            Some(LineMark::Line {
                points: previous,
                group_key: g,
                ..
            }),
            Some(LineMark::Line {
                points: next,
                group_key: h,
                ..
            }),
        ) => g == h && previous.last() == next.first(),
        _ => false,
    }
}

fn split(points: &mut Vec<Point2D>, mut offset: f64) -> Result<Vec<Point2D>> {
    for i in 1..points.len() {
        crate::operation::check()?;
        let (a, b) = (points[i - 1], points[i]);
        let span = (b.x - a.x).hypot(b.y - a.y);
        if offset > span || span == 0. {
            offset -= span;
            continue;
        }
        let t = offset / span;
        let mid = Point2D::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let tail = collect_source(
            std::iter::once(mid)
                .chain(points[i..].iter().copied().skip(usize::from(mid == b)))
                .map(Ok),
        )?;
        points.truncate(i);
        push_source(points, mid)?;
        return Ok(tail);
    }
    Err(Error::Render("could not locate connector midpoint".into()))
}
