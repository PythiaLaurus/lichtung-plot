use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Arc,
};

use lichtung_plot::{
    data::{DataRole, PanelData, PanelDraw, PanelInputs, PanelRole, SourceRows},
    elements::{ElementQuery, ElementRole, LayerSlot},
    layout::{FacetMargin, FacetSpec, PanelPath},
    recipe::Recipe,
    CategoryValues, NumericValues, Plot, Result,
};

#[test]
fn adding_subtotals_keeps_existing_owners_and_draws_only_new_members() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let inputs = PanelInputs::new()
        .numeric("t", NumericValues::new("time", [1., 2., 3.]))?
        .numeric("v", NumericValues::new("value", [3., 6., 4.]))?
        .source_rows(SourceRows::new([12, 90, 44])?)?;
    let groups = FacetSpec::column(CategoryValues::new("arm", ["all", "B", "all"])?);
    let base = Plot::facet_map(groups, inputs, move |s: &PanelData| {
        n.fetch_add(1, Relaxed);
        Ok(Plot::scatter(s.numeric("t")?, s.numeric("v")?))
    })?;
    let key = PanelPath::root().facet("all");
    let query = || {
        ElementQuery::root()
            .slot(LayerSlot::Primary)
            .panel(key.clone())
    };
    let before = base.element_ref(query())?;
    let root = base
        .column_order(["B", "all"])?
        .facet_margins(["arm"])?
        .facet_margins(["arm"])?;
    assert_eq!(root.element_ref(query())?, before);
    let total = root.get_panel(&PanelPath::root().facet(FacetMargin::total()))?;
    let rows = |p: &Plot| -> Result<Vec<usize>> {
        Ok(p.data(DataRole::Y)?.source_rows().unwrap().iter().collect())
    };
    assert_eq!(rows(&root.get_panel(&key)?)?, [12, 44]);
    assert_eq!(rows(&total)?, [12, 90, 44]);
    let picks = root.render_for_picking()?;
    let path = PanelPath::root().facet(FacetMargin::total());
    let xy = picks.project_in(&path, (2., 6.))?.unwrap();
    assert_eq!(
        picks.hit_test(xy)?[0].source_rows().unwrap().as_slice(),
        [90]
    );
    assert_eq!(calls.load(Relaxed), 3);
    Ok(())
}

#[test]
fn existing_draws_keep_their_mounts_and_edits_among_projected_layers() -> Result<()> {
    use lichtung_plot::{
        data::PanelDrawKind,
        elements::{ElementEdit, LayerOrder, ViewTarget},
        layout::{FacetMapMode, FacetMarginMode},
    };
    let fit = Plot::line(
        NumericValues::new("x", [0., 4.]),
        NumericValues::new("fit", [2., 5.]),
    )
    .source_rows(SourceRows::new([70, 71])?);
    let observations = |s: &PanelData| Ok(Plot::scatter(s.numeric("v")?, s.numeric("v")?));
    let a = PanelPath::root().facet("A");
    let b = PanelPath::root().facet("B");
    let total = PanelPath::root().facet(FacetMargin::total());
    let erased = fit.clone().erase();
    let root = Plot::facet_map(
        FacetSpec::column(CategoryValues::new("site", ["A", "B", "A"])?),
        [NumericValues::new("v", [2., 1., 4.])],
        &fit,
    )?
    .map_facets(observations, b.clone(), FacetMapMode::Replace)?
    .map_facets(observations, ViewTarget::each(), FacetMapMode::Overlay)?
    .map_facets(&erased, ViewTarget::each(), FacetMapMode::Overlay)?
    .facet_margins_draw(["site"], FacetMarginMode::Nested, fit)?;
    let layer = |path: &PanelPath, slot| ElementQuery::root().panel(path.clone()).slot(slot);
    let primary = root.element_ref(layer(&a, LayerSlot::Primary))?;
    let subtotal = root.element_ref(layer(&total, LayerSlot::Primary))?;
    let fits = [&a, &b].map(|path| root.element_ref(layer(path, LayerSlot::Added(1))).unwrap());
    let root = root
        .move_elements([fits[1].clone()], LayerOrder::Below)?
        .edit_elements(fits.clone(), [ElementEdit::visible(false)])?
        .source_rows(SourceRows::new([11, 12, 13])?)?;
    assert_eq!(root.element_ref(layer(&a, LayerSlot::Primary))?, primary);
    assert_eq!(
        root.element_ref(layer(&total, LayerSlot::Primary))?,
        subtotal
    );
    assert_eq!(
        root.elements(ElementQuery::root().panel(b.clone()))?[0],
        fits[1]
    );
    for (path, reference) in [&a, &b].into_iter().zip(fits) {
        assert!(!root.element_info(&reference)?.visible());
        let roles = root.data_roles_at(&reference)?;
        let y = roles
            .iter()
            .find(|r| r.role() == Some(DataRole::Y))
            .unwrap();
        assert_eq!(
            root.data(y.reference())?.source_rows().unwrap().as_slice(),
            &[70, 71]
        );
        let mut overlays = root.mapped_active_overlay_draws(path)?;
        let (draw, slots) = overlays.next().unwrap();
        assert_eq!(draw.kind(), PanelDrawKind::Function);
        let (fit, fit_slots) = overlays.next().unwrap();
        assert_eq!(fit.kind(), PanelDrawKind::Plot);
        assert_eq!(fit_slots, [1]);
        assert!(overlays.next().is_none());
        let points = root.element_ref(layer(path, LayerSlot::Added(slots[0])))?;
        let roles = root.data_roles_at(&points)?;
        let y = roles
            .iter()
            .find(|r| r.role() == Some(DataRole::Y))
            .unwrap();
        let expected: &[usize] = if path == &a { &[11, 13] } else { &[12] };
        assert_eq!(
            root.data(y.reference())?.source_rows().unwrap().as_slice(),
            expected
        );
    }
    Ok(())
}

