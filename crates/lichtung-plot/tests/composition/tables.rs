use lichtung_plot::{
    data::SourceRows,
    elements::CellRole,
    layout::{LayoutRect, PanelPath, RectRef, TrackSize},
    plots::{Cell, CellSide, CellStyle, TableColumn},
    style::{Paint, Stroke},
    Canvas, Color, Plot, Result,
};

#[test]
fn cell_hits_keep_the_bound_anchor_and_original_value_under_identical_labels() -> Result<()> {
    let value = 9_007_199_254_740_993_u64;
    let table = Plot::table_columns([TableColumn::new("n", [value])?])?
        .source_rows(SourceRows::new([71])?)
        .column_headers(["same"])?
        .row_headers(["same"])?;
    let old = table.cell(0, 0)?;
    let table = table.set_cell(0, 0, old.clone().display("same"))?;
    let frame = table.render_for_picking()?;
    let edited = table.set_cell_value(0, 0, value - 1)?;
    assert!(frame.elements().is_empty());
    assert!(frame.axis_kinds(None).is_err());

    // Only glyphs are painted. A disk covering the table finds each anchor once.
    let out = frame.output();
    let hits = frame.hit_test_with_radius((0., 0.), out.width().hypot(out.height()))?;
    assert_eq!(hits.len(), 3);
    let find = |role| {
        let hit = hits
            .iter()
            .find(|h| h.cell().unwrap().role() == role)
            .unwrap();
        assert_eq!(hit.panel(), &PanelPath::root());
        assert!(hit.element().is_none() && hit.guide().is_none());
        assert!(
            hit.layer_slot().is_none()
                && hit.source_rows().is_none()
                && hit.data_position().is_none()
        );
        hit.cell().unwrap()
    };
    let body = find(CellRole::Body);
    assert_eq!((body.row_slot(), body.column_slot()), (Some(0), Some(0)));
    assert_eq!(body.row_id(), Some(71));
    assert_eq!(body.column_key(), Some(&"n".into()));
    assert_eq!(body.cell().value(), &value.into());
    assert_eq!(body.cell().source_slot(), Some(0));
    assert_eq!(body.cell().source(), old.source());
    let replacement = edited.cell(0, 0)?;
    assert_ne!(body.cell().source(), replacement.source());
    assert_eq!(replacement.value(), &(value - 1).into());
    let row = find(CellRole::RowHeader);
    assert_eq!((row.row_id(), row.column_slot()), (Some(71), None));
    let column = find(CellRole::ColumnHeader);
    assert_eq!(
        (column.row_slot(), column.column_key()),
        (None, Some(&"n".into()))
    );
    Ok(())
}

#[test]
fn cell_hits_follow_the_winning_edge_and_span_while_holes_reveal_nested_ink() -> Result<()> {
    let color = Color::hex("#114488")?;
    let solid = CellStyle::new().fill(Paint::from(color));
    let lower = Plot::table([["base"]])?
        .table_style(solid.clone())?
        .column_track(0, TrackSize::weight(1.)?)?
        .row_track(0, TrackSize::weight(1.)?)?;
    let upper = Plot::table_empty(1, 4)?
        .set_cell(0, 0, Cell::missing().span(1, 2)?.style(solid))?
        .set_cell(
            0,
            2,
            Cell::new("").style(CellStyle::new().edge(CellSide::Left, Stroke::new(color, 6.)?)),
        )?
        .column_track(0, TrackSize::fixed(50.)?)?
        .column_track(1, TrackSize::fixed(50.)?)?
        .column_track(2, TrackSize::fixed(50.)?)?
        .column_track(3, TrackSize::fixed(50.)?)?
        .row_track(0, TrackSize::fixed(50.)?)?;
    let rect = LayoutRect::pixels(20., 10., 200., 50.)?;
    let mut page = Canvas::free().size(320, 160);
    let back = page.place_panel_at(Canvas::grid(1, 1)?.panel(0, 0, lower)?, rect)?;
    let front = page.place_panel_at(upper, rect)?;
    let frame = page.render_for_picking()?;
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::panel(&front))?;
    for (x, owner, anchor) in [
        (25., &front, 0),
        (75., &front, 0),
        (99., &front, 2),
        (101., &front, 2),
        (175., &back.panel(0, 0), 0),
    ] {
        let hits = frame.hit_test((area.left() + x, area.top() + 25.))?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].panel(), owner);
        assert_eq!(hits[0].cell().unwrap().column_slot(), Some(anchor));
    }
    Ok(())
}

#[test]
fn detached_cell_fills_its_new_box_without_bringing_neighboring_tracks_or_paper() -> Result<()> {
    use lichtung_plot::composition::{CompositionPlan, Placement};

    let table = Plot::table_columns([TableColumn::new("sample", [11, 19])?])?;
    let source = table.cell(1, 0)?.span(2, 3)?.display("");
    let fill = CellStyle::new().fill(Paint::from(Color::hex("#114488")?));
    let area = (70., 40., 190., 100.);
    let plan = CompositionPlan::new(
        Plot::drawing().size(400, 300),
        [
            Placement::boxed(source.clone().style(fill), area)?,
            Placement::boxed(&source, area)?,
        ],
    )?;
    let frame = plan.render_for_picking()?;
    // An unpainted cell must not cover the lower one with table paper.
    for point in [(71., 41.), (259., 139.)] {
        let hits = frame.hit_test(point)?;
        let [hit] = hits.as_slice() else {
            panic!("expected one painted cell at {point:?}")
        };
        assert_eq!(hit.placement_index(), Some(0));
        let mounted = hit.cell().unwrap();
        assert_eq!(mounted.row_slot(), Some(0));
        assert_eq!(mounted.cell().source_slot(), Some(1));
        assert_eq!(mounted.cell().value(), source.value());
        assert_eq!(mounted.cell().source(), source.source());
        assert_eq!(mounted.cell().get_span(), (1, 1));
    }
    assert_eq!(source.get_span(), (2, 3));
    for point in [(67., 50.), (264., 52.), (74., 37.), (80., 144.)] {
        assert!(frame.hit_test(point)?.is_empty());
    }
    Ok(())
}
