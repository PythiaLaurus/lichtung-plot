use lichtung_plot::{
    data::{DataPayload, DataRole, RawKey, SourceRows},
    layout::{LayoutNode, MarginalRegion, PanelPath},
    plots::DensityResult,
    recipe::{Recipe, RecipeFigure},
    stats::{DensityField, ScientificResult},
    units::{Unit, UnitTarget},
    NumericValues as N, Plot, Result,
};

fn field(result: &DensityResult, field: DensityField) -> &N {
    let DataPayload::Numeric(column) = result.fields().values(field).unwrap() else {
        panic!("numeric KDE field")
    };
    column
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12 * b.abs().max(1.), "{a} vs {b}");
}

fn verify_curve(
    original: &DensityResult,
    converted: &DensityResult,
    unit: &str,
    scale: f64,
    offset: f64,
) -> Result<()> {
    let x = field(converted, DensityField::X);
    let y = field(converted, DensityField::Density);
    let display = converted.get_display_density().unwrap();
    let target = Unit::parse(unit)?;
    let reciprocal = target.difference()?.pow(-1)?;
    assert!(x.get_unit().unwrap().same_representation(&target));
    for values in [y, display] {
        assert!(values.get_unit().unwrap().same_representation(&reciprocal));
    }
    close(
        converted.bandwidth().unwrap(),
        original.bandwidth().unwrap() * scale,
    );
    assert_eq!(original.denominator(), converted.denominator());
    assert_eq!(original.group_weight(), converted.group_weight());
    for (a, b, m, c) in [
        (field(original, DensityField::X), x, scale, offset),
        (field(original, DensityField::Density), y, 1. / scale, 0.),
        (
            original.get_display_density().unwrap(),
            display,
            1. / scale,
            0.,
        ),
    ] {
        assert_eq!(a.len(), b.len());
        for (left, right) in a.iter().zip(b.iter()) {
            close(right.unwrap(), left.unwrap() * m + c);
        }
    }
    Ok(())
}

fn panel<'a>(nodes: &'a [LayoutNode], path: &PanelPath) -> Option<&'a LayoutNode> {
    nodes.iter().find_map(|node| {
        if node.owner() == path && (node.x_unit().is_some() || node.y_unit().is_some()) {
            Some(node)
        } else {
            panel(node.children(), path)
        }
    })
}

