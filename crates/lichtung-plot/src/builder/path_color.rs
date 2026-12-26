//! Path stroke domains. All indices in this module address the original
//! declaration (before the renderer gathers a facet or reorders series).
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, push_source, sort_source_by},
        DataColumn, DataRole, DomainSlot,
    },
    plots::{GapPolicy, PlotKind},
    scales::{ColorChannel, PathColor, ScaleChannel},
    Error, Plot, Result,
};
use std::collections::{HashMap, HashSet};

impl<K: crate::kind::PathStroke> Plot<K> {
    /// Set stroke colors at vertices or on ordered connections. Does not affect markers.
    #[must_use]
    pub fn line_color(mut self, channel: PathColor) -> Self {
        self.description.payload_mut().path_color = Some(channel);
        self.description.renew_role(DataRole::LineColor);
        self.description.renew_domain(DomainSlot::Segments);
        self.description.capture_color_reference();
        self
    }
    /// Restore the series or neutral path stroke.
    #[must_use]
    pub fn clear_line_color(mut self) -> Self {
        self.description.payload_mut().path_color = None;
        self.description.renew_role(DataRole::LineColor);
        self
    }
    /// Read the unprojected declaration and its alignment.
    #[must_use]
    pub fn get_line_color(&self) -> Option<&PathColor> {
        self.description.payload.path_color.as_ref()
    }

    /// Original ordered slot pairs in compact segment input order.
    pub fn line_segments(&self) -> Result<Vec<[usize; 2]>> {
        let chart = &self.description;
        collect_source(
            chart
                .path_pairs()?
                .into_iter()
                .map(|pair| Ok(pair.map(|slot| chart.observation_slot(slot)))),
        )
    }
}

fn present(column: DataColumn<'_>, i: usize) -> bool {
    match column {
        DataColumn::Numeric(v) => v.get(i).flatten().is_some_and(f64::is_finite),
        _ => column.exact_temporal_at(i).flatten().is_some(),
    }
}
impl PlotDescription {
    pub(crate) fn primary_color_spec(&self) -> Option<&ColorChannel> {
        self.payload
            .path_color
            .as_ref()
            .map(PathColor::channel)
            .or_else(|| self.point_color_spec())
    }
    pub(crate) fn primary_color_channel(&self) -> ScaleChannel {
        if self.payload.path_color.is_some() {
            ScaleChannel::LineColor
        } else {
            ScaleChannel::PointColor
        }
    }

    pub(crate) fn path_pairs(&self) -> Result<Vec<[usize; 2]>> {
        let Some((x, y)) = self.x_data_column().zip(self.y_data_column()) else {
            return Err(Error::Data(
                "line_color requires observation coordinates".into(),
            ));
        };
        let facet = self.facet_spec();
        let (hue, group) = self.line_group_columns();
        let keys = [
            facet.and_then(crate::layout::FacetSpec::row_values),
            facet.and_then(crate::layout::FacetSpec::column_values),
            facet.and_then(crate::layout::FacetSpec::wrap_values),
            hue,
            group,
        ];
        let mut groups = HashMap::<_, Vec<usize>>::new();
        for row in 0..self.row_count() {
            crate::operation::check()?;
            let key = keys.map(|key| key.and_then(|v| v.key_at(row)));
            push_source(groups.entry(key).or_default(), row)?;
        }
        let mut pairs = Vec::new();
        for rows in groups.values_mut() {
            if self.kind() == PlotKind::Line {
                sort_source_by(rows, |&a, &b| match x {
                    DataColumn::Numeric(values) => values
                        .get(a)
                        .flatten()
                        .partial_cmp(&values.get(b).flatten())
                        .unwrap_or(std::cmp::Ordering::Equal),
                    _ => x.exact_temporal_at(a).cmp(&x.exact_temporal_at(b)),
                })?;
            }
            let mut previous = None;
            for &i in rows.iter() {
                if !present(x, i) || !present(y, i) {
                    if self.gaps != GapPolicy::Connect {
                        previous = None;
                    }
                    continue;
                }
                if let Some(start) = previous.replace(i) {
                    push_source(&mut pairs, [start, i])?;
                }
            }
        }
        sort_source_by(&mut pairs, |a, b| {
            self.observation_slot(a[0])
                .cmp(&self.observation_slot(b[0]))
        })?;
        Ok(pairs)
    }

    // Long tables can retain the coordinate row domain by leaving terminal and
    // missing rows null. A non-null unused entry is an error, never discarded.
    pub(crate) fn path_color_indices(&self) -> Result<Vec<([usize; 2], usize)>> {
        let Some(input) = self.payload.path_color.as_ref() else {
            return Ok(Vec::new());
        };
        let n = self.row_count();
        let channel = input.channel();
        let size = match channel {
            ColorChannel::Numeric { values, .. } => Some(values.len()),
            ColorChannel::Categorical(v) => Some(v.len()),
            ColorChannel::Literal(v) => Some(v.len()),
            ColorChannel::Fixed(_) => None,
            ColorChannel::Components { .. } => {
                return Err(Error::Data(
                    "line_color supports literal, scalar or category inputs".into(),
                ))
            }
        };
        let segments = matches!(input, PathColor::Segments(_));
        let pairs = if segments {
            self.path_pairs()?
        } else {
            Vec::new()
        };
        let expected = if segments { pairs.len() } else { n };
        let aligned = segments && size == Some(n);
        if aligned {
            let starts: HashSet<_> = pairs.iter().map(|p| p[0]).collect();
            for i in 0..n {
                crate::operation::check()?;
                if !starts.contains(&i)
                    && match channel {
                        ColorChannel::Numeric { values, .. } => values.get(i).flatten().is_some(),
                        ColorChannel::Categorical(v) => v.key_at(i).is_some(),
                        _ => true,
                    }
                {
                    return Err(Error::Data(format!("line_color: no outgoing segment at slot {}; expected {expected} segment values or null at unused rows",self.observation_slot(i)).into()));
                }
            }
        } else if let Some(actual) = size.filter(|&len| len != expected) {
            return Err(Error::Data(
                format!(
                    "line_color length {actual}, expected {expected} {}",
                    if segments { "segments" } else { "vertices" }
                )
                .into(),
            ));
        }
        collect_source(
            pairs
                .into_iter()
                .enumerate()
                .map(|(i, p)| Ok((p, if aligned { p[0] } else { i }))),
        )
    }

    pub(crate) fn path_color_rows(&self, rows: Option<&[usize]>) -> Result<Option<Vec<usize>>> {
        if !matches!(&self.payload.path_color, Some(PathColor::Segments(_))) {
            return Ok(None);
        }
        let active = rows.map(|r| r.iter().copied().collect::<HashSet<_>>());
        Ok(Some(collect_source(
            self.path_color_indices()?
                .into_iter()
                .filter_map(|(pair, i)| {
                    active
                        .as_ref()
                        .is_none_or(|set| pair.iter().all(|s| set.contains(s)))
                        .then_some(Ok(i))
                }),
        )?))
    }
}
