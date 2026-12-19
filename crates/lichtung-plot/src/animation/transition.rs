//! Match original observations before projecting them. Generated frames are
//! operation-local descriptions and never replace configured occurrences.
use super::{at_frame, FrameItem, Frames, TimedOutput};
use crate::{
    builder::PlotDescription,
    data::{source::collect_source, SourceRows},
    input::{AxisValues, PlotInput},
    orchestrator::root::RootSource,
    Error, NumericValues, Result,
};
use std::{sync::Arc, time::Duration};

/// How to move between adjacent configured figures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transition {
    /// Show each occurrence for its entire duration.
    #[default]
    Cut,
    /// Insert `steps` intermediate positions, splitting each outgoing duration.
    /// Requires positive steps and matching source-row IDs on numeric Scatter
    /// or Line figures. The final occurrence keeps its full duration.
    Linear {
        /// Number of intermediate frames per adjacent pair.
        steps: u16,
    },
}

impl Transition {
    pub(crate) fn parts(self) -> Result<u32> {
        match self {
            Self::Cut => Ok(1),
            Self::Linear { steps: 0 } => Err(Error::Data(
                "linear transition requires positive steps".into(),
            )),
            Self::Linear { steps } => Ok(u32::from(steps) + 1),
        }
    }
}

impl Frames {
    /// Configure the transition between successive figures. Scientific
    /// compatibility is checked when preparing the complete sequence.
    #[must_use]
    pub fn transition(mut self, transition: Transition) -> Self {
        self.transition = transition;
        self
    }

    /// Inspect the transition without generating intermediate frames.
    #[must_use]
    pub const fn get_transition(&self) -> Transition {
        self.transition
    }

