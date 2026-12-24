//! Actual independent diagonal density domains, keyed by the original variables.

use crate::{
    builder::PlotDescription,
    data::{ComponentPathPart, DataRole, GroupKey, PlotData, SourceMembers},
    elements::ElementRef,
    layout::{PanelPath, PanelStep},
    operation::OperationOptions,
    plots::{
        density::result::{resolve_group, DensityDisplay, DensityValues},
        DensityResult,
    },
    Result,
};

impl super::PreparedMatrixAxes {
    pub(crate) fn scientific_results(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
        column: usize,
    ) -> Result<Vec<DensityResult>> {
        diagonal_results(
            chart,
            owner,
            &self.groups,
            column,
            column,
            self.diagonals[column]
                .as_ref()
                .expect("active Matrix diagonal"),
        )
    }
}

fn diagonal_results(
    chart: &PlotDescription,
    owner: &ElementRef,
    groups: &[super::HueGroup],
    column: usize,
    sample_column: usize,
    density: &super::MatrixDensity,
) -> Result<Vec<DensityResult>> {
    let variables = chart.matrix_variables().expect("actual matrix variables");
    let variable = variables.get_at(column).expect("actual diagonal variable");
    let originals = chart.primary_layer_data(&owner.declaration());
    let inputs = crate::data::select_value(&originals, DataRole::Variables.into())?;
    let [domain] = inputs.info().domains() else {
        return Err(crate::Error::Render(
            "matrix variables have no observation domain".into(),
        ));
    };
    let path = [
        ComponentPathPart::Field("variables".into()),
        ComponentPathPart::Key(variable.key.clone()),
        ComponentPathPart::Field("values".into()),
    ];
    let component = domain
        .components()
        .iter()
        .find(|component| component.path() == path)
        .expect("actual variable source");
    crate::data::source::collect_source(groups.iter().zip(&density.curves).map(|(group, curve)| {
        let members = SourceMembers::from_component_slots(
            domain,
            component,
            group.alphas.iter().map(|alpha| alpha.slot),
        )?;
        let display = crate::data::source::collect_source(curve.weighted_values().map(Ok))?;
        DensityResult::from_curve(
            DensityValues {
                cumulative: None,
                measure: density.units.measure.as_ref(),
                name: variable.values.name(),
                grid: &density.positions,
                densities: &curve.values,
                bandwidth: Some(group.bandwidths[sample_column].expect("active Matrix diagonal")),
                kernel: chart.density_kernel_spec().clone(),
                weight_sum: None,
                denominator: group.alphas.len(),
                display: Some(DensityDisplay {
                    values: &display,
                    divisor: None,
                    weight: Some(curve.weight),
                    common_count: Some(density.count),
                }),
            },
            chart,
            owner,
            &group.identity,
            &members,
        )
    }))
}

fn column_index(chart: &PlotDescription, panel: &PanelPath) -> Result<usize> {
    let [PanelStep::Matrix(x, y)] = panel.steps() else {
        return Err(crate::Error::Data(
            "select an actual Matrix diagonal variable".into(),
        ));
    };
    let (column, row) = chart
        .matrix_variables()
        .expect("actual matrix variables")
        .cell(x, y)?;
    if column != row || !chart.matrix_density(column) {
        return Err(crate::Error::Data(
            "this Matrix cell has no native density result".into(),
        ));
    }
    Ok(column)
}

fn prepare_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    owner: &ElementRef,
    column: usize,
    selected: Option<&GroupKey>,
) -> Result<Vec<DensityResult>> {
    let variables = chart.matrix_variables().expect("actual matrix variables");
    let entry = variables.get_at(column).expect("actual diagonal variable");
    let target = chart.resolve_matrix_display(entry)?;
    let units = crate::plots::kde_units::KdeUnits::new(
        chart.matrix_source(entry),
        target.as_ref(),
        chart.matrix_equivalency(&entry.key),
        true,
    )?;
    let variable = &entry.values;
    let name = variable.name();
    let channels = super::observed_groups(chart, data)?;
    let index = resolve_group(chart, owner, &channels.identities, selected)?;
    let (mut groups, _) =
        super::build_groups(chart, &[Some(variable)], data, channels, None, |_| {
            Some(column)
        })?;
    let range = super::matrix_support_range(
        &groups,
        0,
        name,
        chart
            .legend_group_values()
            .map(crate::CategoryValues::original_name),
        chart
            .legend_hue_values()
            .map(crate::CategoryValues::original_name),
    )?;
    let count = groups.iter().map(|group| group.alphas.len()).sum();
    let grid = super::matrix_density_grid(chart, &groups, 0, range.domain, name)?;
    // Neighboring widths determine the common grid. Only the selected
    // curve is evaluated, with its weight relative to the original count.
    let mut groups = [groups.swap_remove(index)];
    let (density, _) = super::prepare_density(chart, &mut groups, 0, name, grid, count, units)?;
    diagonal_results(chart, owner, &groups, column, 0, &density)
}