#[test]
fn mapped_overlay_prevalidates_every_address_and_rebinds_only_live_draws() -> Result<()> {
    use lichtung_plot::{elements::ViewTarget, layout::FacetMapMode};

    let spec = FacetSpec::column(CategoryValues::new("group", ["A", "B", "A"])?);
    let base = Plot::facet_map(
        spec,
        [NumericValues::new("v", [1., 4., 2.])],
        |p: &PanelData| Ok(Plot::scatter(p.numeric("v")?, p.numeric("v")?)),
    )?;
    let path = PanelPath::root().facet("A");
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let draw = move |p: &PanelData| {
        count.fetch_add(1, Relaxed);
        assert_eq!(p.slots(), &[0, 2]);
        Ok(Plot::scatter(p.numeric("v")?, p.numeric("v")?))
    };
    let batch = |last| ViewTarget::Members(vec![path.clone(), last]);
    let Err(err) = base.clone().map_facets(
        draw.clone(),
        batch(PanelPath::root().facet("missing")),
        FacetMapMode::Overlay,
    ) else {
        panic!("unknown target accepted")
    };
    assert!(err.to_string().contains("unknown facet") && err.to_string().contains("missing"));
    assert_eq!(calls.load(Relaxed), 0);
    let root = base.column_order(["B", "A"])?.map_facets(
        draw,
        batch(path.clone()),
        FacetMapMode::Overlay,
    )?;
    let added = || {
        ElementQuery::root()
            .slot(LayerSlot::Added(0))
            .panel(path.clone())
    };
    let layer = root.element_ref(added())?;
    let rows = SourceRows::new([41, 17, 56])?;
    let without = root
        .clone()
        .remove_elements([layer])?
        .source_rows(rows.clone())?;
    assert!(without.elements(added())?.is_empty());
    assert_eq!(without.mapped_active_overlay_draws(&path)?.count(), 0);
    assert_eq!(calls.load(Relaxed), 1);
    let rebound = root.source_rows(rows)?;
    let layer = rebound.element_ref(added())?;
    let roles = rebound.data_roles_at(&layer)?;
    let x = roles
        .iter()
        .find(|r| r.role() == Some(DataRole::X))
        .unwrap();
    assert_eq!(
        rebound
            .data(x.reference())?
            .source_rows()
            .unwrap()
            .as_slice(),
        &[41, 56]
    );
    assert_eq!(calls.load(Relaxed), 2);
    Ok(())
}

