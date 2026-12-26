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
    let observed = host.data(x.reference().clone())?;
    assert_eq!(observed.numeric()?.get(2), Some(Some(10.)));
    assert_eq!(count.load(Ordering::Relaxed), 0);

    let frame = host.render_for_picking()?;
    let out = frame.output();
    assert!(frame.project_in(&missing, (10., 10.)).is_err());
    let pt = frame.project_in(&named, (10., 10.))?.unwrap();
    let other = frame.project_in(&path(2), (10., 10.))?.unwrap();
    assert!(pt.0 < other.0);
    let other_hit = frame.hit_test(other)?;
    assert_eq!(other_hit[0].panel(), &path(2));
    assert_eq!(other_hit[0].source_rows().unwrap().as_slice(), [904]);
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
    assert_eq!(
        frame.hit_test(pt)?[0].element().unwrap().reference(),
        Some(mark)
    );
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
    let common = out
        .text_metrics_in(&mount, title.clone())?
        .visible_bounds()
        .unwrap();
    let local = out
        .text_metrics_in(&mount.clone().facet(1), title.clone())?
        .visible_bounds()
        .unwrap();
    assert!(common.top() > local.top());
    assert!(out
        .text_metrics_in(&mount.clone().facet("1"), title)
        .is_err());
    for path in [mount.clone().facet(1), mount.facet("1")] {
        for i in 0..2 {
            assert!(out
                .text_metrics_in(&path, TextTarget::tick_label(AxisRef::X, i))?
                .visible_bounds()
                .is_some());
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
fn range_claims_require_occupied_unclaimed_facet_axes() -> Result<()> {
    use lichtung_plot::{layout::FacetEmpty, scales::RangeShare::Domain};
    let split = FacetSpec::grid(C::new("site", ["N", "S"])?, C::new("run", ["a", "b"])?)?;
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 4.]));
    let anchor = PanelPath::from((0, 0));
    let a = anchor.clone().facet(("N", "a"));
    let alias = PanelPath::from("study").facet(("N", "a"));
    let hole = anchor.clone().facet(("N", "b"));
    for empty in [FacetEmpty::Drop, FacetEmpty::Keep] {
        let mut child = Canvas::grid(1, 1)?
            .panel(
                0,
                0,
                plot.clone()
                    .facet(split.clone().empty(empty).scales(FacetScales::FreeX)),
            )?
            .name_panel(0, 0, "study")?;
        assert!(child
            .declare_range_group(AxisRef::X, Domain, [anchor.clone()])
            .unwrap_err()
            .to_string()
            .contains("requires one terminal facet key"));
        assert!(child
            .declare_range_group(AxisRef::X, Domain, [hole.clone()])
            .unwrap_err()
            .to_string()
            .contains("requires an occupied facet panel"));
        let err = child
            .declare_range_group(AxisRef::Y, Domain, [a.clone()])
            .unwrap_err();
        assert!(err.to_string().contains("FreeY"), "{err}");
        assert!(child
            .declare_range_group(AxisRef::X, Domain, [a.clone(), alias.clone()])
            .unwrap_err()
            .to_string()
            .contains("repeats panel"));
        child.declare_range_group(AxisRef::X, Domain, [alias.clone()])?;
        assert!(child
            .place_panel(0, 0, 1, 1, &plot, true)
            .unwrap_err()
            .to_string()
            .contains("required by a nested Canvas range group"));
        let mut parent = Canvas::grid(1, 1)?.panel(0, 0, &child)?;
        let claimed = anchor.clone().panel(0, 0).facet(("N", "a"));
        let free = anchor.clone().panel_named("study").facet(("S", "b"));
        assert!(parent
            .declare_range_group(AxisRef::X, Domain, [free.clone(), claimed])
            .unwrap_err()
            .to_string()
            .contains("repeats panel"));
        parent.declare_range_group(AxisRef::X, Domain, [free])?;
        child.clear_range_group_in_place(&AxisRef::X)?;
        child.place_panel(0, 0, 1, 1, &plot, true)?;
    }
    Ok(())
}

