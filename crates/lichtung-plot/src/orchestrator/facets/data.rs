//! Facet selector construction, row extraction, and anchor validation.

use crate::Error;

use crate::builder::PlotDescription;
use crate::layout::FacetCell;
use crate::orchestrator::registration::{select_rows, RowSelection};
use crate::orchestrator::root::GridSlot;
use crate::spec::PlotKind;

pub(super) fn fields<'a>(
    source: &'a PlotDescription,
    cell: &'a FacetCell,
) -> Vec<(&'static str, &'a crate::CategoryValues, &'a str)> {
    let (row, column, wrap, _) = source.facet_columns();
    let levels = if let Some((row, column)) = cell.prepared_grid() {
        vec![row, column]
    } else {
        vec![cell.prepared_single().expect("single facet selector")]
    };
    [row, column, wrap]
        .into_iter()
        .flatten()
        .zip(levels)
        .map(|(key, level)| {
            let crate::data::DataColumn::Category(values) =
                source.data_column(key).expect("validated facet column")
            else {
                unreachable!("categorical facet")
            };
            (key, values, level)
        })
        .collect()
}

// Renderer tokens are private to one binding operation. Name every batch
// from the original fields and keys of this nonempty row partition instead.
pub(super) fn render_scope(source: &PlotDescription, rows: &RowSelection) -> Result<String, Error> {
    fn describe(key: crate::data::RawKey) -> String {
        match key {
            crate::data::RawKey::String(value)
                if !value.starts_with('#')
                    && !value.contains([',', '=', '"'])
                    && !value.contains(char::is_control) =>
            {
                value
            }
            key => format!("#{}", crate::labels::format_raw_key_identity(&key)),
        }
    }

    let slot = rows
        .selected()
        .and_then(|(slots, _)| slots.first())
        .ok_or_else(|| Error::Render("facet scope requires an observed input slot".into()))?;
    let spec = source.facet_spec().expect("faceted source");
    let mut scope = String::from("facet ");
    for (index, values) in spec.values().enumerate() {
        let variable = describe(values.original_field());
        let level = describe(
            values
                .key_at(*slot)
                .ok_or_else(|| Error::Render("facet scope has no original level".into()))?,
        );
        let length = variable
            .len()
            .checked_add(level.len())
            .and_then(|length| length.checked_add(3))
            .ok_or_else(|| Error::Render("facet scope length overflow".into()))?;
        crate::data::source::reserve_source_string(&mut scope, length)?;
        if index != 0 {
            scope.push_str(", ");
        }
        scope.push_str(&variable);
        scope.push('=');
        scope.push_str(&level);
    }
    Ok(scope)
}

pub(super) struct Partition {
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) panels: Vec<(GridSlot, FacetCell, RowSelection)>,
}

fn dimensions(spec: &crate::layout::FacetSpec) -> Result<(usize, usize), Error> {
    let wrap = spec.wrap_values();
    let row = spec.row_values();
    let column = spec.column_values();
    let (rows, columns) = if let Some(values) = wrap {
        let count = values.levels().len();
        let columns = spec.wrap_columns().expect("wrap width");
        (count.div_ceil(columns), count.min(columns))
    } else {
        (
            row.map_or(1, |v| v.levels().len()),
            column.map_or(1, |v| v.levels().len()),
        )
    };
    if rows == 0 || columns == 0 {
        return Err(Error::Data(
            "faceting requires at least one observed level".into(),
        ));
    }
    let count = rows
        .checked_mul(columns)
        .ok_or_else(|| Error::Render("facet cell count overflow".into()))?;
    if row.is_some() && column.is_some() && spec.get_empty() == crate::layout::FacetEmpty::Keep {
        super::empty::check_capacity(count)?;
    }

    Ok((rows, columns))
}