#[test]
fn kept_crossings_follow_subtotal_tracks_without_generating_members() -> Result<()> {
    use lichtung_plot::{
        elements::{PlotTextAnnotation, ViewTarget},
        layout::{FacetCell, FacetEmpty, FacetScales, FacetSpace, PanelSelection, RectRef},
        text::TextPosition,
        TextTarget,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let grid = FacetSpec::grid(
        CategoryValues::new("site", ["N", "S"])?,
        CategoryValues::new("arm", ["a", "b"])?,
    )?
    .empty(FacetEmpty::Keep)
    .column_order(["b", "a"])?
    .scales(FacetScales::Free)
    .space(FacetSpace::ByXSpan);
    let inputs = PanelInputs::new().numeric("x", NumericValues::new("x", [1., 2.]))?;
    let root = Plot::facet_map(grid, inputs, move |s: &PanelData| {
        count.fetch_add(1, Relaxed);
        let width = if s.slots() == [1] { 2. } else { 1. };
        Ok(Plot::scatter(s.numeric("x")?, s.numeric("x")?).x_limits(0., width))
    })?
    .facet_margins(["site"])?
    .facet_margins(["arm"])?;
    assert_eq!(root.get_facet_empty(), FacetEmpty::Keep);
    let hole = PanelPath::root().facet(FacetCell::grid(FacetMargin::total(), FacetMargin::total()));
    let root = root.text_annotation(
        PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "live")?.target(ViewTarget::each()),
    )?;
    let ViewTarget::Members(paths) = root.select_panels(&PanelSelection::new())? else {
        panic!("explicit members")
    };
    assert_eq!(paths.len(), 6);
    assert!(!paths.contains(&hole));
    let out = root.render()?;
    let report = out.layout_report()?;
    report.rect(&RectRef::panel(&hole))?;
    assert!(report.rect(&RectRef::plot_area(&hole)).is_err());
    assert!(out
        .text_metrics_in(&hole, TextTarget::panel_annotation(0))
        .is_err());
    assert_eq!(calls.load(Relaxed), 6);
    let width = |cell| {
        report
            .rect(&RectRef::plot_area(PanelPath::root().facet(cell)))
            .map(lichtung_plot::layout::Rect::width)
    };
    assert!((width(("S", "b"))? - 2. * width(("N", "a"))?).abs() <= 2. / 1024.);
    let total = root
        .text_annotation(
            PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "total")?.target(hole.clone()),
        )?
        .facet_margins(["site", "arm"])?;
    let out = total.render()?;
    out.layout_report()?.rect(&RectRef::plot_area(&hole))?;
    out.text_metrics_in(&hole, TextTarget::panel_annotation(0))?;
    let panel = total.get_panel(&hole)?;
    assert_eq!(
        panel
            .data(DataRole::X)?
            .numeric()?
            .iter()
            .collect::<Vec<_>>(),
        [Some(1.), Some(2.)]
    );
    assert_eq!(calls.load(Relaxed), 7);
    Ok(())
}

#[test]
fn scatter_recipe_uses_explicit_variables_and_picks_original_records() -> Result<()> {
    let mut recipe = Plot::scatter(
        NumericValues::new("time", [9.]),
        NumericValues::new("response", [3.]),
    )
    .get_recipe()?;
    let draw = PanelDraw::recipe(&recipe)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    recipe.rename_binding("x", "other")?;
    assert_eq!(draw.get_recipe().unwrap().bindings()[0].name(), "x");
    assert_eq!(draw.recipe_bindings()[1], ("y".to_owned(), PanelRole::Y));
    let inputs = PanelInputs::new()
        .numeric(DataRole::X, NumericValues::new("day", [1., 2., 3.]))?
        .numeric(
            DataRole::Y,
            NumericValues::nullable("v", [None, Some(3.), Some(8.)]),
        )?
        .source_rows(SourceRows::new([10, 11, usize::MAX])?)?;
    let root = Plot::facet_map(
        FacetSpec::column(CategoryValues::new("site", ["N", "S", "N"])?),
        inputs,
        draw,
    )?;
    let child = root.get_panel(&PanelPath::root().facet("N"))?;
    let values = child.data(DataRole::Y)?.numeric()?;
    assert_eq!(values.iter().collect::<Vec<_>>(), [None, Some(8.)]);
    assert_eq!(values.row_slot(1), Some(2));
    assert_eq!(child.data(DataRole::X)?.numeric()?.get(1), Some(Some(3.)));
    let frame = child.render_for_picking()?;
    let hits = frame.hit_test(frame.project((3., 8.))?.unwrap())?;
    let point = hits[0].element().unwrap();
    assert_eq!(point.role(), ElementRole::Point);
    assert_eq!(point.source_rows().unwrap().as_slice(), [usize::MAX]);
    Ok(())
}