#[test]
fn mounted_facet_ranges_share_the_selected_domain_and_tightest_tick_view() -> Result<()> {
    use lichtung_plot::{coordinates::TickGeneration, scales::RangeShare};
    let split = FacetSpec::column(C::new("site", ["a", "a", "b", "b"])?)
        .column_order(["b", "a"])?
        .scales(FacetScales::Free);
    let plot = Plot::scatter(
        N::new("x", [1., 2., 11., 12.]),
        N::new("y", [1., 2., 10., 11.]),
    )
    .facet(split)
    .axis_in(
        ViewTarget::facet("a"),
        AxisRef::X,
        AxisOptions::new().limits(0., 4.)?,
    )?;
    let child = Canvas::grid(1, 1)?
        .panel(0, 0, &plot)?
        .name_panel(0, 0, "study")?;
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let events = calls.clone();
    let peer = Plot::scatter(N::new("x", [1., 3.]), N::new("y", [1., 2.])).x_tick_generation(
        TickGeneration::function(move |view| {
            assert!(view.owner().is_shared());
            events.lock().unwrap().push(view.span());
            Ok(vec![1.].into())
        }),
    );
    let a = PanelPath::from((0, 0)).facet("a");
    let other = PanelPath::from((0, 1)).panel_named("study");
    let b = other.clone().facet("b");
    let direct = PanelPath::from((0, 2));
    let frame = Canvas::grid(1, 3)?
        .size(2200, 620)
        .panel(0, 0, plot)?
        .panel(0, 1, child)?
        .panel(0, 2, peer)?
        .range_group_with(AxisRef::X, RangeShare::Ticks, [direct.clone(), a.clone()])?
        .range_group(AxisRef::Y, [a.clone(), b.clone()])?
        .render_for_picking()?;
    let out = frame.output();
    let area = |p: &PanelPath| out.layout_report()?.rect(&RectRef::plot_area(p));
    let tight = area(&a)?.width();
    assert!(tight < area(&direct)?.width());
    for path in [&a, &direct] {
        let r = area(path)?;
        let x = frame.project_in(path, (1., 1.5))?.unwrap().0;
        assert!(((x - r.left()) / r.width() - 0.25).abs() < 0.001);
        let label = out
            .text_metrics_in(path, TextTarget::tick_label(AxisRef::X, 0))?
            .page_ink_bounds()
            .unwrap();
        assert!((label.left() + label.width() / 2. - x).abs() < 0.01);
    }
    let y = |p: &PanelPath, x| -> Result<f64> {
        let r = area(p)?;
        Ok((frame.project_in(p, (x, 1.5))?.unwrap().1 - r.top()) / r.height())
    };
    assert!((y(&a, 1.)? - y(&b, 11.)?).abs() < 0.001);
    assert!((y(&a, 1.)? - y(&other.facet("a"), 1.)?).abs() > 0.2);
    assert_eq!(
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|s| (**s - tight).abs() < 0.001)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn facet_scale_groups_use_each_layers_original_slots() -> Result<()> {
    use lichtung_plot::{
        elements::Overlay,
        scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare},
    };
    let domains = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = domains.clone();
    let format = NumericFormat::default().set_function(move |ctx| {
        seen.lock()
            .unwrap()
            .push(ctx.domain().unwrap().scale_limits());
        ctx.format_builtin()
    });
    let host = Plot::scatter(N::new("x", [1., 2., 3., 4.]), N::new("y", [1., 2., 3., 4.]))
        .source_rows(SourceRows::new([60, 101, 5, 33])?)
        .point_color(ColorChannel::numeric(N::new("v", [1000., 2., 2000., 4.])))
        .color_label_format(format.clone())
        .facet(FacetSpec::column(C::new("site", ["b", "a", "b", "a"])?).column_order(["a", "b"])?);
    let points = Plot::scatter(N::new("x", [1., 2., 3.]), N::new("y", [1., 2., 3.]))
        .point_color(ColorChannel::numeric(N::new("v", [4., 4000., 8.])))
        .color_label_format(format);
    let plot = host
        .overlay_with(points, Overlay::split(C::new("site", ["a", "b", "a"])?))?
        .size(1400, 520);
    let color = |site, slot| {
        ScaleRef::at(
            PanelPath::root().facet(site),
            slot,
            ScaleChannel::PointColor,
        )
    };
    let primary = color("a", LayerSlot::Primary);
    let added = color("a", LayerSlot::Added(0));
    assert_eq!(plot.get_scale(&primary), Some((2., 4.)));
    assert_eq!(plot.get_scale(&added), Some((4., 8.)));
    for share in [ScaleShare::Full, ScaleShare::Domain] {
        let grouped = plot
            .clone()
            .scale_group_with(share, [primary.clone(), added.clone()])?;
        assert_eq!(grouped.get_scale(&primary), Some((2., 8.)));
        assert_eq!(grouped.get_scale(&added), Some((2., 8.)));
        assert_eq!(
            grouped.get_scale(&color("b", LayerSlot::Primary)),
            Some((1000., 2000.))
        );
        assert_eq!(
            grouped.get_scale(&color("b", LayerSlot::Added(0))),
            Some((4000., 4000.))
        );
        let out = grouped.render()?;
        out.text_metrics(TextTarget::scale_title(primary.clone()))?;
        assert_eq!(
            out.text_metrics(TextTarget::scale_title(added.clone()))
                .is_ok(),
            share == ScaleShare::Domain
        );
        let mut actual = domains.lock().unwrap();
        actual.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut expected = vec![(2., 8.), (1000., 2000.), (4000., 4000.)];
        if share == ScaleShare::Domain {
            expected.insert(0, (2., 8.));
        }
        assert_eq!(*actual, expected);
        actual.clear();
    }
    Ok(())
}

