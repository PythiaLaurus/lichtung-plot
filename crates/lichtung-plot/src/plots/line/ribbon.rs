//! Ordinary and probability bands share the same retained runs and clipping.
use super::{LineGroup, LineMark, LinePoint};
use crate::{
    builder::{AxisOrder, PlotDescription},
    data::{
        source::{collect_source, push_source, reserve_source},
        IntervalBands, IntervalSources,
    },
    elements::MemberKey,
    layout::{Layout, Projection},
    render::backend::{FillStyle, Point2D},
    spec::PlotMeasureContext,
    Error, Result,
};

#[derive(Clone, Copy)]
pub(super) enum Level<'a> {
    Single,
    Probability(&'a IntervalBands, usize, f64),
}

pub(super) fn levels<'a>(
    bands: Option<&'a IntervalBands>,
    order: &'a [(usize, f64)],
) -> impl Iterator<Item = Level<'a>> {
    bands.is_none().then_some(Level::Single).into_iter().chain(
        bands
            .into_iter()
            .flat_map(|b| order.iter().map(move |&(i, p)| Level::Probability(b, i, p))),
    )
}

impl<'a> Level<'a> {
    pub(super) fn get(self, point: &LinePoint) -> Option<(f64, f64)> {
        match self {
            Self::Single => point.interval,
            Self::Probability(b, i, _) => b.bounds_at(i, point.alpha.slot).flatten(),
        }
    }

    pub(super) fn bounds(self, point: &LinePoint) -> (f64, f64) {
        self.get(point).expect("complete ribbon run")
    }

    pub(super) fn runs(self, group: &'a LineGroup) -> impl Iterator<Item = &'a [LinePoint]> + 'a {
        group
            .runs()
            .flat_map(move |run| run.split(move |point| self.get(point).is_none()))
            .filter(|part| part.len() >= 2)
    }
}

pub(super) struct Projector<'a> {
    order: AxisOrder,
    projection: &'a Projection,
    bands: Option<&'a IntervalBands>,
    levels: &'a [(usize, f64)],
    sources: Option<IntervalSources<'a>>,
}

impl<'a> Projector<'a> {
    pub(super) fn new(
        chart: &'a PlotDescription,
        layout: &'a Layout,
        context: &PlotMeasureContext<'_, '_>,
        levels: &'a [(usize, f64)],
    ) -> Result<Self> {
        Ok(Self {
            order: chart.payload.axis_order,
            projection: &layout.projection,
            bands: chart.line_band_levels(),
            levels,
            sources: crate::orchestrator::science::picked_intervals(context, chart)?,
        })
    }

    pub(super) fn project(
        &self,
        group: &LineGroup,
        style: &FillStyle,
        marks: &mut Vec<LineMark>,
    ) -> Result<()> {
        for level in levels(self.bands, self.levels) {
            let mut pieces = Vec::new();
            let mut slots = Vec::new();
            for run in level.runs(group) {
                let start = pieces.len();
                self.project_run(level, run, &mut pieces)?;
                if pieces.len() > start && self.sources.is_some() {
                    reserve_source(&mut slots, run.len())?;
                    slots.extend(run.iter().map(|point| point.alpha.slot));
                }
            }
            if pieces.is_empty() {
                continue;
            }
            let (member_key, members) = match level {
                Level::Single => (None, None),
                Level::Probability(_, index, p) => {
                    let mut key = MemberKey::level(crate::data::RawKey::Float(p))?;
                    if let Some(group) = &group.key {
                        key = key.group(group.clone());
                    }
                    let members = self
                        .sources
                        .as_ref()
                        .map(|s| s.shared(index, &slots))
                        .transpose()?;
                    (Some(key), members)
                }
            };
            reserve_source(marks, pieces.len())?;
            marks.extend(pieces.into_iter().map(|polygon| LineMark::Ribbon {
                polygon,
                style: style.clone(),
                group_key: group.key.clone(),
                member_key: member_key.clone().map(Box::new),
                members: members.clone(),
                member_rows: None,
            }));
        }
        Ok(())
    }

    fn project_run(
        &self,
        level: Level<'_>,
        run: &[LinePoint],
        pieces: &mut Vec<Vec<Point2D>>,
    ) -> Result<()> {
        let count = run
            .len()
            .checked_mul(2)
            .ok_or_else(|| Error::Render("line ribbon point count overflow".into()))?;
        let order = self.order;
        let projection = self.projection;
        let predictor = |point: &LinePoint| order.pair([point.x, point.y])[0];
        let edge = |point: &LinePoint, value| order.pair([predictor(point), value]);
        let project = |[x, y]: [f64; 2]| -> Result<Point2D> {
            let (px, py) = projection.try_project(x, y)?;
            Ok(Point2D::new(px, py))
        };
        if !projection.x_breaks().is_empty() || !projection.y_breaks().is_empty() {
            let mut face = Vec::new();
            reserve_source(&mut face, count)?;
            for point in run {
                crate::operation::check()?;
                face.push(edge(point, level.bounds(point).1));
            }
            for point in run.iter().rev() {
                face.push(edge(point, level.bounds(point).0));
            }
            for part in crate::coordinates::scale::split_polygon_by_breaks(
                face,
                projection.x_breaks(),
                projection.y_breaks(),
            )? {
                push_source(pieces, collect_source(part.into_iter().map(project))?)?;
            }
            return Ok(());
        }
        let mut polygon = Vec::new();
        reserve_source(&mut polygon, count)?;
        let mut has_area = false;
        for point in run {
            crate::operation::check()?;
            let (lower, upper) = level.bounds(point);
            has_area |= lower < upper;
            polygon.push(project(edge(point, upper))?);
        }
        let last = run.len() - 1;
        let (axis, pixels) = order.span(0, &polygon[0], &polygon[last]);
        let ends = (predictor(&run[0]), predictor(&run[last]));
        projection.validate_span(
            axis,
            ends,
            pixels,
            has_area && ends.0 < ends.1,
            "line ribbon polygon width",
        )?;
        for (i, point) in run.iter().enumerate().rev() {
            let (lower, upper) = level.bounds(point);
            let projected = project(edge(point, lower))?;
            let (axis, pixels) = order.span(1, &projected, &polygon[i]);
            projection.validate_span(
                axis,
                (lower, upper),
                pixels,
                lower < upper,
                "line ribbon polygon",
            )?;
            polygon.push(projected);
        }
        push_source(pieces, polygon)
    }
}