#[test]
fn matrix_data_selects_original_keys_without_renumbering_rows_or_fitting_masked_cells() -> Result<()>
{
    use lichtung_plot::data::DataPayload;

    let t = NumericValues::new("t", [1., 2., 3.]);
    let v = NumericValues::new("v", [11., 12., 13.]);
    let recipe = Plot::matrix_pairs(vec![t.clone(), v.clone()], vec![v.clone()])
        .corner(true)
        .get_recipe()?;
    let draw = PanelDraw::recipe(&recipe).bind("variables", PanelRole::Data)?;
    let inputs = PanelInputs::new()
        .numeric("obs", v)?
        .numeric("time", t)?
        .source_rows(SourceRows::new([99, 77, 66])?)?;
    let spec = FacetSpec::column(CategoryValues::new("site", ["A", "B", "A"])?);
    let panels = Plot::facet_map(spec, inputs, draw)?;
    let a = PanelPath::root().facet("A");
    let data = panels.get_panel(&a)?.data(DataRole::Variables)?;
    let DataPayload::Variables(grid) = data.value() else {
        panic!("Matrix")
    };
    assert_eq!(grid.get(&"t".into())?.row_slot(1), Some(2));
    let Err(error) = panels.data_roles_in(&a.matrix("v", "v")) else {
        panic!("masked panel acquired")
    };
    assert!(error.to_string().contains("no actual Matrix panel"));
    let single = PanelPath::root().facet("B").matrix("t", "v");
    let frame = panels.render_for_picking()?;
    let hits = frame.hit_test(frame.project_in(&single, (2., 12.))?.unwrap())?;
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [77]);
    Ok(())
}