/// A category dictionary is in first-observation order. Its codes locate
/// declared grid slots, including the holes between observed pairs. Only
/// occupied slots need a producer or storage for source rows.
pub(super) fn partition(plot: &PlotDescription) -> Result<Partition, Error> {
    use crate::data::source::{collect_source, copy_source_string, reserve_source, sort_source_by};

    let spec = plot.facet_spec().expect("faceted source");
    let diagnostic_rows = plot.configured_source_rows()?;
    plot.resolve_axis_label_domain(
        "facet variables",
        spec.values().map(crate::CategoryValues::name),
    )?;
    let wrap = spec.wrap_values();
    let row = spec.row_values();
    let column = spec.column_values();
    for (field, domain) in [
        (wrap, "facet levels"),
        (row, "facet levels for \"__facet_row\""),
        (column, "facet levels for \"__facet_column\""),
    ] {
        let Some(field) = field else { continue };
        if field.len() != plot.row_count() {
            return Err(Error::Data(
                format!(
                    "facet column {:?} has {} values for {} rows",
                    field.name(),
                    field.len(),
                    plot.row_count()
                )
                .into(),
            ));
        }
        if field.has_nulls() {
            for slot in 0..field.len() {
                crate::operation::check()?;
                let id = diagnostic_rows.map_or(slot, |rows| rows.as_slice()[slot]);
                crate::data::strict_category_at(field, slot, id, "facet")?;
            }
        }
        plot.resolve_axis_label_domain(domain, field.levels().iter().map(String::as_str))?;
    }
    let (rows, columns) = dimensions(spec)?;
    let [row_ranks, column_ranks] = spec.display_ranks();
    let rank = |v: &crate::CategoryValues, slot, ranks: Option<&[usize]>| {
        let code = v.level_index(slot).expect("validated facet value");
        ranks.map_or(code, |ranks| ranks[code])
    };
    let mut groups = std::collections::HashMap::<usize, Vec<usize>>::new();
    for slot in 0..plot.row_count() {
        if slot.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        let index = match wrap {
            Some(values) => rank(values, slot, column_ranks),
            None => {
                row.map_or(0, |v| rank(v, slot, row_ranks)) * columns
                    + column.map_or(0, |v| rank(v, slot, column_ranks))
            }
        };
        groups
            .try_reserve(1)
            .map_err(|err| Error::Render(format!("facet partitions: {err}").into()))?;
        let slots = groups.entry(index).or_default();
        if slots.len() == slots.capacity() {
            let additional = slots.len().max(1);
            reserve_source(slots, additional)?;
        }
        slots.push(slot);
    }
    let mut panels = collect_source(groups.into_iter().map(|(index, slots)| {
        let text = |values: &crate::CategoryValues| {
            copy_source_string(crate::data::strict_category_at(
                values, slots[0], slots[0], "facet",
            )?)
        };
        let cell = match (row, column, wrap) {
            (Some(r), Some(c), _) => FacetCell::grid(text(r)?, text(c)?),
            (Some(v), _, _) | (_, Some(v), _) | (_, _, Some(v)) => FacetCell::single(text(v)?),
            _ => unreachable!("faceted source"),
        };
        Ok((GridSlot(index), cell, select_rows(plot, slots)?))
    }))?;
    sort_source_by(&mut panels, |(a, ..), (b, ..)| a.0.cmp(&b.0))?;
    Ok(Partition {
        rows,
        columns,
        panels,
    })
}

#[expect(
    clippy::type_complexity,
    reason = "the original parent scans return their owning group and pair results directly for publication at the guide boundary"
)]
pub(super) fn parent_orders(
    source: &PlotDescription,
    kind: PlotKind,
) -> Result<
    (
        Option<Vec<String>>,
        Option<Vec<crate::data::CollectivePair>>,
        Option<Vec<String>>,
    ),
    Error,
