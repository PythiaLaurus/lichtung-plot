use super::{panel_tick_hit, rulers};
use lichtung_plot::{
    coordinates::{
        Axis, AxisInterval, AxisOptions, AxisRef, AxisScale, AxisSide, AxisTick, AxisValue,
        MajorTicks, SecondaryAxis,
    },
    data::SourceRows,
    elements::{ElementRole, MemberKey, ViewTarget},
    layout::{FacetSpec, PanelPath, RectRef},
    Canvas, CategoryValues, NumericValues, Plot, Result,
};

#[test]
fn the_second_identical_stage_keeps_its_own_tick_and_observation() -> Result<()> {
    let source = Plot::waterfall(
        CategoryValues::new("stage", ["base", "base"])?,
        NumericValues::new("delta", [1., -2.]),
        2.,
    )
    .source_rows(SourceRows::new([98, 3])?);
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, source)?
        .panel(0, 1, Axis::from_panel((0, 0), AxisRef::Y))?
        .render_for_picking()?;
    let bar = frame
        .elements()
        .iter()
        .find(|e| {
            e.role() == ElementRole::Bar && e.source_rows().is_some_and(|r| r.as_slice() == [3])
        })
        .unwrap();
    assert_eq!(bar.member_key(), Some(&MemberKey::stage("base")?));
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area((0, 0)))?;
    let bounds = bar.visible_bounds().unwrap();
    let fraction = (bounds.top() + bounds.height() / 2. - area.top()) / area.height();
    let spine = rulers(report)
        .iter()
        .find(|n| n.owner() == &PanelPath::from((0, 1)))
        .unwrap()
        .children()[0]
        .allocated();
    let hit = panel_tick_hit(
        &frame,
        (0, 1),
        (spine.left() - 2., spine.top() + spine.height() * fraction),
        1.,
    )?;
    assert_eq!(hit.category_key(), Some(&"base".into()));
    assert_eq!(hit.source_index(), 1);
    Ok(())
}

#[test]
fn packing_in_value_order_keeps_the_correct_source_id() -> Result<()> {
    let frame = Plot::beeswarm(
        CategoryValues::new("family", ["A"; 4])?,
        NumericValues::new("v", [100., 5., 1., 10.]),
    )
    .source_rows(SourceRows::new([98, 2, 3, 41])?)
    .x_limits(0.8, 126.)
    .x_scale(AxisScale::Log10)
    .x_reversed(true)
    .render_for_picking()?;
    let left = |id| {
        frame
            .elements()
            .iter()
            .find(|e| {
                e.role() == ElementRole::Point
                    && e.source_rows().is_some_and(|r| r.as_slice() == [id])
            })
            .unwrap()
            .ink_bounds()
            .unwrap()
            .left()
    };
    assert!(left(98) < left(3));
    assert!((left(41) - f64::midpoint(left(98), left(3))).abs() <= 1. / 1024.);
    Ok(())
}

#[test]
fn hidden_observations_do_not_expand_the_swarm_or_shift_source_slots() -> Result<()> {
    let plot = |values: Vec<f64>, rows: Vec<usize>| -> Result<_> {
        Plot::beeswarm(
            CategoryValues::new("family", vec!["A"; values.len()])?,
            NumericValues::new("v", values),
        )
        .source_rows(SourceRows::new(rows)?)
        .x_limits(0.8, 126.)
        .x_scale(AxisScale::Log10)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .width(400)
        .render_for_picking()
    };
    let reference = plot(vec![4., 6.], vec![105, 104])?;
    let mut observations = vec![5.; 100];
    observations.extend([4., 6.]);
    let frame = plot(observations, (0..100).chain([105, 104]).collect())?;
    assert_eq!(
        frame.output().height().to_bits(),
        reference.output().height().to_bits()
    );
    let rows = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Point)
        .flat_map(|e| e.source_rows().unwrap().as_slice().iter().copied())
        .collect::<Vec<_>>();
    assert_eq!(rows, [104, 105]);
    Ok(())
}

#[test]
fn a_borrowed_secondary_axis_uses_the_selected_facets_direction() -> Result<()> {
    let second = AxisRef::secondary(AxisSide::Top, 0);
    let source = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .facet(FacetSpec::column(CategoryValues::new("site", ["a", "b"])?))
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top).options(
            AxisOptions::new()
                .limits(0., 10.)?
                .major(MajorTicks::exact([AxisTick::new(2., "local")]))?,
        )?,
    )?
    .axis_in(
        ViewTarget::facet("b"),
        second.clone(),
        AxisOptions::new().reversed(true),
    )?;
    let out = Canvas::grid(1, 1)?.panel(0, 0, source)?.render()?;
    for (facet, x) in [("a", 80.), ("b", 320.)] {
        let ruler = Axis::from_panel(PanelPath::from((0, 0)).facet(facet), second.clone());
        let copy = super::copy_axis(&out, ruler, 400., 80.)?;
        let hit = super::copied_tick(&copy, x)?;
        assert_eq!(hit.axis(), &second);
        assert_eq!(hit.value(), Some(&AxisValue::Numeric(2.)));
    }
    Ok(())
}

#[test]
fn an_unoccupied_cross_cannot_supply_a_live_axis() -> Result<()> {
    let source = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .facet(FacetSpec::grid(
        CategoryValues::new("r", ["N", "S"])?,
        CategoryValues::new("c", ["a", "b"])?,
    )?);
    let missing = PanelPath::from((0, 0)).facet(("N", "b"));
    let page = Canvas::grid(2, 1)?.panel(0, 0, source)?.panel(
        1,
        0,
        Axis::from_panel(missing, AxisRef::X),
    )?;
    let error = page.preflight().unwrap_err().to_string();
    assert!(
        error.contains("Axis::from_panel") && error.contains("no occupied facet"),
        "{error}"
    );
    Ok(())
}
