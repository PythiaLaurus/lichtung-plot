use super::{panel_tick_hit, rulers, tick_positions};
use lichtung_plot::{
    composition::Placement,
    coordinates::{Axis, AxisRef, CategoryLabelSelection, CategoryOrder, Ticks},
    data::{KeyValues, RawKey, RawKeyValues},
    elements::{ElementRole, MemberKey, PickFrame},
    formatting::Labels,
    layout::{PanelPath, RectRef},
    output::Format,
    Canvas, CategoryValues, NumericFormat, NumericValues, Plot, Result, TextTarget,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Arc,
};

fn heatmap(calls: &Arc<AtomicUsize>) -> Result<Plot<lichtung_plot::kind::Heatmap>> {
    let x = CategoryValues::new("x", ["b", "a", "b", "a"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("x", [9.into(), 7.into(), 9.into(), 7.into()])?,
    ))?;
    let y = CategoryValues::new("y", ["d", "d", "c", "c"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("y", [false.into(), false.into(), true.into(), true.into()])?,
    ))?;
    let calls = Arc::clone(calls);
    Ok(
        Plot::heatmap(x, y, NumericValues::new("fill", [0., 1., 2., 3.]))
            .x_category_order(CategoryOrder::explicit(["a", "b"]))
            .y_category_order(CategoryOrder::explicit(["c", "d"]))
            .labels(Labels::raw().alias("a", "Alpha"))
            .x_category_labels(CategoryLabelSelection::every(2)?)
            .annotations(true)
            .cell_value_format(NumericFormat::default().value_function(move |ctx| {
                calls.fetch_add(1, Relaxed);
                Ok(["xxxxxxxxxxxxxxxx", "t\nt\nt\nt", "o", "o"][ctx.index()].to_owned())
            })),
    )
}

// Use actual mark edges, independently of the producer's axis and grid plans.
fn first_cell_fractions(frame: &PickFrame, owner: &PanelPath) -> Result<[f64; 2]> {
    let key = MemberKey::cell(true, 7)?;
    let cell = frame
        .elements()
        .iter()
        .find(|e| {
            e.panel() == owner && e.role() == ElementRole::Cell && e.member_key() == Some(&key)
        })
        .unwrap()
        .visible_bounds()
        .unwrap();
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(owner.clone()))?;
    assert!((cell.left() - area.left()).abs() < 0.01 && (cell.top() - area.top()).abs() < 0.01);
    let fractions = [cell.width() / area.width(), cell.height() / area.height()];
    assert!(
        fractions.iter().all(|&f| (f - 0.5).abs() > 0.02),
        "{fractions:?}"
    );
    Ok(fractions)
}

#[test]
fn borrowed_heatmap_axes_map_the_selected_cells_and_keep_typed_keys() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let source = heatmap(&calls)?;
    let x = Axis::from_panel("heat", AxisRef::X);
    let y = Axis::from_panel("heat", AxisRef::Y);
    let frame = Canvas::grid(2, 2)?
        .size(1000, 570)
        .panel(1, 0, &x)?
        .panel(0, 1, Ticks::major(&y))?
        .panel(0, 0, source)?
        .name_panel(0, 0, "heat")?
        .render_for_picking()?;
    let fractions = first_cell_fractions(&frame, &(0, 0).into())?;
    let out = frame.output();
    let report = out.layout_report()?;
    for (panel, axis, first, keys) in [
        (
            (1, 0),
            AxisRef::X,
            fractions[0],
            [RawKey::from(7), 9.into()],
        ),
        (
            (0, 1),
            AxisRef::Y,
            fractions[1],
            [RawKey::from(true), false.into()],
        ),
    ] {
        let owner = PanelPath::from(panel);
        let spine = rulers(report)
            .iter()
            .find(|n| n.owner() == &owner)
            .unwrap()
            .children()[0]
            .allocated();
        for (i, (key, f)) in keys
            .iter()
            .zip([first / 2., f64::midpoint(1., first)])
            .enumerate()
        {
            let point = if axis == AxisRef::X {
                (spine.left() + spine.width() * f, spine.top() + 2.)
            } else {
                (spine.left() - 2., spine.top() + spine.height() * f)
            };
            let hit = panel_tick_hit(&frame, panel, point, 1.)?;
            assert_eq!(hit.axis(), &axis);
            assert_eq!(hit.category_key(), Some(key));
            assert_eq!(hit.source_index(), i);
            assert!(hit.numeric_operand().is_none() && hit.value().is_none());
            let label = out.text_metrics_in(&owner, TextTarget::tick_label(axis.clone(), i))?;
            assert_eq!(
                label.visible_bounds().is_some(),
                axis == AxisRef::Y || i == 0
            );
        }
    }
    assert_eq!(calls.load(Relaxed), 4);
    let frozen = out.compose([
        Placement::boxed(&x, (20., 25., 550., 90.))?,
        Placement::boxed(Ticks::major(&y), (80., 100., 90., 420.))?,
    ])?;
    let svg = frozen.output().encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches(">Alpha</text>")
            .count(),
        3
    );
    for (horizontal, span, first) in [(true, 550., fractions[0]), (false, 420., fractions[1])] {
        let positions = tick_positions(&svg, horizontal);
        let &[a, b] = positions.last_chunk().unwrap();
        // The spine is inset by its stroke cap; the tick band has no spine.
        assert!((a - span * first / 2.).abs() < 0.5);
        assert!((b - span * f64::midpoint(1., first)).abs() < 0.5);
    }
    assert_eq!(calls.load(Relaxed), 4);
    Ok(())
}