macro_rules! matrix_results {
    ($family:ty) => {
        impl crate::Plot<$family> {
            /// Prepare the actual selected diagonal density without fonts or layout.
            pub fn stat_result_in(&self, panel: &PanelPath) -> Result<DensityResult> {
                self.stat_result_in_with_operation(panel, &OperationOptions::default())
            }

            /// Prepare the diagonal density with explicit per-call operation limits.
            pub fn stat_result_in_with_operation(
                &self,
                panel: &PanelPath,
                options: &OperationOptions,
            ) -> Result<DensityResult> {
                self.stat_result_selected(panel, None, options)
            }

            /// Prepare the selected diagonal for an explicit original group.
            pub fn stat_result_group(
                &self,
                panel: &PanelPath,
                group: &GroupKey,
            ) -> Result<DensityResult> {
                self.stat_result_group_with_operation(panel, group, &OperationOptions::default())
            }

            /// Prepare the selected diagonal group with explicit operation limits.
            pub fn stat_result_group_with_operation(
                &self,
                panel: &PanelPath,
                group: &GroupKey,
                options: &OperationOptions,
            ) -> Result<DensityResult> {
                self.stat_result_selected(panel, Some(group), options)
            }

            fn stat_result_selected(
                &self,
                panel: &PanelPath,
                group: Option<&GroupKey>,
                options: &OperationOptions,
            ) -> Result<DensityResult> {
                let chart = self.description();
                let column = column_index(chart, panel)?;
                crate::orchestrator::science::with_scope(
                    chart,
                    panel,
                    options,
                    |chart, data, owner| {
                        DensityResult::only(prepare_result(chart, data, owner, column, group)?)
                    },
                )
            }
        }
    };
}
matrix_results!(crate::kind::Matrix);
matrix_results!(crate::kind::MappedMatrix);

#[cfg(test)]
#[test]
fn independent_diagonal_estimates_only_the_requested_group_with_common_normalization() {
    use crate::stats::distribution::KDE_CALLS;
    use crate::stats::DensityField;
    use crate::{CategoryValues, NumericValues, Plot};

    let plot = Plot::matrix(vec![
        NumericValues::new("x", [0., 1., 2., 10., 12.]),
        NumericValues::new("y", [1., 3., 4., 5., 6.]),
    ])
    .group(CategoryValues::new("group", ["A", "A", "A", "B", "B"]).unwrap());
    let panel = PanelPath::root().matrix("x", "x");
    let group = GroupKey::single("B");
    let unresolved = plot
        .clone()
        .bandwidth(crate::stats::Bandwidth::function(|_| {
            panic!("fitted a diagonal without a selected group")
        }));
    assert!(unresolved.stat_result_in(&panel).is_err());
    assert!(unresolved
        .stat_result_group(&panel, &GroupKey::single("absent"))
        .is_err());
    KDE_CALLS.with(|count| count.set(0));
    let selected = plot.stat_result_group(&panel, &group).unwrap();
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 1);
    let run = plot.render_with_results().unwrap();
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 5);
    let result = run
        .results()
        .iter()
        .find(|entry| entry.panel() == &panel && entry.group() == Some(&group))
        .unwrap();
    let crate::stats::ScientificResult::Density(result) = result.value() else {
        panic!("actual diagonal")
    };
    let crate::data::DataPayload::Numeric(selected_values) =
        selected.fields().values(DensityField::Density).unwrap()
    else {
        panic!("numeric density")
    };
    let crate::data::DataPayload::Numeric(actual_values) =
        result.fields().values(DensityField::Density).unwrap()
    else {
        panic!("numeric density")
    };
    assert_eq!(selected_values, actual_values);
    assert_eq!(selected.common_norm_count(), result.common_norm_count());
    assert_eq!(result.group_weight(), Some(2. / 5.));
}

