use crate::{
    coordinates::{AxisRef, AxisSide},
    data::SourceRows,
    layout::{ComponentOptions, FacetSpec, PanelPath, RectRef},
    orchestrator::{plan_scene, root::RootSource},
    output::Format,
    Canvas, CategoryValues, NumericFormat, NumericValues, Plot, Result, Theme,
};

#[test]
fn table_rails_share_the_selected_host_window_and_wrap_at_its_midpoints() -> Result<()> {
    let root = PanelPath::root();
    let aligned = Plot::table([["first", "one two six seven eight nine", "last"]])?
        .row_headers(["Patients under observation"])?
        .align_columns(root.clone(), AxisRef::X, [0., 2., 10.])?;
    let plain = Plot::table([["side"]])?.theme(Theme::publication());
    let base = Theme::publication();
    let roles = base.typography().get_composition();
    let roles = roles
        .clone()
        .body(roles.get_body().clone().font_size(15.)?)?;
    let theme = base
        .customize()
        .typography(base.typography().clone().composition(roles)?)
        .build()?;
    let host = Plot::line(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 1.]),
    )
    .x_limits(0., 10.)
    .x_reversed(true)
    .theme(theme);
    let right = ComponentOptions::side(AxisSide::Right);
    assert!(host.clone().component_with(&aligned, right).is_err());
    let wrong = plain.clone().align_columns((0, 0), AxisRef::X, [0.])?;
    assert!(host
        .clone()
        .component_with(wrong, ComponentOptions::side(AxisSide::Top))
        .is_err());
    let host = host
        .component_with(&plain, right.gap(6.)?)?
        .component_with(&aligned, ComponentOptions::side(AxisSide::Bottom).gap(8.)?)?;
    let mut heights = Vec::new();
    for width in [810, 1700] {
        let plot = if width == 810 {
            host.clone().width(width)
        } else {
            host.clone().size(width, 470)
        };
        let scene = plan_scene(RootSource::Plot(plot.description()))?;
        let report = scene.plan().layout_report.as_ref().unwrap();
        let area = report.rect(&RectRef::plot_area(root.clone()))?;
        let bottom = report.rect(&RectRef::panel(root.clone().component_rail(1)))?;
        let side = report.rect(&RectRef::panel(root.clone().component_rail(0)))?;
        assert!(bottom.top() >= area.top() + area.height() + 8.);
        assert!(side.left() >= bottom.left() + bottom.width() + 6.);
        assert!(
            area.left() > bottom.left() + 100.
                && bottom.left() + bottom.width() > area.left() + area.width()
        );
        heights.push(bottom.height());
        let texts = scene.plan().retained_text();
        for (label, fraction) in [
            ("first", 1.),
            ("one two six seven eight nine", 0.8),
            ("last", 0.),
        ] {
            let (placed, text) = texts.iter().find(|(_, t)| t.source == label).unwrap();
            let x = placed.0.center.value().x;
            assert!(
                (x - area.left() - fraction * area.width()).abs() < 0.002,
                "{label}: {x}, {area:?}"
            );
            assert_eq!(text.style.font_size.to_bits(), 15_f64.to_bits());
            if label == "one two six seven eight nine" && width == 810 {
                assert!(placed.0.lines.len() > 1);
            }
        }
        let (_, text) = texts.iter().find(|(_, t)| t.source == "side").unwrap();
        assert_eq!(
            text.style.font_size.to_bits(),
            base.typography()
                .get_composition()
                .get_body()
                .get_font_size()
                .to_bits()
        );
    }
    assert!(heights[0] > heights[1], "{heights:?}");
    Ok(())
}