    fn visit_segments(
        &self,
        mut visit: impl FnMut(Segment<'_>, Duration) -> Result<()>,
    ) -> Result<PlotDescription> {
        let parts = self.transition.parts()?;
        let sources = collect_source(self.items.iter().enumerate().map(|(index, item)| {
            if let FrameItem::Configured(frame) = &item.item {
                if let RootSource::Plot(plot) = frame.root() {
                    return Ok(RootSource::Plot(plot));
                }
            }
            let reason = "linear transition requires configured numeric plots; use cut for frozen scenes or composite figures";
            at_frame(index, Err(Error::Data(reason.into())))
        }))?;
        let measured = super::measurements::prepare(&sources, self.domains)?;
        let plots = collect_source(measured.iter().map(|root| match root.source() {
            RootSource::Plot(plot) => Ok(plot),
            RootSource::Canvas(_) => unreachable!("linear plots"),
        }))?;
        for (index, pair) in plots.windows(2).enumerate() {
            let duration = self.items[index].item.duration();
            if (duration / parts).is_zero() {
                return at_frame(
                    index,
                    Err(Error::Data(
                        "linear transition cannot divide the duration into positive nanoseconds"
                            .into(),
                    )),
                );
            }
            let segment = at_frame(index, Segment::new(pair[0], pair[1]).map_err(|e| {
                e.with_prefix(&format!(
                    "linear transition to frame index {}; use cut for incompatible observations", index + 1
                ))
            }))?;
            visit(segment, duration)?;
        }
        plots.last().copied().cloned().ok_or_else(|| {
            Error::Data("linear transition requires at least one configured plot".into())
        })
    }

    pub(crate) fn check_transition(&self) -> Result<()> {
        if self.transition != Transition::Cut {
            self.visit_segments(|_, _| Ok(()))?;
        }
        Ok(())
    }

    pub(super) fn linear(&self) -> Result<Vec<TimedOutput>> {
        let parts = self.transition.parts()?;
        crate::orchestrator::RenderStack::NativeRoot.check()?;
        let mut positions = Vec::new();
        let mut durations = Vec::new();
        let last = self.visit_segments(|segment, duration| {
            let span = duration / parts;
            // Distribute indivisible nanoseconds while preserving the exact total.
            let extra = duration.as_nanos() % u128::from(parts);
            for part in 0..parts {
                crate::operation::check()?;
                positions.push(if part == 0 {
                    segment.plot.clone()
                } else {
                    segment.position(f64::from(part) / f64::from(parts))?
                });
                durations.push(span + Duration::from_nanos(u64::from(u128::from(part) < extra)));
            }
            Ok(())
        })?;
        positions.push(last);
        durations.push(
            self.items
                .last()
                .expect("nonempty sequence")
                .item
                .duration(),
        );
        let sources = collect_source(positions.iter().map(|plot| Ok(RootSource::Plot(plot))))?;
        let images = super::layout::render_measured(&sources, self.domains, self.layout)?;
        Ok(images
            .into_iter()
            .zip(durations)
            .map(|(output, duration)| TimedOutput { output, duration })
            .collect())
    }
}

fn rows(plot: &PlotDescription) -> Result<&SourceRows> {
    plot.configured_source_rows()?.ok_or_else(|| {
        Error::Data("linear transition requires explicit source_rows identities".into())
    })
}

fn coordinates(plot: &PlotDescription) -> Result<[&NumericValues; 2]> {
    let data = &plot.payload;
    if plot.has_facets()
        || !data.insets.is_empty()
        || !data.added_layers.is_empty()
        || !data.point_layers.is_empty()
        || data.line_band.is_some()
        || !data.primary_present
        || !plot.secondary_axes_spec().is_empty()
        || data.point_labels.is_some()
        || plot.point_size_spec().is_some()
        || plot.line_width_spec().is_some()
        || data.point_color.is_some()
        || data.alpha != crate::alpha::AlphaInputs::default()
        || !data.element_overrides.is_empty()
    {
        return Err(Error::Data("linear transition requires a single primary layer without mapped styles, bounds or local edits".into()));
    }
    match plot.input_ref() {
        PlotInput::Scatter {
            x: AxisValues::Numeric(x),
            y: AxisValues::Numeric(y),
        }
        | PlotInput::Line {
            x: AxisValues::Numeric(x),
            y: AxisValues::Numeric(y),
        } => Ok([x, y]),
        _ => Err(Error::Data(
            "linear transition needs numeric Scatter or Line positions".into(),
        )),
    }
}

struct Segment<'a> {
    plot: &'a PlotDescription,
    start: [&'a NumericValues; 2],
    end: [NumericValues; 2],
}

impl<'a> Segment<'a> {
    fn new(first_plot: &'a PlotDescription, last_plot: &PlotDescription) -> Result<Self> {
        let start = coordinates(first_plot)?;
        let finish = coordinates(last_plot)?;
        if first_plot.kind() != last_plot.kind()
            || first_plot.payload.axis_order != last_plot.payload.axis_order
            || first_plot.coordinates_spec() != last_plot.coordinates_spec()
            || first_plot
                .payload
                .axes
                .iter()
                .zip(&last_plot.payload.axes)
                .any(|(x, y)| x.scale != y.scale || x.reversed != y.reversed)
            || first_plot.payload.series_key != last_plot.payload.series_key
            || first_plot.primary_visible_spec() != last_plot.primary_visible_spec()
        {
            return Err(Error::Data(
                "incompatible layer or coordinate system".into(),
            ));
        }
        let (left, right) = (rows(first_plot)?, rows(last_plot)?);
        if left.len() != right.len() {
            return Err(Error::Data("source_rows membership changed".into()));
        }
        let order = collect_source(left.iter().enumerate().map(|(i, id)| {
            let j = right
                .slot(id)
                .ok_or_else(|| Error::Data(format!("missing source_rows identity {id}").into()))?;
            for (first, last) in [
                (&first_plot.payload.series, &last_plot.payload.series),
                (&first_plot.payload.hue, &last_plot.payload.hue),
                (&first_plot.payload.group, &last_plot.payload.group),
            ] {
                match (first, last) {
                    (None, None) => {}
                    (Some(u), Some(v))
                        if u.len() == left.len()
                            && v.len() == right.len()
                            && u.original_field() == v.original_field()
                            && u.key_at(i) == v.key_at(j) => {}
                    _ => {
                        return Err(Error::Data(
                            format!("series changed for source_rows identity {id}").into(),
                        ))
                    }
                }
            }
            Ok(j)
        }))?;
        if finish.iter().any(|column| column.len() != right.len()) {
            return Err(Error::Data(
                "end positions must align with source_rows".into(),
            ));
        }
        let endpoint = |side: usize| -> Result<NumericValues> {
            let values = finish[side].select(&order)?;
            match (start[side].get_unit(), values.get_unit()) {
                (Some(target), Some(source)) => values.convert_measurements(source, target),
                (None, None) => Ok(values),
                _ => Err(Error::Data(
                    "both endpoints must have a known measurement unit or both be unitless".into(),
                )),
            }
            .map_err(|e| e.with_prefix(["x axis", "y axis"][side]))
        };
        let end = [endpoint(0)?, endpoint(1)?];
        for (role, (x, y)) in ["x", "y"].into_iter().zip(start.into_iter().zip(&end)) {
            if x.len() != left.len() || y.len() != left.len() || x.raw_field() != y.raw_field() {
                return Err(Error::Data(
                    format!("{role} field or row alignment changed").into(),
                ));
            }
            for (id, (u, v)) in left.iter().zip(x.iter().zip(y.iter())) {
                crate::operation::check()?;
                if !matches!((u,v), (Some(p),Some(q)) if p.is_finite() && q.is_finite()) {
                    return Err(Error::Data(
                        format!("missing or nonfinite {role} at source_rows identity {id}").into(),
                    ));
                }
            }
        }
        if matches!(first_plot.input_ref(), PlotInput::Line { .. }) {
            check_line_order(first_plot, start[0], &end[0], left)?;
        }
        Ok(Self {
            plot: first_plot,
            start,
            end,
        })
    }