#[test]
fn matrix_retains_typed_keys_and_converts_the_diagonal_measure() -> Result<()> {
    let columns = vec![
        N::new("distance", [10., 20., 40.]).with_field_key(RawKey::from(7), "distance"),
        N::new("temperature", [0., 20., 30.])
            .with_field_key(RawKey::from("7"), "temperature")
            .unit("°C")?,
    ];
    let original = Plot::matrix(columns.clone()).matrix_unit(7, "mm")?;
    assert!(original.clone().matrix_unit("7", "°F").is_err());
    assert!(original.clone().matrix_target_unit(7, "s").is_err());
    assert!(original.clone().matrix_unit("distance", "s").is_err());
    assert!(original.clone().x_target_unit("cm").is_err());
    let converted = original
        .clone()
        .matrix_target_unit(7, "cm")?
        .matrix_target_unit("7", "°F")?;
    let reset = converted
        .clone()
        .clear_matrix_target_unit(7)?
        .clear_matrix_unit(7)?
        .clear_matrix_unit("7")?;
    assert_eq!(reset.get_matrix_unit_declaration(7)?, None);
    assert_eq!(reset.get_matrix_unit_declaration("7")?, Some("°C"));
    assert!(reset.get_matrix_target_unit(7)?.is_none());
    assert_eq!(converted.get_matrix_unit_declaration(7)?, Some("mm"));
    let input = converted.data(DataRole::Variables)?;
    let DataPayload::Variables(vars) = input.value() else {
        panic!()
    };
    let distance = vars.get(&7.into())?;
    assert_eq!(distance.get(1), Some(Some(20.)));
    assert_eq!(distance.get_unit().unwrap().expression(), "mm");
    assert_eq!(
        vars.get(&"7".into())?.get_unit().unwrap().expression(),
        "°C"
    );
    let diagonal = PanelPath::root().matrix(7, 7);
    let pair = PanelPath::root().matrix(7, "7");
    let prior = original.stat_result_in(&diagonal)?;
    let current = converted.stat_result_in(&diagonal)?;
    verify_curve(&prior, &current, "cm", 0.1, 0.)?;
    let run = converted.render_with_results()?;
    let ScientificResult::Density(frozen) = run
        .results()
        .iter()
        .find(|r| r.panel() == &diagonal)
        .unwrap()
        .value()
    else {
        panic!()
    };
    verify_curve(&prior, frozen, "cm", 0.1, 0.)?;
    let frame = converted
        .clone()
        .source_rows(SourceRows::new([14, 51, 88])?)
        .render_for_picking()?;
    let pos = frame.project_in(&pair, (2., 68.))?.unwrap();
    assert_eq!(
        frame.hit_test(pos)?[0].source_rows().unwrap().as_slice(),
        [51]
    );
    let changed = converted.clone().matrix_target_unit(7, "m")?;
    verify_curve(&prior, &changed.stat_result_in(&diagonal)?, "m", 0.001, 0.)?;
    let nodes = run.output().layout_report()?.nodes();
    let cell = panel(nodes, &pair).unwrap();
    assert_eq!(cell.x_unit().unwrap().expression(), "cm");
    assert_eq!(cell.y_unit().unwrap().expression(), "°F");
    assert!(panel(nodes, &diagonal)
        .unwrap()
        .y_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/cm")?));
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("matrix.toml");
    converted.recipe(&path)?;
    let recipe = Recipe::read(&path)?;
    let RecipeFigure::Matrix(rebuilt) = recipe.build_with([("variables", &columns)])? else {
        panic!()
    };
    verify_curve(&prior, &rebuilt.stat_result_in(&diagonal)?, "cm", 0.1, 0.)?;
    let wrong = vec![columns[0].clone().unit("cm")?, columns[1].clone()];
    assert!(recipe.build_with([("variables", &wrong)]).is_err());
    Ok(())
}

#[test]
fn marginal_uses_temperature_differences_for_the_right_strip_and_keeps_paired_rows() -> Result<()> {
    let x = N::new("length", [10., 20., 40., f64::NAN]);
    let y = N::new("temperature", [0., 20., 30., 100.]).unit("°C")?;
    let original = Plot::marginal(x.clone(), y.clone())
        .x_unit("mm")?
        .x_limits(0., 50.);
    let converted = original.clone().x_target_unit("cm")?.y_target_unit("°F")?;
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let first = original.stat_result_in(&right)?;
    let result = converted.stat_result_in(&right)?;
    verify_curve(&first, &result, "°F", 1.8, 32.)?;
    close(
        result.display_divisor().unwrap(),
        first.display_divisor().unwrap() / 1.8,
    );
    assert_eq!(
        converted
            .data(DataRole::X)?
            .info()
            .unit()
            .unwrap()
            .expression(),
        "mm"
    );
    let prepared = converted.render_with_results()?;
    for (path, unit, scale, offset) in [(&top, "cm", 0.1, 0.), (&right, "°F", 1.8, 32.)] {
        let ScientificResult::Density(frozen) = prepared
            .results()
            .iter()
            .find(|r| r.panel() == path)
            .unwrap()
            .value()
        else {
            panic!()
        };
        verify_curve(&original.stat_result_in(path)?, frozen, unit, scale, offset)?;
    }
    let nodes = prepared.output().layout_report()?.nodes();
    assert_eq!(
        panel(nodes, &top).unwrap().x_physical_limits(),
        Some((0., 5.))
    );
    assert!(panel(nodes, &top).unwrap().y_unit().is_none());
    assert_eq!(
        panel(nodes, &right).unwrap().y_unit().unwrap().expression(),
        "°F"
    );
    let RecipeFigure::Marginal(rebuilt) =
        converted.get_recipe()?.build_with([("x", x), ("y", y)])?
    else {
        panic!()
    };
    verify_curve(&first, &rebuilt.stat_result_in(&right)?, "°F", 1.8, 32.)?;
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let frame = converted
        .source_rows(SourceRows::new([11, 20, 31, 41])?)
        .render_for_picking()?;
    let pos = frame.project_in(&joint, (2., 68.))?.unwrap();
    assert_eq!(
        frame.hit_test(pos)?[0].source_rows().unwrap().as_slice(),
        [20]
    );
    Ok(())
}

#[test]
fn automatic_matrix_units_only_use_the_selected_variable() -> Result<()> {
    let x = N::new("x", [0.001, 0.002, 0.004]).unit("m")?;
    let y = N::new("y", [1., 2., 4.]);
    let plot = Plot::matrix(vec![x, y])
        .matrix_target_unit("x", UnitTarget::automatic())?
        .matrix_target_unit("y", "kg")?;
    let diagonal = PanelPath::root().matrix("x", "x");
    assert_eq!(
        field(&plot.stat_result_in(&diagonal)?, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    assert!(plot.render().is_err());
    plot.clear_matrix_target_unit("y")?.render()?;
    Ok(())
}

#[test]
fn linked_children_share_only_the_measurement_axes_and_keep_their_own_sources() -> Result<()> {
    use lichtung_plot::data::PanelData;
    let x = N::new("length", [10., 20., 40.]);
    let y = N::new("time", [1., 2., 3.]).unit("s")?;
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let projected = Plot::marginal(x.clone(), y.clone())
        .x_unit("mm")?
        .x_target_unit("cm")?
        .y_target_unit("ms")?
        .joint(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)))?
        .right(|s: &PanelData| {
            Ok(Plot::scatter(
                s.value()?,
                N::new("mass", [0.5, 1., 2.]).unit("kg")?,
            ))
        })?;
    assert_eq!(
        projected.get_panel(&joint)?.get_x_unit_declaration(),
        Some("mm")
    );
    let frame = projected.render_for_picking()?;
    let point = frame.project_in(&joint, (2., 2000.))?.unwrap();
    let strip = frame.project_in(&right, (1., 2000.))?.unwrap();
    close(point.1, strip.1);
    assert!(frame
        .hit_test(strip)?
        .iter()
        .any(|hit| hit.panel() == &right));
    let nodes = frame.output().layout_report()?.nodes();
    assert_eq!(
        panel(nodes, &right).unwrap().x_unit().unwrap().expression(),
        "kg"
    );
    assert_eq!(
        panel(nodes, &right).unwrap().y_unit().unwrap().expression(),
        "ms"
    );
    let matrix = Plot::matrix(vec![x, y])
        .matrix_unit("length", "mm")?
        .matrix_target_unit("length", "cm")?;
    let pair = PanelPath::root().matrix("length", "time");
    let plot = matrix
        .clone()
        .off_diagonal(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)))?;
    assert_eq!(plot.get_panel(&pair)?.get_x_unit_declaration(), Some("mm"));
    let frame = plot.render_for_picking()?;
    let point = frame.project_in(&pair, (2., 2.))?.unwrap();
    assert!(frame
        .hit_test(point)?
        .iter()
        .any(|hit| hit.panel() == &pair));
    let other = Plot::scatter(
        N::new("mass", [3., 5.]).unit("kg")?,
        N::new("t", [1., 2.]).unit("s")?,
    );
    assert!(matrix.pair_mark("length", "time", other)?.render().is_err());
    Ok(())
}