#[test]
fn recipe_checks_fail_before_mount_even_with_a_readable_default() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("scatter.toml");
    std::fs::write(directory.path().join("fallback.csv"), "t,v\n1,2\n")?;
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.data]
path="fallback.csv"
[plot]
kind="scatter"
input.xy={binding="data",x="t",y="v"}
"#,
    )?;
    let recipe = Recipe::read(&path)?;
    let draw = PanelDraw::recipe(&recipe);
    let Err(unknown) = draw.clone().bind("other", PanelRole::Data) else {
        panic!("unknown binding accepted")
    };
    assert!(unknown
        .to_string()
        .contains(r#"unknown panel recipe binding "other""#));
    let data = draw.clone().bind("data", PanelRole::Data)?;
    let Err(duplicate) = data.clone().bind("data", PanelRole::X) else {
        panic!("duplicate binding accepted")
    };
    assert!(duplicate
        .to_string()
        .contains(r#"duplicate panel recipe binding "data""#));
    let check = |draw, expected: &str| -> Result<()> {
        let inputs = PanelInputs::new()
            .numeric(DataRole::Value, NumericValues::new("t", [0.]))?
            .numeric("v", NumericValues::new("other", [1.]))?;
        let spec = FacetSpec::column(CategoryValues::new("site", ["A"])?);
        let Err(lichtung_plot::Error::Data(error)) = Plot::facet_map(spec, inputs, draw) else {
            panic!("expected static binding error: {expected}")
        };
        assert!(error.context().panel().is_none());
        assert!(error.to_string().contains(expected), "{error}");
        Ok(())
    };
    check(draw.clone(), r#"requires an explicit binding for "data""#)?;
    check(draw.bind("data", PanelRole::Value)?, "plot.input.xy.x")?;
    check(data, "plot.input.xy.y")?;
    check(PanelDraw::recipe(&recipe.style()?), "Full Plot")?;
    check(
        PanelDraw::recipe(&lichtung_plot::Theme::nature().get_recipe()?),
        "Full Plot",
    )?;
    Ok(())
}

#[test]
fn selected_boolean_and_record_columns_keep_the_projected_order() -> Result<()> {
    use lichtung_plot::{data::IntegerValues, BooleanValues};
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("cells.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.data]
[plot]
kind="heatmap"
binding="data"
input.cells={x="x",y="y",fill="v"}
highlight_cells={key=7}
source_rows="rid"
"#,
    )?;
    let inputs = PanelInputs::new()
        .category("col", CategoryValues::new("x", ["a", "b", "c"])?)?
        .category("row", CategoryValues::new("y", ["A"; 3])?)?
        .numeric("fill", NumericValues::new("v", [1., 2., 3.]))?
        .boolean(
            "flag",
            BooleanValues::new("on", [false, false, true]).with_field_key(7.into(), "7"),
        )?
        .boolean("decoy", BooleanValues::new("7", [false; 3]))?
        .id(
            "id",
            IntegerValues::new("rid", [21.into(), 22.into(), usize::MAX.into()])?,
        )?
        .source_rows(SourceRows::new([10, 11, 12])?)?;
    let root = Plot::facet_map(
        FacetSpec::column(CategoryValues::new("site", ["N", "S", "N"])?),
        inputs,
        PanelDraw::recipe(&Recipe::read(path)?).bind("data", PanelRole::Data)?,
    )?;
    let child = root.get_panel(&PanelPath::root().facet("N"))?;
    let flags = child.data(DataRole::HighlightCells)?;
    assert_eq!(
        flags.boolean()?.iter().collect::<Vec<_>>(),
        [Some(false), Some(true)]
    );
    assert_eq!(flags.boolean()?.row_slot(1), Some(2));
    assert_eq!(flags.source_rows().unwrap().as_slice(), [21, usize::MAX]);
    Ok(())
}

#[test]
fn row_faceted_plot_maps_original_roles_slots_ids_and_controls() -> Result<()> {
    use lichtung_plot::{data::DataSourceInfo, layout::FacetScales};

    let x = NumericValues::new("day", [1., 2., 3.])
        .with_source_slots(DataSourceInfo::direct(vec![3]), vec![2, 0, 1])?;
    let plot = Plot::line(x, NumericValues::new("reading", [10., 20., 30.]))
        .hue(CategoryValues::new("arm", ["a", "b", "a"])?)
        .group(CategoryValues::new("batch", ["first", "first", "second"])?)
        .facet(
            FacetSpec::row(CategoryValues::new("site", ["N", "S", "N"])?)
                .row_order(["S", "N"])?
                .scales(FacetScales::FreeX),
        )
        .source_rows(SourceRows::new([10, 11, 12])?)
        .facet_shrink(false);
    let mapped = plot.map_facets(|s: &PanelData| {
        Ok(Plot::line(s.x()?, s.y()?)
            .hue(s.category(DataRole::Hue)?)
            .group(s.category(DataRole::Group)?))
    })?;

    assert_eq!(mapped.get_facet_shrink(), Some(false));
    let north = mapped.get_panel(&PanelPath::root().facet("N"))?;
    let x = north.data(DataRole::X)?.numeric()?;
    assert_eq!(x.iter().collect::<Vec<_>>(), [Some(1.), Some(3.)]);
    assert_eq!((x.row_slot(0), x.row_slot(1)), (Some(0), Some(2)));
    assert_eq!((x.source_slot(0), x.source_slot(1)), (Some(2), Some(1)));
    assert_eq!(
        north
            .data(DataRole::X)?
            .source_rows()
            .map(SourceRows::as_slice),
        Some(&[10, 12][..])
    );
    assert_eq!(
        north
            .data(DataRole::Group)?
            .category()?
            .iter()
            .collect::<Vec<_>>(),
        [Some("first"), Some("second")]
    );
    let south = mapped.get_panel(&PanelPath::root().facet("S"))?;
    assert_eq!(
        south
            .data(DataRole::Hue)?
            .category()?
            .iter()
            .collect::<Vec<_>>(),
        [Some("b")]
    );

    let unfaceted = Plot::line(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 3.]),
    )
    .map_facets(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)));
    assert!(
        matches!(unfaceted, Err(lichtung_plot::Error::Data(e)) if e.to_string().contains("requires an existing facet spec"))
    );
    Ok(())
}

