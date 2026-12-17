use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    data::{DataRole, KeyValues, RawKeyValues, SourceRows},
    elements::{
        ElementEdit, ElementQuery, ElementRole, ElementSelection, LayerSlot, PointLayer, ViewTarget,
    },
    layout::{FacetScales, FacetSpec, PanelPath, RectRef},
    output::Format,
    Canvas, CategoryValues as C, NumericFormat, NumericValues as N, Plot, Result, Text, TextTarget,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn crossed_partition_binds_each_mounted_record_to_its_real_owner() -> Result<()> {
    let count = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&count);
    let plot = Plot::scatter(
        N::new("x", [0., 1., 10., 11., 2., 3.]),
        N::new("y", [1., 2., 10., 11., 3., 4.]),
    )
    .source_rows(SourceRows::new([11, 13, 904, 678, 32, 34])?)
    .facet(FacetSpec::grid(
        C::new("site", ["B", "B", "all", "all", "B", "B"])?,
        C::new("rep", ["x", "x", "y", "y", "y", "y"])?,
    )?)
    .x_tick_format(NumericFormat::default().value_function(move |v| {
        let owner = v.set().owner();
        assert!(owner.facet_cell().is_some());
        assert_eq!(owner.canvas_cell(), Some((0, 0)));
        calls.fetch_add(1, Ordering::Relaxed);
        v.format_builtin()
    }));
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, &plot)?
        .name_panel(0, 0, "study")?;
    let sibling = Plot::line(N::new("a", [0., 5.]), N::new("b", [0., 5.]));
    let host = Canvas::grid(1, 3)?
        .panel(0, 0, sibling)?
        .panel(0, 1, &nested)?
        .panel(0, 2, &nested)?
        .size(2450, 810);
    let path = |i| PanelPath::from((0, i)).panel(0, 0).facet(("all", "y"));
    let named = PanelPath::from((0, 1))
        .panel_named("study")
        .facet(("all", "y"));
    let missing = PanelPath::from((0, 1)).panel(0, 0).facet(("all", "x"));
    let layer = host.element_ref(ElementQuery::root().panel(named.clone()))?;
    assert_eq!(layer.panel(), &path(1));
    assert!(layer.is_occurrence_restricted());
    assert!(host
        .elements(ElementQuery::root().panel(missing.clone()))
        .is_err());
    let roles = host.data_roles_in(&named)?;
    let x = roles
        .iter()
        .find(|d| d.role() == Some(DataRole::X))
        .unwrap();
    assert_eq!(x.reference().owner(), Some(&layer.declaration()));
    host.data(x.reference().clone())?;
    assert_eq!(count.load(Ordering::Relaxed), 0);

    let frame = host.render_for_picking()?;
    let out = frame.output();
    assert!(frame.project_in(&missing, (10., 10.)).is_err());
    let pt = frame.project_in(&named, (10., 10.))?.unwrap();
    let other = frame.project_in(&path(2), (10., 10.))?.unwrap();
    assert!(pt.0 < other.0);
    let hits = frame.hit_test(pt)?;
    let mark = hits[0].element().unwrap().reference().unwrap();
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [904]);
    let points = host.element_ref(ElementQuery::children(&layer).role(ElementRole::Point))?;
    assert_eq!(mark, &points.row_id(904));
    out.text_metrics_in(&named, TextTarget::facet_strip(0))?;
    out.layout_report()?.rect(&RectRef::plot_area(path(2)))?;
    let before = count.load(Ordering::Relaxed);
    assert!(before > 0);
    let svg = out.encode(Format::svg())?;
    super::assert_unique_svg_ids(std::str::from_utf8(&svg).unwrap());
    assert_eq!(before, count.load(Ordering::Relaxed));

    let changed = host
        .edit_elements([mark.clone()], [ElementEdit::visible(false)])?
        .render_for_picking()?;
    let present = |i| {
        changed.elements().iter().any(|m| {
            m.panel() == &path(i)
                && m.reference()
                    .is_some_and(|r| r.selection() == Some(&ElementSelection::RowId(904)))
        })
    };
    assert!(!present(1));
    assert!(present(2));
    assert_eq!(out.encode(Format::svg())?, svg);
    Ok(())
}

#[test]
fn mounted_axes_use_local_targets_and_the_partition_domain() -> Result<()> {
    let keys = RawKeyValues::new("tag", ["1".into(), "1".into(), 1.into(), 1.into()])?;
    let split = FacetSpec::column(
        C::new("tag", ["B", "B", "A", "A"])?.with_key_values(KeyValues::Raw(keys))?,
    );
    let plot = Plot::scatter(
        N::new("x", [1., 2., 101., 102.]),
        N::new("y", [1., 2., 1., 2.]),
    )
    .x_ticks(vec![(1.5, Text::new("near")), (101.5, Text::new("far"))])
    .facet(split.clone())
    .axis_in(
        ViewTarget::panel(PanelPath::root().facet(1)),
        AxisRef::X,
        AxisOptions::new().label("local"),
    )?
    .x_label("shared");
    let mount = PanelPath::from((0, 1));
    let host = Canvas::grid(1, 2)?.panel(0, 1, &plot)?.size(2200, 520);
    let out = host.render()?;
    let title = TextTarget::axis_title(AxisRef::X);
    out.text_metrics_in(&mount, title.clone())?;
    out.text_metrics_in(&mount.clone().facet(1), title.clone())?;
    assert!(out
        .text_metrics_in(&mount.clone().facet("1"), title)
        .is_err());
    for path in [mount.clone().facet(1), mount.facet("1")] {
        for i in 0..2 {
            out.text_metrics_in(&path, TextTarget::tick_label(AxisRef::X, i))?;
        }
    }
    let free = plot.facet(split.scales(FacetScales::FreeX));
    let err = Canvas::grid(1, 1)?
        .panel(0, 0, free)?
        .size(1100, 520)
        .preflight()
        .unwrap_err();
    assert!(err.to_string().contains("outside resolved range"));
    Ok(())
}