#[test]
fn a_shared_category_moves_only_the_addressed_facets_guide_slot() -> Result<()> {
    use lichtung_plot::scales::{ColorChannel, ScaleChannel, ScaleRef, ScaleShare};
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]))
        .point_color(ColorChannel::categorical(C::new("v", ["two", "two"])?))
        .facet(FacetSpec::column(C::new("site", ["b", "a"])?));
    let peer = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]))
        .point_color(ColorChannel::categorical(C::new("v", ["one", "two"])?));
    let color = |panel| ScaleRef::at(panel, LayerSlot::Primary, ScaleChannel::PointColor);
    let site = |col, name: &str| color(PanelPath::from((0, col)).facet(name));
    let out = Canvas::grid(1, 3)?
        .size(1800, 560)
        .panel(0, 0, peer)?
        .panel(0, 1, plot.clone())?
        .panel(0, 2, plot)?
        .scale_group_with(
            ScaleShare::Full,
            [color(PanelPath::from((0, 0))), site(1, "a")],
        )?
        .render()?;
    // "one" reserves slot 0 in the shared scale but is absent from site a.
    let has = |key, i| {
        out.text_metrics(TextTarget::scale_entry(key, i))
            .is_ok_and(|m| m.visible_bounds().is_some())
    };
    assert!(has(site(1, "a"), 1));
    assert!(!has(site(1, "a"), 0));
    assert!(has(site(1, "b"), 0));
    assert!(has(site(2, "a"), 0));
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
    assert_eq!(svg.matches("mango").count(), 2);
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
    let frame = moved.render_for_picking()?;
    let point_panels = frame
        .elements()
        .iter()
        .filter(|p| p.role() == ElementRole::Point)
        .map(lichtung_plot::elements::PickedElement::panel)
        .collect::<Vec<_>>();
    assert_eq!(point_panels.len(), 2);
    for site in ["S", "N"] {
        assert!(point_panels.contains(&&PanelPath::root().facet((true, site))));
    }
    let report = frame.output().layout_report()?;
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
    let reset = host(&cleared)?;
    for name in ["B", "all"] {
        let path = PanelPath::from((0, 0)).facet(name);
        assert_eq!(
            reset.text_metrics_in(&path, TextTarget::facet_strip(0))?,
            before.text_metrics_in(&path, TextTarget::facet_strip(0))?
        );
        assert_eq!(
            reset.layout_report()?.rect(&RectRef::plot_area(&path))?,
            before.layout_report()?.rect(&RectRef::plot_area(&path))?
        );
    }
    Ok(())
}