#[test]
fn mapped_coefficients_keep_unavailable_rows_and_the_original_mapping() -> Result<()> {
    use lichtung_plot::{
        data::EstimateStatus::{Estimated, NotEstimable},
        plots::CoefficientInput,
    };
    let mapping = [
        ("fit", Estimated),
        ("skip", NotEstimable),
        ("other", Estimated),
    ];
    let parent = Plot::coefficient(
        CategoryValues::new("term", ["a", "b", "c"])?,
        CoefficientInput::estimates(NumericValues::nullable("beta", [Some(1.), Some(2.), None])),
    )
    .estimate_status_categorical(
        CategoryValues::new("state", ["fit", "fit", "skip"])?,
        mapping,
    )?
    .source_rows(SourceRows::new([30, 20, 10])?)
    .facet(FacetSpec::row(CategoryValues::new(
        "site",
        ["N", "S", "N"],
    )?));
    let root = parent.map_facets(|s: &PanelData| {
        Ok(Plot::coefficient(
            s.category(DataRole::Term)?,
            CoefficientInput::estimates(s.numeric(DataRole::Estimate)?),
        )
        .with_estimate_status(s.estimate_status(DataRole::EstimateStatus)?))
    })?;
    let child = root.get_panel(&PanelPath::root().facet("N"))?;
    let estimates = child.data(DataRole::Estimate)?.numeric()?;
    assert_eq!(estimates.iter().collect::<Vec<_>>(), [Some(1.), None]);
    let status = child.get_estimate_status().unwrap();
    assert_eq!(status.statuses(), [Estimated, NotEstimable]);
    let (keys, retained) = status.get_categorical().unwrap();
    assert_eq!(keys.iter().collect::<Vec<_>>(), [Some("fit"), Some("skip")]);
    assert_eq!(
        retained,
        mapping.map(|(key, value)| (key.to_owned(), value))
    );
    assert_eq!(status.row_slot(1), Some(2));
    assert_eq!(
        child
            .data(DataRole::EstimateStatus)?
            .source_rows()
            .unwrap()
            .as_slice(),
        [30, 10]
    );
    Ok(())
}

#[test]
fn mapped_scatter_keeps_native_label_trees_and_their_observations() -> Result<()> {
    use lichtung_plot::{
        data::{DataPayload, TextValues},
        elements::PointLabels,
        Text, TextSyntax,
    };
    let label = Text::from_markup("rate $x_2$", TextSyntax::Mathtext)?.alt_text("second");
    let labels = TextValues::nullable("note", [None, Some(Text::new("")), Some(label.clone())])?;
    let parent = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [4., 5., 6.]),
    )
    .labels_at(labels, PointLabels::default())?
    .facet(FacetSpec::row(CategoryValues::new(
        "site",
        ["N", "S", "N"],
    )?))
    .source_rows(SourceRows::new([20, 21, 22])?);
    let root = parent.map_facets(|panel: &PanelData| {
        let data = panel.values(DataRole::Labels)?;
        let DataPayload::TextValues(notes) = data.value() else {
            panic!("native trees")
        };
        Plot::scatter(panel.x()?, panel.y()?).labels_at(notes, PointLabels::default())
    })?;
    let notes = root
        .get_panel(&PanelPath::root().facet("N"))?
        .data(DataRole::Labels)?;
    let DataPayload::TextValues(values) = notes.value() else {
        panic!("native trees")
    };
    assert_eq!(values.iter().collect::<Vec<_>>(), [None, Some(&label)]);
    assert_eq!(values.row_slot(1), Some(2));
    assert_eq!(notes.source_rows().unwrap().as_slice(), [20, 22]);
    let frame = root.render_for_picking()?;
    let mut north = frame.elements().iter().filter(|e| {
        e.role() == ElementRole::DataLabel && e.panel() == &PanelPath::root().facet("N")
    });
    assert_eq!(
        north.next().unwrap().source_rows().unwrap().as_slice(),
        [22]
    );
    assert!(north.next().is_none());
    Ok(())
}