> {
    let source_rows = source.configured_source_rows()?;
    let mut collectives = None;
    let mut groups = None;
    let mut hues = None;
    let independent_collectives = matches!(
        kind,
        PlotKind::Histogram
            | PlotKind::Density
            | PlotKind::Ecdf
            | PlotKind::Rugplot
            | PlotKind::Eventplot
            | PlotKind::Dotplot
            | PlotKind::Timeline
            | PlotKind::DataEllipse
            | PlotKind::CovarianceEllipse
            | PlotKind::Ohlc
            | PlotKind::Line
            | PlotKind::Horizon
            | PlotKind::Area
            | PlotKind::Ribbon
            | PlotKind::FillBetween
            | PlotKind::Stem
            | PlotKind::Errorbar
            | PlotKind::Strip
            | PlotKind::PartialDependence
            | PlotKind::SummaryLine
            | PlotKind::Interaction
    ) || matches!(kind, PlotKind::LinePath | PlotKind::Step)
        && source.line_path_style_spec() == crate::plots::LinePathStyle::Hue;
    if independent_collectives {
        let channels =
            crate::data::observed_source_collectives(source, "facet collective channels")?;
        groups = source
            .group_col()
            .is_some()
            .then_some(channels.group_levels);
        hues = source.hue_col().is_some().then_some(channels.hue_levels);
        collectives = Some(channels.identities);
    } else if let Some(group_column) = source.group_col() {
        let column = source.data_column(group_column).ok_or_else(|| {
            Error::Data(format!("unknown semantic value {group_column:?}").into())
        })?;
        let crate::data::DataColumn::Category(values) = column else {
            return Err(Error::Data(
                format!(
                    "facet graphical group: value {:?} must be categorical",
                    column.name()
                )
                .into(),
            ));
        };
        let levels = stable_levels(crate::data::strict_source_strings(
            values,
            source_rows,
            "facet graphical group",
        )?);
        groups = Some(levels);
    }
    if kind == PlotKind::Trajectory {
        if let Some(x_column) = source.x_col() {
            let column = source
                .data_column(x_column)
                .ok_or_else(|| Error::Data(format!("unknown semantic value {x_column:?}").into()))
                .map_err(|error| {
                    Error::Data(format!("trajectory: column {x_column:?}: {error}").into())
                })?;
            if !column.is_numeric() && !column.is_temporal() {
                let crate::data::DataColumn::Category(values) = column else {
                    return Err(Error::Data(
                        format!("trajectory: value {:?} must be categorical", column.name()).into(),
                    ));
                };
                let _ = stable_levels(crate::data::strict_source_normalized_strings(
                    values,
                    source_rows,
                    "trajectory",
                    "condition",
                )?);
            }
        }
    }
    Ok((groups, collectives, hues))
}

pub(super) fn validate_significance_facet_anchors(
    plot: &PlotDescription,
    panels: &[(GridSlot, FacetCell, RowSelection)],
) -> Result<(), Error> {
    if plot.significance_annotations().is_empty() {
        return Ok(());
    }
    let dimensions = panels.first().map_or(0, |(_, cell, _)| cell.dimensions());
    let mut observed = std::collections::HashSet::new();
    observed
        .try_reserve(panels.len())
        .map_err(|error| Error::Render(format!("facet anchor index: {error}").into()))?;
    for (_, _, rows) in panels {
        crate::operation::check()?;
        observed.insert(
            rows.original_cell(plot)
                .ok_or_else(|| Error::Render("facet anchor has no original key".into()))?,
        );
    }
    for annotation in plot.significance_annotations() {
        let Some(cell) = annotation.facet_cell() else {
            return Err(Error::Render(
                "faceted significance annotation must identify one FacetCell; annotations are never replicated across facets".into(),
            ));
        };
        cell.require_raw_levels("significance")?;
        if cell.dimensions() != dimensions {
            return Err(Error::Render(
                "significance FacetCell shape does not match the configured facet layout".into(),
            ));
        }
        if !observed.contains(cell) {
            return Err(Error::Render(
                "faceted significance annotation does not identify an observed facet panel".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn stable_levels(values: Vec<String>) -> Vec<String> {
    let mut levels = Vec::new();
    for value in values {
        if !levels.contains(&value) {
            levels.push(value);
        }
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Plot;

    #[test]
    fn source_facet_extraction_preserves_sparse_slots_and_selected_diagnostic_rows() {
        let source = Plot::scatter(
            crate::NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            crate::NumericValues::new("y", [3.0, 2.0, 1.0, 0.0]),
        )
        .source_rows(crate::data::SourceRows::new([91, 700, 9001, 32]).unwrap())
        .facet(
            crate::layout::FacetSpec::grid(
                crate::CategoryValues::new("row", ["B", "A", "B", "A"]).unwrap(),
                crate::CategoryValues::new("column", ["C", "D", "C", "D"]).unwrap(),
            )
            .unwrap(),
        );
        let Partition {
            rows,
            columns,
            panels,
        } = partition(source.description()).unwrap();
        assert_eq!((rows, columns), (2, 2));
        assert_eq!(panels.len(), 2);
        assert_eq!(
            (
                panels[0].0 .0,
                panels[0].0 .0 / columns,
                panels[0].0 .0 % columns
            ),
            (0, 0, 0)
        );
        assert_eq!(
            (
                panels[1].0 .0,
                panels[1].0 .0 / columns,
                panels[1].0 .0 % columns
            ),
            (3, 1, 1)
        );
        assert_eq!(panels[0].2.selected(), Some((&[0, 2][..], &[91, 9001][..])));
        assert_eq!(panels[1].2.selected(), Some((&[1, 3][..], &[700, 32][..])));
        assert_eq!(
            render_scope(source.description(), &panels[0].2).unwrap(),
            "facet row=B, column=C"
        );
    }
}