#[test]
fn sparse_span_tracks_use_the_widest_scaled_window_in_display_order() -> Result<()> {
    use lichtung_plot::{coordinates::AxisScale, layout::FacetSpace};
    let split = FacetSpec::grid(
        C::new("site", ["N", "N", "N", "N", "S", "S"])?,
        C::new("rep", ["a", "a", "b", "b", "a", "a"])?,
    )?
    .column_order(["b", "a"])?
    .scales(FacetScales::Free);
    assert_eq!(split.get_space(), FacetSpace::Equal);
    let mut edited = Plot::scatter(
        N::new("x", [2., 8., 2., 8000., 2., 80.]),
        N::new("y", [0., 2., 0., 1., 0., 6.]),
    )
    .facet(split.space(FacetSpace::ByBoth));
    for (key, upper) in [(("N", "a"), 10.), (("N", "b"), 10000.), (("S", "a"), 100.)] {
        edited = edited.axis_in(
            ViewTarget::facet(key),
            AxisRef::X,
            AxisOptions::new()
                .scale(AxisScale::Log10)
                .limits(1., upper)?
                .reversed(key.0 == "S"),
        )?;
    }
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, edited)?
        .name_panel(0, 0, "study")?;
    let host = Canvas::grid(1, 1)?.panel(0, 0, nested)?.size(1800, 1240);
    let frame = host.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let path = |key: (&str, &str)| PanelPath::from((0, 0)).panel_named("study").facet(key);
    let area = |key| report.rect(&RectRef::plot_area(path(key)));
    let na = area(("N", "a"))?;
    let nb = area(("N", "b"))?;
    let sa = area(("S", "a"))?;
    assert!(area(("S", "b")).is_err());
    assert!(nb.left() < na.left() && na.top() < sa.top());
    // Column a spans max(1,2) decades, b spans four. Row N's largest
    // automatic range is one third of S's; the hole contributes nothing.
    let q = 1. / 1024.;
    assert!((na.left() - sa.left()).abs() < q && (na.width() - sa.width()).abs() < q);
    assert!((nb.width() - 2. * na.width()).abs() <= 2. * q);
    assert!((sa.height() - 3. * na.height()).abs() <= 3. * q);
    let panel = path(("S", "a"));
    let at = |x| frame.project_in(&panel, (x, 1.));
    assert!(at(2.)?.unwrap().0 > at(80.)?.unwrap().0);
    assert!((at(10.)?.unwrap().0 - sa.left() - sa.width() / 2.).abs() <= q);
    Ok(())
}

#[test]
fn natural_facet_space_compares_exact_durations_across_temporal_origins() -> Result<()> {
    use lichtung_plot::{data::TimeValues, layout::FacetSpace};
    let epoch = 1_800_000_000_000_000_123_i128;
    // Below the epoch's float precision, then above the exact display
    // threshold where both prepared projections normalize to [0, 1].
    for delta in [5, 10_000_000_000_000_000] {
        let plot = Plot::scatter(
            TimeValues::unix_ns(
                "clock",
                [
                    Some(epoch),
                    Some(epoch + delta),
                    Some(-epoch),
                    Some(-epoch + 2 * delta),
                ],
            )?,
            N::new("y", [1., 2., 3., 4.]),
        )
        .facet(
            FacetSpec::column(C::new("site", ["A", "A", "B", "B"])?)
                .scales(FacetScales::FreeX)
                .space(FacetSpace::ByXSpan),
        );
        let frame = plot.render_for_picking()?;
        let report = frame.output().layout_report()?;
        for (site, start, y) in [("A", epoch, 1.), ("B", -epoch, 3.)] {
            let path = PanelPath::root().facet(site);
            let at = frame
                .project_in(
                    &path,
                    (lichtung_plot::data::Timestamp::from_unix_ns(start)?, y),
                )?
                .unwrap();
            assert!(frame.hit_test(at)?.iter().any(|hit| hit.panel() == &path
                && hit
                    .element()
                    .is_some_and(|e| e.role() == ElementRole::Point)));
        }
        let width = |site: &str| {
            report
                .rect(&RectRef::plot_area(PanelPath::root().facet(site)))
                .map(lichtung_plot::layout::Rect::width)
        };
        assert!((width("B")? - 2. * width("A")?).abs() <= 2. / 1024.);
    }
    Ok(())
}

#[test]
fn selected_paths_reject_a_missing_cross_even_when_both_keys_survive() -> Result<()> {
    use lichtung_plot::layout::PanelSelection;
    let split = |columns: [&str; 3]| {
        FacetSpec::grid(
            C::new("region", ["N", "N", "S"])?,
            C::new("station", columns)?,
        )
    };
    let plot = Plot::scatter(N::new("x", [1., 2., 3.]), N::new("y", [4., 5., 6.]))
        .facet(split(["A", "B", "B"])?.column_order(["B", "A"])?);
    let north = PanelSelection::new().row("N");
    let selected = plot.select_panels(&north)?;
    let panel = |site: &str| PanelPath::root().facet(("N", site));
    assert_eq!(selected, ViewTarget::members([panel("B"), panel("A")])?);
    let changed = split(["A", "A", "B"])?;
    let current = plot.clone().facet(changed.clone());
    assert_eq!(
        current.select_panels(&north)?,
        ViewTarget::panel(panel("A"))
    );
    let edit = |p: Plot<lichtung_plot::kind::Scatter>| {
        p.axis_in(
            selected.clone(),
            AxisRef::Y,
            AxisOptions::new().label("north"),
        )
    };
    let Err(error) = edit(current) else {
        panic!("accepted a missing cross")
    };
    assert!(error.to_string().contains("no actual panel"));
    let stale = edit(plot)?.facet(changed);
    assert!(stale
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("no actual panel"));
    Ok(())
}