#[test]
fn targeted_table_rails_freeze_cells_once_per_mount_and_keep_original_facet_keys() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let format = NumericFormat::default().set_function(move |context| {
        count.fetch_add(1, Ordering::Relaxed);
        assert_eq!(context.owner().facet_cell(), Some(&"B".into()));
        assert_eq!(
            context.owner().plot_kind(),
            Some(crate::plots::PlotKind::Table)
        );
        context.format_builtin()
    });
    let table = Plot::table([[71, 72]])?
        .source_rows(SourceRows::new([93])?)
        .table_value_format(0, format)?
        .align_columns(PanelPath::root(), AxisRef::X, [0., 10.])?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 10., 0., 10.]),
        NumericValues::new("y", [0., 1., 1., 2.]),
    )
    .x_limits(0., 10.)
    .facet(FacetSpec::column(CategoryValues::new(
        "group",
        ["A", "A", "B", "B"],
    )?));
    let options = ComponentOptions::side(AxisSide::Top).gap(5.)?;
    assert!(plot.clone().component_with(&table, options).is_err());
    let attached = plot
        .clone()
        .component_with(&table, options.target(PanelPath::root().facet("B")))?;
    let view = attached.get_components().get(0).unwrap();
    assert_eq!(
        view.get_table().unwrap().get_column_alignment(),
        table.get_column_alignment()
    );
    let plot = plot.component(view)?;
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?
        .size(1480, 510)
        .render_for_picking()?;
    let out = frame.output();
    let hits = frame.hit_test_with_radius((0., 0.), out.width().hypot(out.height()))?;
    assert_eq!(hits.iter().filter(|hit| hit.cell().is_some()).count(), 4);
    for col in 0..2 {
        let owner = PanelPath::from((0, col)).facet("B").component_rail(0);
        let rect = out.layout_report()?.rect(&RectRef::panel(owner.clone()))?;
        let area = out
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::from((0, col)).facet("B")))?;
        assert!(rect.top() + rect.height() + 5. <= area.top());
        for c in 0..2 {
            let hit = hits
                .iter()
                .find(|h| {
                    h.panel() == &owner
                        && h.cell().and_then(crate::elements::CellHit::column_slot) == Some(c)
                })
                .unwrap();
            let cell = hit.cell().unwrap();
            assert_eq!(cell.row_id(), Some(93));
            assert_eq!(cell.cell().source(), table.cell(0, c)?.source());
        }
    }
    out.encode(Format::svg())?;
    out.encode(Format::png())?;
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn detached_cells_fill_both_rails_and_keep_their_bound_source() -> Result<()> {
    use crate::{
        plots::{CellStyle, TableColumn},
        style::Paint,
        Color,
    };
    let source = Plot::table_columns([TableColumn::new("n", [13, 17])?])?
        .cell(1, 0)?
        .span(2, 3)?
        .style(CellStyle::new().fill(Paint::from(Color::hex("#224488")?)));
    let host = Plot::drawing()
        .component_with(&source, ComponentOptions::side(AxisSide::Left))?
        .component_with(source.clone(), ComponentOptions::side(AxisSide::Bottom))?;
    let frame = host.render_for_picking()?;
    for i in 0..2 {
        let owner = PanelPath::root().component_rail(i);
        let report = frame.output().layout_report()?;
        let rect = report.rect(&RectRef::panel(owner.clone()))?;
        let rail = report
            .nodes()
            .iter()
            .flat_map(crate::layout::LayoutNode::children)
            .flat_map(crate::layout::LayoutNode::children)
            .find(|n| n.owner() == &owner)
            .unwrap();
        assert!(matches!(rail.ink(), crate::layout::InkExtent::Bounds(_)));
        let hits = frame.hit_test((
            rect.left() + rect.width() - 1.,
            rect.top() + rect.height() - 1.,
        ))?;
        let [hit] = hits.as_slice() else {
            panic!("missing rail fill")
        };
        assert_eq!(hit.panel(), &owner);
        let cell = hit.cell().unwrap().cell();
        assert_eq!(cell.source(), source.source());
        assert_eq!(cell.source_slot(), Some(1));
        assert_eq!(cell.get_span(), (1, 1));
    }
    Ok(())
}