#[test]
fn heatmap_grids_use_self_independent_and_same_attempt_borrowed_ticks() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisTick, GridLines, MajorTicks},
        layout::{LayoutRole, PaintRole, PositionComponent},
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let path = PanelPath::from("source").panel(0, 0);
    let x = Axis::from_panel(path.clone(), AxisRef::X);
    let y = Axis::from_panel(path, AxisRef::Y);
    let own = Axis::from_panel(PanelPath::root(), AxisRef::X);
    let independent = Axis::left((0., 10.))?.major(MajorTicks::exact([AxisTick::new(8., "high")]));
    let source = heatmap(&calls)?
        .component(GridLines::major(&own))?
        .component(GridLines::major(&independent))?;
    let target = heatmap(&calls)?
        .annotations(false)
        .component(GridLines::major(&x))?
        .component(GridLines::major(&y))?
        .component(&x)?;
    let frame = Canvas::split([PositionComponent::fraction(0.4)?], [])?
        .size(1080, 350)
        .panel(0, 0, target)?
        .panel(0, 1, Canvas::grid(1, 1)?.panel(0, 0, source)?)?
        .name_panel(0, 1, "source")?
        .render_for_picking()?;
    let supplier = PanelPath::from((0, 1)).panel(0, 0);
    let [fx, fy] = first_cell_fractions(&frame, &supplier)?;
    let out = frame.output();
    let report = out.layout_report()?;
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let grids: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("id").is_some_and(|id| id.ends_with("-grid")))
        .map(|n| &svg[n.range()])
        .collect();
    assert_eq!(grids.len(), 2);
    for (owner, grid) in [PanelPath::from((0, 0)), supplier.clone()]
        .into_iter()
        .zip(grids)
    {
        let area = report.rect(&RectRef::plot_area(owner.clone()))?;
        let order = report.paint_order();
        let pos = |role| {
            order
                .iter()
                .position(|b| b.role() == role && b.owner() == &owner)
                .unwrap()
        };
        assert!(pos(PaintRole::PanelSurface) < pos(PaintRole::Grid));
        assert!(pos(PaintRole::Grid) < pos(PaintRole::Primary));
        assert!(order[pos(PaintRole::Grid)].clips().contains(&area));

        let xs = tick_positions(grid, true);
        assert_eq!(xs.len(), 2);
        for (pixel, fraction) in xs.iter().zip([fx / 2., f64::midpoint(fx, 1.)]) {
            assert!((pixel - area.left() - area.width() * fraction).abs() < 0.01);
        }
        let ys = tick_positions(grid, false);
        if owner == supplier {
            assert_eq!(ys.len(), 1);
            assert!((ys[0] - area.top() - area.height() * 0.2).abs() < 0.01);
        } else {
            assert_eq!(ys.len(), 2);
            for (pixel, fraction) in ys.iter().zip([fy / 2., f64::midpoint(fy, 1.)]) {
                assert!((pixel - area.top() - area.height() * fraction).abs() < 0.01);
            }
            let spines = crate::canvases::nodes_by_role(report, LayoutRole::AxisSpine);
            let [spine] = spines.as_slice() else {
                panic!("one borrowed component rail expected")
            };
            let tick = crate::canvases::rail_tick(
                &frame,
                spine.owner(),
                (xs[1], spine.allocated().top() + 2.),
            )?;
            assert_eq!(tick.category_key(), Some(&RawKey::from(9)));
            assert_eq!(tick.source_index(), 1);
            assert_eq!(tick.axis(), &AxisRef::X);
        }
    }
    assert_eq!(calls.load(Relaxed), 4);
    Ok(())
}