#[test]
fn outer_tick_labels_follow_the_occupied_edges_after_reordering() -> Result<()> {
    use lichtung_plot::layout::{FacetAxes, FacetLayout};
    let plot = Plot::scatter(N::new("x", [1., 3.]), N::new("y", [3., 1.]))
        .x_ticks(vec![(2., Text::new("middle x"))])
        .y_ticks(vec![(2., Text::new("middle y"))]);
    let series = Plot::facet_series(
        [
            (("S", "A"), &plot),
            (("N", "B"), &plot),
            (("N", "A"), &plot),
        ],
        FacetLayout::grid(),
    )?
    .facet_axes(FacetAxes::OuterLabels)
    .row_order(["N", "S"])?
    .size(960, 840);
    let check = |out: &lichtung_plot::Output| -> Result<()> {
        for (key, x, y) in [
            (("N", "A"), false, true),
            (("N", "B"), true, false),
            (("S", "A"), true, true),
        ] {
            let panel = PanelPath::root().facet(key);
            for (axis, visible) in [(AxisRef::X, x), (AxisRef::Y, y)] {
                let m = out.text_metrics_in(&panel, TextTarget::tick_label(axis, 0))?;
                assert_eq!(!m.is_hidden(), visible, "{key:?}");
                assert_eq!(m.visible_bounds().is_some(), visible, "{key:?}");
            }
        }
        Ok(())
    };
    check(&series.render()?)?;
    let split = FacetSpec::grid(
        C::new("r", ["S", "S", "N", "N", "N", "N"])?,
        C::new("c", ["A", "A", "B", "B", "A", "A"])?,
    )?
    .row_order(["N", "S"])?
    .axes(FacetAxes::Outer);
    let partition = Plot::scatter(
        N::new("x", [1., 3., 1., 3., 1., 3.]),
        N::new("y", [3., 1., 3., 1., 3., 1.]),
    )
    .x_ticks(vec![(2., Text::new("middle x"))])
    .y_ticks(vec![(2., Text::new("middle y"))])
    .facet(split)
    .size(960, 840);
    check(&partition.render()?)
}

#[test]
fn kept_cross_has_a_themed_panel_but_no_scientific_occurrence() -> Result<()> {
    use lichtung_plot::{
        coordinates::Axis,
        layout::{FacetEmpty, FacetSpace, PaintRole},
        Theme,
    };
    let split = FacetSpec::grid(
        C::new("row", ["N", "N", "S", "S"])?,
        C::new("col", ["a", "a", "b", "b"])?,
    )?
    .column_order(["b", "a"])?
    .scales(FacetScales::Free)
    .space(FacetSpace::ByBoth);
    assert_eq!(split.get_empty(), FacetEmpty::Drop);
    let source = Plot::scatter(N::new("x", [1., 2., 1., 3.]), N::new("y", [1., 2., 1., 3.]))
        .facet(split.clone().empty(FacetEmpty::Keep))
        .theme_in(ViewTarget::facet(("N", "b")), Theme::publication())?;
    let anchor = PanelPath::from((0, 0));
    let hole = anchor.clone().facet(("N", "b"));
    let page = Canvas::grid(1, 2)?.panel(0, 0, &source)?.size(2960, 970);
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let layout = out.layout_report()?;
    let panel = layout.rect(&RectRef::panel(&hole))?;
    let below = layout.rect(&RectRef::plot_area(anchor.facet(("S", "b"))))?;
    assert!(panel.top() < below.top());
    assert!((panel.width() - below.width()).abs() < 1. / 1024.);
    assert!((panel.height() * 2. - below.height()).abs() <= 2. / 1024.);
    assert!(layout
        .paint_order()
        .iter()
        .any(|batch| batch.owner() == &hole && batch.role() == PaintRole::PanelSurface));
    assert!(out
        .text_metrics_in(&hole, TextTarget::facet_strip(0))?
        .visible_bounds()
        .is_some());
    assert!(!frame
        .elements()
        .iter()
        .any(|e| e.panel() == &hole && e.role() == ElementRole::Point));
    assert!(layout.rect(&RectRef::plot_area(&hole)).is_err());
    assert!(frame.project_in(&hole, (1., 1.)).is_err());
    let err = page
        .panel(0, 1, Axis::from_panel(hole, AxisRef::X))?
        .preflight()
        .unwrap_err();
    assert!(err.to_string().contains("no occupied"), "{err}");
    let err = source.facet(split).preflight().unwrap_err();
    assert!(err.to_string().contains("theme_in"), "{err}");
    Ok(())
}