#[test]
fn mapped_dates_keep_missing_slots_and_pick_the_original_record() -> Result<()> {
    use lichtung_plot::data::{Date, DateValues};

    let day = Date::new(2024, 2, 29)?;
    let dates = DateValues::nullable("day", [None, Some(day), Some(day)])?;
    let mapped = Plot::line(dates, NumericValues::new("reading", [1., 2., 3.]))
        .facet(FacetSpec::row(CategoryValues::new(
            "site",
            ["N", "S", "N"],
        )?))
        .source_rows(SourceRows::new([10, 11, 42])?)
        .map_facets(|s: &PanelData| {
            assert!(matches!(s.x(),Err(lichtung_plot::Error::Data(e)) if e.to_string().contains("contains Date")));
            Ok(Plot::scatter(s.values(DataRole::X)?.axis()?, s.y()?))
        })?;
    let child = mapped.get_panel(&PanelPath::root().facet("N"))?;
    let axis = child.data(DataRole::X)?.axis()?;
    let x = axis.get_date().unwrap();
    assert_eq!(x.iter().collect::<Vec<_>>(), [None, Some(day)]);
    assert_eq!((x.row_slot(1), x.source_slot(1)), (Some(2), Some(2)));
    let frame = child.render_for_picking()?;
    let hits = frame.hit_test(frame.project((day, 3.))?.unwrap())?;
    let point = hits[0].element().unwrap();
    assert_eq!(point.role(), ElementRole::Point);
    assert_eq!(point.source_rows().unwrap().as_slice(), [42]);
    Ok(())
}

#[test]
fn temporal_draw_rebinds_exact_instants_and_durations_by_role_and_field() -> Result<()> {
    use lichtung_plot::{
        data::{
            Date, Duration, DurationUnit, DurationValues, LocalTimestamp, TimeValues, TimeZone,
        },
        recipe::{Bindings, RecipeFigure},
    };

    let t = TimeValues::unix_ns("observed", [Some(1), Some(2)])?;
    let d = DurationValues::from_units("lag", [Some(1), Some(2)], DurationUnit::Minute)?;
    let child = Plot::line(t.clone(), d.clone()).get_recipe()?;
    let parent = Plot::scatter(t, d)
        .facet(FacetSpec::row(CategoryValues::new("site", ["N", "S"])?))
        .source_rows(SourceRows::new([10, 11])?);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("mapped.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
[bindings.data]
[plot]
kind="line"
input.xy={binding="data",x="observed",x_type="instant",y="lag",y_type="duration",y_duration_unit="min"}
"#,
    )?;
    let by_key = PanelDraw::recipe(&Recipe::read(&file)?).bind("data", PanelRole::Data)?;
    let by_role = PanelDraw::recipe(&child)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let zone = TimeZone::iana("America/New_York")?;
    let local = LocalTimestamp::new(Date::new(2024, 11, 3)?, 1, 30, 0, 1)?;
    let late = zone.resolve_local(local, Some(1))?;
    let early = zone.resolve_local(local, Some(0))?;
    let lag = Duration::from_nanos(-9_007_199_254_740_993);
    let changed = Bindings::new()
        .bind(
            "facet_rows_0",
            CategoryValues::new("site", ["N", "S", "N"])?,
        )?
        .bind(
            "x",
            TimeValues::new("other", [early.clone(), early.clone(), late.clone()])?,
        )?
        .bind(
            "y",
            DurationValues::new(
                "elapsed",
                DurationUnit::Nanosecond,
                [Duration::from_nanos(1), Duration::from_nanos(2), lag],
            )?,
        )?
        .bind("source_rows", SourceRows::new([41, 42, 43])?)?;
    for draw in [by_key, by_role] {
        parent.map_facets(draw)?.recipe(&file)?;
        let RecipeFigure::Faceted(root) = Recipe::read(&file)?.build_with(&changed)? else {
            panic!("expected data facets")
        };
        let panel = root.get_panel(&PanelPath::root().facet("N"))?;
        let x = panel.data(DataRole::X)?;
        let axis = x.axis()?;
        let times = axis.get_instant().unwrap();
        assert_eq!(
            times.iter().collect::<Vec<_>>(),
            [Some(&early), Some(&late)]
        );
        assert_eq!(times.row_slot(1), Some(2));
        assert_eq!(x.source_rows().unwrap().as_slice(), [41, 43]);
        let y = panel.data(DataRole::Y)?.axis()?;
        let elapsed = y.get_duration().unwrap();
        assert_eq!(elapsed.unit(), DurationUnit::Minute);
        assert_eq!(elapsed.get(1), Some(Some(lag)));
        assert_eq!(elapsed.row_slot(1), Some(2));
    }
    Ok(())
}