    fn position(&self, t: f64) -> Result<PlotDescription> {
        let interpolate = |side: usize| {
            let start = self.start[side];
            let points = collect_source(start.iter().zip(self.end[side].iter()).map(|(a, b)| {
                let (a, b) = (a.expect("finite"), b.expect("finite"));
                Ok(if a.to_bits() == b.to_bits() {
                    a
                } else if a.is_sign_positive() == b.is_sign_positive() {
                    (b - a).mul_add(t, a)
                } else {
                    a.mul_add(1. - t, b * t)
                })
            }))?;
            let mut result = NumericValues::new(start.raw_name(), points);
            if let Some(unit) = start.get_unit() {
                result = result.unit(unit)?;
            }
            if let Some(key) = start.field_key() {
                result = result.with_field_key(key.clone(), start.name());
            }
            Ok::<_, Error>(AxisValues::Numeric(result))
        };
        let mut plot = self.plot.clone();
        let (x, y) = (interpolate(0)?, interpolate(1)?);
        plot.payload_mut().input = Arc::new(match self.plot.input_ref() {
            PlotInput::Line { .. } => PlotInput::Line { x, y },
            _ => PlotInput::Scatter { x, y },
        });
        Ok(plot)
    }
}

// A line joins consecutive x values within a series. Row order may change,
// but swapping the x order of two identities changes the connected path.
fn check_line_order(
    plot: &PlotDescription,
    start: &NumericValues,
    end: &NumericValues,
    ids: &SourceRows,
) -> Result<()> {
    let mut order = collect_source(
        start
            .iter()
            .enumerate()
            .map(|(i, x)| Ok((i, x.expect("finite")))),
    )?;
    crate::data::source::sort_source_by(&mut order, |a, b| a.1.total_cmp(&b.1))?;
    let mut previous = std::collections::HashMap::new();
    for (i, x) in order {
        crate::operation::check()?;
        let (hue, group) = plot.line_group_columns();
        let key = [hue, group].map(|field| field.and_then(|v| v.key_at(i)));
        let y = end.get(i).flatten().expect("finite");
        if previous
            .insert(key, (x, y))
            .is_some_and(|(u, v)| u >= x || v >= y)
        {
            return Err(Error::Data(
                format!(
                    "line topology changed at source_rows identity {}",
                    ids.as_slice()[i]
                )
                .into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::tests::{scatter, FEB, JAN},
        Plot,
    };

    #[test]
    fn linear_pairs_source_ids_and_splits_only_outgoing_durations() -> Result<()> {
        use crate::recipe::RecipeDocument;
        let a = scatter(0.).source_rows(SourceRows::new([10, 20])?);
        let b = Plot::scatter(
            NumericValues::new("x", [13., 10.]),
            NumericValues::new("y", [16., 10.]),
        )
        .source_rows(SourceRows::new([20, 10])?);
        let segment = Segment::new(a.description(), b.description())?;
        let mid = segment.position(0.5)?;
        let [x, y] = coordinates(&mid)?;
        assert_eq!(x, &NumericValues::new("x", [5., 7.]));
        assert_eq!(y, &NumericValues::new("y", [5., 9.]));
        let frames = Frames::from_figures([(&a, Duration::from_nanos(11)), (&b, FEB)])?
            .transition(Transition::Linear { steps: 2 });
        let mut bindings = crate::recipe::Bindings::new();
        for (index, plot) in [a.description(), b.description()].into_iter().enumerate() {
            let [x, y] = coordinates(plot)?;
            bindings = bindings
                .bind(format!("frame_{index}_x"), x.clone())?
                .bind(format!("frame_{index}_y"), y.clone())?
                .bind(format!("frame_{index}_source_rows"), rows(plot)?.clone())?;
        }
        let RecipeDocument::Frames(restored) =
            frames.get_recipe()?.build_document_with(&bindings)?
        else {
            panic!()
        };
        assert_eq!(restored.get_transition(), frames.get_transition());
        assert_eq!(restored.len(), 2);
        let rendered = restored.render()?;
        assert_eq!(
            rendered
                .iter()
                .map(|f| f.duration().as_nanos())
                .collect::<Vec<_>>(),
            [4, 4, 3, FEB.as_nanos()]
        );
        assert!(Frames::from_outputs(rendered)
            .transition(Transition::Linear { steps: 1 })
            .render()
            .is_err());
        Ok(())
    }

    #[test]
    fn linear_rejects_unmatched_members_topology_and_indivisible_time() -> Result<()> {
        let line = |ids| -> Result<_> {
            Ok(Plot::line(
                NumericValues::new("x", [1., 2.]),
                NumericValues::new("y", [3., 4.]),
            )
            .source_rows(SourceRows::new(ids)?))
        };
        let a = line([4, 7])?;
        let pair = |ids, duration, steps| -> Result<_> {
            Frames::from_figures([(&a, duration), (&line(ids)?, FEB)])?
                .transition(Transition::Linear { steps })
                .render()
        };
        for (ids, text) in [([4, 8], "identity 7"), ([7, 4], "topology")] {
            let message = pair(ids, JAN, 1).unwrap_err().to_string();
            assert!(
                message.contains(text)
                    && message.contains("frame index 0")
                    && message.contains("frame index 1"),
                "{message}"
            );
        }
        assert!(pair([4, 7], Duration::from_nanos(1), 1).is_err());
        assert!(pair([4, 7], JAN, 0).is_err());
        let unbounded = line([4, 7])?;
        let invalid = unbounded.clone().source_rows(SourceRows::new([4])?);
        assert!(Frames::from_figures([(&unbounded, JAN), (&invalid, FEB)])?
            .transition(Transition::Linear { steps: 1 })
            .render()
            .is_err());
        let bare = scatter(0.);
        assert!(Frames::from_figures([(&bare, JAN), (&bare, FEB)])?
            .transition(Transition::Linear { steps: 1 })
            .render()
            .is_err());
        Ok(())
    }
}