#[test]
fn explicit_empty_notes_freeze_at_each_mount_without_broadcast_or_data() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataCoordinate,
        elements::PlotTextAnnotation,
        layout::FacetEmpty,
        text::{TextCoordinate, TextPosition},
    };
    let grid = FacetSpec::grid(C::new("row", ["N", "S"])?, C::new("col", ["a", "b"])?)?;
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [2., 1.]))
        .facet(grid.clone().empty(FacetEmpty::Keep));
    let local = PanelPath::root().facet(("N", "b"));
    let data = PlotTextAnnotation::at(
        TextPosition::new(
            TextCoordinate::data(DataCoordinate::numeric(1.)?),
            TextCoordinate::data_area_fraction(0.5)?,
        ),
        "data",
    )?
    .facet(("N", "b"));
    assert!(data
        .validate_target(&plot)
        .unwrap_err()
        .to_string()
        .contains("projection"));
    let note = PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "no sample")?.target(local);
    note.validate_target(&plot)?;
    let plot = plot
        .text_annotation(
            PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "live")?
                .target(ViewTarget::each()),
        )
        .text_annotation(note);
    let page = Canvas::grid(1, 2)?
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?
        .size(2260, 960);
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let error = plot.facet(grid).preflight().unwrap_err();
    assert!(error
        .to_string()
        .contains("panel annotation: no actual panel"));
    for col in 0..2 {
        let hole = PanelPath::from((0, col)).facet(("N", "b"));
        assert!(out
            .text_metrics_in(&hole, TextTarget::panel_annotation(0))
            .is_err());
        let metrics = out.text_metrics_in(&hole, TextTarget::panel_annotation(1))?;
        let mut hits = frame.elements().iter().filter(|e| e.panel() == &hole);
        let note = hits.next().unwrap();
        assert!(hits.next().is_none());
        assert_eq!(note.role(), ElementRole::Text);
        assert!(note.data_position().is_none() && note.source_rows().is_none());
        let leaf = note.reference().unwrap();
        assert_eq!(metrics, out.text_metrics(leaf)?);
        assert_eq!(
            metrics.visible_bounds(),
            out.drawn_element(leaf)?.ink_bounds()
        );
    }
    Ok(())
}

#[test]
fn facet_component_rails_bind_only_selected_original_pairs() -> Result<()> {
    use super::canvases::nodes_by_role;
    use lichtung_plot::{
        coordinates::AxisSide,
        layout::{ComponentOptions, FacetEmpty, LayoutRole},
        Element,
    };
    let plot = Plot::scatter(N::new("x", [1., 2., 3., 4.]), N::new("y", [2., 3., 4., 5.]));
    let fixed = plot.clone().size(260, 210).render()?;
    let tags = C::new("tag", ["a", "a", "b", "b"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("tag", [1.into(), 1.into(), "1".into(), "1".into()])?,
    ))?;
    let host = plot.facet(
        FacetSpec::grid(tags, C::new("col", ["A", "A", "B", "B"])?)?
            .column_order(["B", "A"])?
            .empty(FacetEmpty::Keep),
    );
    let a = PanelPath::root().facet((1, "A"));
    let b = PanelPath::root().facet(("1", "B"));
    let right = ComponentOptions::side(AxisSide::Right).gap(4.)?;
    let Err(error) = host.clone().component_with(&fixed, right) else {
        panic!("accepted implicit facet selection")
    };
    assert!(error
        .to_string()
        .contains("requires a facet or explicit target"));
    let Err(error) = host
        .clone()
        .component_with(&fixed, right.target(ViewTarget::facet((1, "B"))))
    else {
        panic!("placed rail on empty cross")
    };
    assert!(error.to_string().contains("no actual panel at facet"));
    let target = ViewTarget::members([a.clone(), b.clone()])?;
    let with_text = host
        .clone()
        .component_with(Text::new("Selected"), right.target(target.clone()))?;
    let view = with_text.get_components().get(0).unwrap();
    assert_eq!(view.get_target(), Some(&target));
    let plot = host
        .component(view)?
        .component_with(&fixed, right.target(a.clone()))?
        .component_with(Element::text(Text::new("OnlyB")), right.target(b.clone()))?;
    let query = || ElementQuery::root().role(ElementRole::Text);
    assert!(plot.elements(query().panel(a.clone()))?.is_empty());
    let element = plot.element_ref(query().panel(b.clone()))?;
    assert_eq!(plot.element_info(&element)?.occurrence(), Some(&b));
    let frame = plot.render_for_picking()?;
    assert!(frame
        .elements()
        .iter()
        .any(|e| e.reference() == Some(&element)));
    let out = frame.output();
    let report = out.layout_report()?;
    let rails = nodes_by_role(report, LayoutRole::ComponentRail);
    assert_eq!(rails.len(), 4);
    for panel in [a, b] {
        let area = report.rect(&RectRef::plot_area(panel))?;
        assert_eq!(
            rails
                .iter()
                .filter(|node| {
                    let track = node.allocated();
                    track.left() >= area.left() + area.width()
                        && track.top() < area.top() + area.height()
                        && track.top() + track.height() > area.top()
                })
                .count(),
            2
        );
    }
    let text = nodes_by_role(report, LayoutRole::TextPanel);
    assert_eq!(text.len(), 2);
    for node in text {
        assert!(out
            .text_metrics_in(node.owner(), TextTarget::text_panel_body())?
            .page_ink_bounds()
            .is_some());
    }
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert_eq!(String::from_utf8_lossy(&svg).matches("Selected").count(), 2);
    Ok(())
}