#[test]
fn split_layer_edits_keep_the_source_facet_relative_to_each_mount() -> Result<()> {
    let plot = Plot::line(N::new("t", [0., 5., 0., 5.]), N::new("y", [1., 2., 1., 2.]))
        .facet(
            FacetSpec::column(C::new("site", ["B", "B", "all", "all"])?).scales(FacetScales::FreeY),
        )
        .point_layer(
            PointLayer::new(N::new("u", [2., 3., 4.]), N::new("v", [4., 91., 6.]))
                .split(C::new("s", ["B", "all", "B"])?)
                .labels(C::new("labels", ["apple", "pear", "mango"])?),
        );
    let host = Canvas::grid(1, 2)?
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?
        .size(1900, 510);
    let target = PanelPath::from((0, 1)).facet("all");
    let frame = host.render_for_picking()?;
    let hits = frame.hit_test(frame.project_in(&target, (3., 91.))?.unwrap())?;
    let layer = host.element_ref(ElementQuery::root().panel(target).slot(LayerSlot::Added(0)))?;
    assert!(hits
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&layer.row_slot(1))));
    let edited = host.edit_elements([layer], [ElementEdit::visible(false)])?;
    let bytes = edited.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(svg.matches("pear").count(), 1);
    assert_eq!(svg.matches("apple").count(), 2);
    Ok(())
}

#[test]
fn reordering_bound_levels_keeps_panel_edits_and_references_on_original_rows() -> Result<()> {
    use lichtung_plot::layout::FacetKey;
    let region = C::new("region", ["x", "y", "x"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("region", [true.into(), 1.into(), true.into()])?,
    ))?;
    let split = FacetSpec::grid(region, C::new("site", ["N", "S", "S"])?)?;
    let plot = Plot::scatter(N::new("x", [1., 2., 3.]), N::new("y", [1., 2., 3.]))
        .facet(split.clone())
        .size(1100, 700);
    let region_ref = plot
        .data_roles()?
        .into_iter()
        .find(|r| r.role() == Some(DataRole::FacetRow))
        .unwrap();
    let first = PanelPath::root().facet((1, "S"));
    let old = plot.element_ref(ElementQuery::root().panel(first.clone()))?;
    let plot = plot.edit_elements([old.clone()], [ElementEdit::visible(false)])?;
    let reordered = split
        .row_order([FacetKey::raw(1), FacetKey::raw(true)])?
        .column_order(["S", "N"])?;
    let moved = plot.facet(reordered);
    let region = moved.data(region_ref.reference())?;
    let lichtung_plot::data::DataPayload::RawKeys(keys) = region.value() else {
        panic!("expected original keys")
    };
    assert_eq!(keys.get(1), Some(Some(&1.into())));
    assert_eq!(moved.element_properties(&old)?.visible()?, Some(false));
    let report = moved.layout_report()?;
    let lead = report.rect(&RectRef::plot_area(first))?;
    let last = report.rect(&RectRef::plot_area(PanelPath::root().facet((true, "N"))))?;
    assert!(lead.left() < last.left() && lead.top() < last.top());
    assert!(report
        .rect(&RectRef::plot_area(PanelPath::root().facet((1, "N"))))
        .is_err());
    Ok(())
}

#[test]
fn derived_theme_measures_only_its_strip_and_clears_to_the_mounted_parent() -> Result<()> {
    use lichtung_plot::Theme;
    let parent = Theme::publication();
    let role = parent.typography().get_composition();
    let large = role.get_facet_header().clone().font_size(34.)?;
    let titles = role.clone().facet_header(large)?;
    let typography = parent.typography().clone().composition(titles)?;
    let custom = parent.customize().typography(typography).build()?;
    let plot = Plot::scatter(N::new("x", [0., 1., 0., 1.]), N::new("y", [0., 1., 0., 1.]))
        .facet(FacetSpec::column(C::new("site", ["all", "all", "B", "B"])?))
        .default_theme(Theme::science());
    let panel = PanelPath::root().facet("all");
    let host = |plot: &Plot<lichtung_plot::kind::Scatter>| {
        Canvas::grid(1, 1)?
            .panel(0, 0, plot)?
            .theme(parent.clone())
            .size(1200, 560)
            .render()
    };
    let height = |out: &lichtung_plot::Output, key: &str| -> Result<_> {
        Ok(out
            .text_metrics_in(
                &PanelPath::from((0, 0)).facet(key),
                TextTarget::facet_strip(0),
            )?
            .lines()[0]
            .logical_bounds()
            .height())
    };
    let before = host(&plot)?;
    let edited = plot.theme_in(panel.clone(), custom)?;
    let after = host(&edited)?;
    assert!(height(&after, "all")? > height(&before, "all")?);
    assert_eq!(
        height(&after, "B")?.to_bits(),
        height(&before, "B")?.to_bits()
    );
    let cleared = edited.theme_in(panel.clone(), None)?;
    assert!(cleared.get_theme_in(&panel)?.is_none());
    assert_eq!(cleared.get_default_theme(), Some(&Theme::science()));
    let svg = Format::svg().preserve_text(true);
    assert!(host(&cleared)?.encode(svg.clone())? == before.encode(svg)?);
    Ok(())
}