#[cfg(test)]
#[test]
fn matrix_pairs_use_occupied_original_pairs_for_layout_results_and_hits() -> Result<()> {
    use crate::{
        data::{DataPayload, DataRole, SourceRows},
        elements::ElementRole,
        layout::RectRef,
        NumericValues, Plot,
    };
    let a = NumericValues::new("A", [10., 20., 40.]);
    let b = NumericValues::new("B", [2., 2., 2.]);
    let c = NumericValues::new("C", [6., 8., 7.]);
    let matrix = Plot::matrix_pairs(vec![a.clone(), b, c.clone()], vec![c, a])
        .source_rows(SourceRows::new([13, 91, 54])?);
    let inputs = matrix.data(DataRole::Variables)?;
    let DataPayload::Variables(grid) = inputs.value() else {
        panic!("original variables")
    };
    assert_eq!(grid.len(), 3);
    assert_eq!(
        grid.y_variables()
            .map(|v| v.values.name())
            .collect::<Vec<_>>(),
        ["C", "A"]
    );
    let aa = PanelPath::root().matrix("A", "A");
    let cc = PanelPath::root().matrix("C", "C");
    let ba = PanelPath::root().matrix("B", "A");
    let full = matrix.clone().corner(false).render_with_results()?;
    assert_eq!(
        full.results()
            .iter()
            .map(|result| result.panel())
            .collect::<Vec<_>>(),
        [&cc, &aa]
    );
    let layout = full.output().layout_report()?;
    let top_right = layout.rect(&RectRef::plot_area(cc.clone()))?;
    let bottom_left = layout.rect(&RectRef::plot_area(aa.clone()))?;
    assert!(top_right.left() > bottom_left.left() && top_right.top() < bottom_left.top());

    let corner = matrix.corner(true);
    assert!(corner.stat_result_in(&cc).is_err());
    assert!(corner.data_roles_in(&cc).is_err());
    let result = corner.stat_result_in(&aa)?;
    let peak = result
        .get_display_density()
        .unwrap()
        .iter()
        .flatten()
        .fold(0., f64::max);
    let frame = corner.render_for_picking()?;
    assert!(frame.project_in(&cc, (6., 0.)).is_err());
    let aggregate = frame.hit_test(frame.project_in(&aa, (20., peak * 0.5))?.unwrap())?;
    assert_eq!(
        aggregate[0].element().unwrap().role(),
        ElementRole::DensityFill
    );
    assert_eq!(aggregate[0].source_rows().unwrap().as_slice(), [13, 91, 54]);
    let hits = frame.hit_test(frame.project_in(&ba, (2., 20.))?.unwrap())?;
    assert_eq!(hits[0].panel(), &ba);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [91]);
    Ok(())
}

#[cfg(test)]
#[test]
fn matrix_only_requires_scott_support_for_surviving_same_source_diagonals() -> Result<()> {
    use crate::{stats::distribution::KDE_CALLS, NumericValues, Plot};

    let t = NumericValues::new("t", [0., 1., 2.]);
    let v = NumericValues::new("v", [2.; 3]);
    let w = NumericValues::new("w", [5.; 3]);
    let grid = Plot::matrix_pairs(vec![t.clone(), v.clone()], vec![v.clone(), w.clone()]);
    assert!(grid.clone().render().is_err());
    KDE_CALLS.with(|count| count.set(0));
    let corner = grid.corner(true).render_with_results()?;
    assert!(corner.results().is_empty());
    Plot::matrix_pairs(vec![v.clone()], vec![w]).render()?;
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 0);
    assert!(Plot::matrix(vec![t.clone()]).render().is_err());
    let density = Plot::matrix_pairs(vec![t.clone()], vec![t]);
    assert_eq!(density.render_with_results()?.results().len(), 1);

    let changed = NumericValues::new("v", [2., 3., 2.]).with_source(v.get_source().clone())?;
    for other in [changed, v.select(&[1, 0, 2])?] {
        assert!(Plot::matrix_pairs(vec![v.clone()], vec![other])
            .render()
            .is_err());
    }
    Ok(())
}