#[test]
fn facet_component_ticks_borrow_the_selected_sibling_at_each_mount() -> Result<()> {
    use super::canvases::{nodes_by_role, rail_tick};
    use lichtung_plot::{
        coordinates::{Axis, AxisValue, TickGeneration, Ticks},
        layout::{FacetCell, LayoutRole},
    };
    let supplier = PanelPath::root().facet("later");
    let plot = Plot::scatter(
        N::new("x", [0., 100., 0., 100.]),
        N::new("y", [1., 2., 1., 2.]),
    )
    .facet(
        FacetSpec::column(C::new("site", ["host", "host", "later", "later"])?)
            .scales(FacetScales::FreeX),
    )
    .x_limits(0., 100.)
    .x_tick_generation(TickGeneration::function(|ctx| {
        let value = if ctx.owner().facet_cell() == Some(&FacetCell::single("later")) {
            75.
        } else {
            25.
        };
        Ok(vec![value].into())
    }))
    .component_with(
        Ticks::major(&Axis::from_panel(supplier, AxisRef::X)),
        ViewTarget::facet("host"),
    )?
    .component_with(
        Ticks::major(&Axis::from_panel(PanelPath::root(), AxisRef::X)),
        ViewTarget::each(),
    )?;
    let chart = Canvas::grid(1, 1)?.panel(0, 0, &plot)?;
    let frame = Canvas::grid(1, 2)?
        .size(1860, 650)
        .subgrid(0, 0, &chart)?
        .subgrid(0, 1, &chart)?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let spines = nodes_by_role(report, LayoutRole::AxisSpine);
    assert_eq!(spines.len(), 6);
    let mut expected = Vec::new();
    for col in 0..2 {
        let base = PanelPath::from((0, col)).panel(0, 0);
        for (facet, value) in [("host", 25.), ("host", 75.), ("later", 75.)] {
            let path = base.clone().facet(facet);
            let x = frame.project_in(&path, (value, 1.5))?.unwrap().0;
            expected.push((x, AxisValue::Numeric(value)));
        }
    }
    for spine in spines {
        let s = spine.allocated();
        let ink = frame
            .output()
            .text_metrics_in(spine.owner(), TextTarget::tick_label(AxisRef::X, 0))?
            .page_ink_bounds()
            .unwrap();
        let x = ink.left() + ink.width() / 2.;
        let tick = rail_tick(&frame, spine.owner(), (x, s.top() + 2.))?;
        let match_at = expected
            .iter()
            .position(|(at, val)| (at - x).abs() < 0.01 && tick.value() == Some(val))
            .expect("missing or misplaced facet rail tick");
        expected.swap_remove(match_at);
    }
    assert!(expected.is_empty());
    Ok(())
}