#[test]
fn automatic_marginal_units_exclude_unpaired_outliers() -> Result<()> {
    let plot = Plot::marginal(
        N::new("length", [0.001, 0.002, 0.004, 5000.]).unit("m")?,
        N::new("response", [1., 4., 2., f64::NAN]),
    )
    .x_target_unit(UnitTarget::automatic())?;
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let result = plot.stat_result_in(&top)?;
    assert_eq!(
        field(&result, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    let incomplete = plot.clone().y_target_unit("kg")?;
    let selected = incomplete.stat_result_in(&top)?;
    assert_eq!(
        field(&selected, DensityField::X).get_unit(),
        field(&result, DensityField::X).get_unit()
    );
    assert!(incomplete.render().is_err());
    let output = plot.render()?;
    assert_eq!(
        panel(output.layout_report()?.nodes(), &top)
            .unwrap()
            .x_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    Ok(())
}

#[test]
fn a_converted_grid_must_still_have_distinct_nodes() -> Result<()> {
    let cold = N::new("temperature", [0., 1e-15, 2e-15]).unit("°C")?;
    let other = N::new("t", [1., 2., 3.]).unit("s")?;
    let diagonal = PanelPath::root().matrix("temperature", "temperature");
    let plot = Plot::matrix(vec![cold, other]);
    plot.stat_result_in(&diagonal)?;
    assert!(plot
        .matrix_target_unit("temperature", "K")?
        .stat_result_in(&diagonal)
        .is_err());
    Ok(())
}

#[test]
fn extracted_pair_overlay_retains_the_original_variable_units() -> Result<()> {
    use lichtung_plot::elements::Overlay;
    let pair = PanelPath::root().matrix("x", "y");
    let matrix = Plot::matrix(vec![
        N::new("x", [10., 20., 40.]),
        N::new("y", [1., 2., 4.]),
    ])
    .matrix_unit("x", "mm")?
    .matrix_unit("y", "s")?
    .matrix_target_unit("x", "m")?;
    let plot = Plot::scatter(
        N::new("x", [1., 2., 4.]).unit("cm")?,
        N::new("y", [1., 2., 4.]).unit("s")?,
    )
    .x_target_unit("cm")?
    .overlay_with(matrix, Overlay::default().source_panel(pair).name("pair"))?;
    let layer = plot.read_element(&plot.element_ref("pair")?)?;
    assert_eq!(
        layer
            .values(DataRole::X)?
            .info()
            .unit()
            .unwrap()
            .expression(),
        "mm"
    );
    let frame = plot.render_for_picking()?;
    let point = frame.project_in(&PanelPath::root(), (2., 2.))?.unwrap();
    assert!(frame.hit_test(point)?.len() >= 2);
    Ok(())
}

#[test]
fn regional_overlay_uses_the_selected_pair_and_the_diagonal_measure() -> Result<()> {
    use lichtung_plot::elements::{Overlay, ViewTarget};
    let x = N::new("length", [10., 20., 40.]).unit("mm")?;
    let y = N::new("time", [1., 2., 4.]).unit("s")?;
    let pair = PanelPath::root().matrix("length", "time");
    let diagonal = PanelPath::root().matrix("length", "length");
    let matrix = Plot::matrix(vec![x, y]).matrix_target_unit("length", "cm")?;
    let layer = |vertical: &str| -> Result<_> {
        Ok(Plot::scatter(
            N::new("distance", [0.02]).unit("m")?,
            N::new("ordinate", [if vertical == "s" { 2. } else { 0.01 }]).unit(vertical)?,
        )
        .source_rows(SourceRows::new([130])?))
    };
    let target = |path: &PanelPath| Overlay::target(ViewTarget::panel(path.clone()));
    let frame = matrix
        .clone()
        .overlay_with(layer("1/mm")?, target(&diagonal))?
        .overlay_with(layer("s")?, target(&pair))?
        .render_for_picking()?;
    for (path, y) in [(&diagonal, 0.1), (&pair, 2.)] {
        let position = frame.project_in(path, (2., y))?.unwrap();
        assert!(frame
            .hit_test(position)?
            .iter()
            .any(|hit| hit.panel() == path
                && hit
                    .source_rows()
                    .is_some_and(|rows| rows.as_slice() == [130])));
    }
    assert!(matrix
        .overlay_with(layer("s")?, target(&diagonal))?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn automatic_variable_prefix_includes_the_mounted_pair_in_the_original_reference() -> Result<()> {
    let x = N::new("length", [0.1, 0.2, 0.4]).unit("m")?;
    let y = N::new("time", [1., 2., 4.]).unit("s")?;
    let child = Plot::scatter(
        N::new("other", [1000., 2000.]).unit("mm")?,
        N::new("time", [2., 3.]).unit("s")?,
    );
    let path = PanelPath::root().matrix("length", "length");
    let native = Plot::matrix(vec![x, y]).matrix_target_unit("length", UnitTarget::automatic())?;
    assert_eq!(
        field(&native.stat_result_in(&path)?, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    let plot = native.pair_mark("length", "time", child)?;
    assert_eq!(
        field(&plot.stat_result_in(&path)?, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "m"
    );
    let output = plot.render()?;
    assert_eq!(
        panel(output.layout_report()?.nodes(), &path)
            .unwrap()
            .x_unit()
            .unwrap()
            .expression(),
        "m"
    );
    Ok(())
}