#[test]
fn projected_scatter_picks_the_original_observation_after_two_gathers() -> Result<()> {
    use lichtung_plot::data::{DataSourceInfo, MemberAddress, PanelInputs};
    let source = DataSourceInfo::direct(vec![3]);
    let panel = PanelInputs::new()
        .numeric(
            DataRole::X,
            N::new("time", [0., 1., 2.]).with_source_slots(source.clone(), vec![2, 0, 1])?,
        )?
        .numeric("v", N::nullable("reading", [Some(0.), None, Some(8.)]))?
        .source_rows(SourceRows::new([10, 11, usize::MAX])?)?
        .project(PanelPath::root().facet("N"), &[1, 0, 2])?;
    let x = panel.x()?.select(&[2, 0])?;
    let y = panel.numeric("v")?.select(&[2, 0])?;
    let plot = Plot::scatter(x, y);
    assert!(plot.data(panel.values("v")?.info().reference()).is_err());
    drop(panel);
    let x = plot.data(DataRole::X)?;
    assert_eq!(x.info().source(), Some(source.reference()));
    assert_eq!(x.numeric()?.row_slot(0), Some(2));
    let members = x.members(MemberAddress::RowId(usize::MAX))?.unwrap();
    assert_eq!(
        members.entries()[0].members().unwrap()[0].address(),
        &MemberAddress::Slot(1)
    );
    assert_eq!(plot.data(DataRole::Y)?.numeric()?.get(1), Some(None));
    let frame = plot.render_for_picking()?;
    let point = frame
        .elements()
        .iter()
        .find(|p| p.role() == ElementRole::Point)
        .unwrap();
    let bounds = point.visible_bounds().unwrap();
    let center = (
        bounds.left() + bounds.width() / 2.,
        bounds.top() + bounds.height() / 2.,
    );
    let projected = frame.project((2., 8.))?.unwrap();
    assert!((center.0 - projected.0).abs() < 0.01 && (center.1 - projected.1).abs() < 0.01);
    assert_eq!(
        frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::Point)
            .count(),
        1
    );
    let reference = point.declaration().unwrap();
    assert!(frame
        .hit_test_with_radius(center, 1.)?
        .iter()
        .any(|hit| hit.element().and_then(|el| el.reference())
            == Some(&reference.row_id(usize::MAX))));
    assert!(!frame
        .output()
        .drawn_element(&reference.row_slot(2))?
        .is_empty());
    assert!(frame
        .output()
        .drawn_element(&reference.row_slot(0))
        .is_err());
    Ok(())
}

#[test]
fn projected_ids_require_a_shared_domain_and_order_through_role_replacement() -> Result<()> {
    use lichtung_plot::data::PanelInputs;
    let inputs = || {
        PanelInputs::new()
            .numeric("v", N::new("reading", [1.; 3]))?
            .category(DataRole::Hue, C::new("site", ["a"; 3])?)?
            .source_rows(SourceRows::new([10, 11, 12])?)
    };
    let parent = inputs()?;
    let panel = parent.project(PanelPath::root(), &[2, 0])?;
    let v = panel.numeric("v")?;
    let mixed = Plot::scatter(v.clone(), N::new("reading", [1.; 2]));
    assert!(mixed.data(DataRole::Y)?.source_rows().is_none());
    let plot = Plot::scatter(v.clone(), v);
    let other = inputs()?.project(PanelPath::root(), &[2, 0])?;
    let detached = plot.hue(other.category(DataRole::Hue)?);
    assert!(detached.data(DataRole::Hue)?.source_rows().is_none());
    let reversed = detached.hue(panel.category(DataRole::Hue)?.select(&[1, 0])?);
    assert!(reversed.data(DataRole::X)?.source_rows().is_none());
    let restored = reversed.hue(
        parent
            .project(PanelPath::root(), &[2, 0])?
            .category(DataRole::Hue)?,
    );
    assert_eq!(
        restored
            .data(DataRole::Hue)?
            .source_rows()
            .unwrap()
            .as_slice(),
        &[12, 10]
    );
    let rebound = restored.source_rows(SourceRows::new([80, 90])?);
    assert_eq!(panel.source_rows().unwrap().as_slice(), [12, 10]);
    let reused = Plot::scatter(
        rebound.data(DataRole::X)?.numeric()?,
        rebound.data(DataRole::Y)?.numeric()?,
    );
    assert_eq!(
        reused.data(DataRole::X)?.source_rows().unwrap().as_slice(),
        &[80, 90]
    );
    Ok(())
}
