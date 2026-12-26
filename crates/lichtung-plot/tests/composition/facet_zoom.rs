use super::{Canvas, NumericValues as N, Plot};
use lichtung_plot::{
    coordinates::{AxisInterval, AxisOptions, AxisRef, AxisScale, AxisWindow2D},
    data::DataRole,
    elements::{ElementQuery, ElementRole, PickFrame},
    layout::{FacetZoom, PanelPath, RectRef, ZoomRegion, ZoomSide},
    Result,
};

fn line(max: f64) -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        N::new("time", [1., 12., 13., 14.5, 30.]),
        N::new("value", [0., 1., 2., 3., max]),
    )
    .x_limits(0., 30.)
}

fn fraction(frame: &PickFrame, panel: &str) -> Result<(f64, f64)> {
    let rect = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(panel))?;
    let (x, y) = frame
        .project_in(&PanelPath::from(panel), (13., 2.))?
        .unwrap();
    Ok((
        (x - rect.left()) / rect.width(),
        (y - rect.top()) / rect.height(),
    ))
}

fn root(role: ElementRole) -> ElementQuery {
    ElementQuery::root().panel(PanelPath::root()).role(role)
}

#[test]
fn inherited_window_reads_only_current_context_until_a_local_window_is_chosen() -> Result<()> {
    let source = line(100.).y_limits(0., 6.);
    let page = Canvas::facet_zoom(&source, FacetZoom::x(12., 14.5)?)?.size(980, 430);
    let original = source.data(DataRole::X)?;
    for panel in ["context", "zoom"] {
        let x = page
            .data_roles_in(&panel.into())?
            .into_iter()
            .find(|r| r.role() == Some(DataRole::X))
            .unwrap();
        assert_eq!(x.source(), original.info().source());
        assert_eq!(page.data(x.reference())?.numeric()?.get(4), Some(Some(30.)));
    }
    let old = page.render_for_picking()?;
    let page = page.set_panel(0, 0, line(5.))?;
    let current = page.render_for_picking()?;
    let (x, y) = fraction(&current, "zoom")?;
    assert!((x - 0.4).abs() < 1e-6);
    assert!((y - fraction(&current, "context")?.1).abs() < 1e-6);
    assert!(y < 0.65);
    assert!((fraction(&old, "zoom")?.1 - 2. / 3.).abs() < 1e-6);
    let styled = page.axis_in("zoom", AxisRef::Y, AxisOptions::new().visible(false))?;
    assert_eq!(
        styled.get_zoom_regions()[0].get_inherit_axes(),
        [AxisRef::Y]
    );
    assert!((fraction(&styled.render_for_picking()?, "zoom")?.1 - y).abs() < 1e-6);
    let independent = styled.axis_in((0, 1), AxisRef::Y, AxisOptions::new().limits(0., 4.)?)?;
    assert!(independent.get_zoom_regions()[0]
        .get_inherit_axes()
        .is_empty());
    assert!((fraction(&independent.render_for_picking()?, "zoom")?.1 - 0.5).abs() < 1e-6);
    let auto = independent.axis_in("zoom", AxisRef::Y, AxisOptions::new().window_auto())?;
    let local = fraction(&auto.render_for_picking()?, "zoom")?.1;
    assert!(local > 0.9);
    let restored =
        auto.set_zoom_region(ZoomRegion::new((0, 0), "zoom").inherit_axes([AxisRef::Y])?)?;
    assert!((fraction(&restored.render_for_picking()?, "zoom")?.1 - y).abs() < 1e-6);
    Ok(())
}

#[test]
fn projected_band_and_two_links_follow_real_frames_and_freeze_without_rows() -> Result<()> {
    let source = line(4.)
        .x_limits(1., 100.)
        .x_scale(AxisScale::Log10)
        .y_limits(0., 4.);
    let page = Canvas::facet_zoom(
        source,
        FacetZoom::xy(10., 20., 1., 3.)?
            .side(ZoomSide::Left)
            .zoom_ratio(2.)?,
    )?
    .size(1060, 440);
    let band = page.element_ref(root(ElementRole::ReferenceBand))?;
    assert_eq!(page.element_info(&band)?.role(), ElementRole::ReferenceBand);
    let links = page.elements(root(ElementRole::Connector))?;
    assert_eq!(links.len(), 2);
    let frame = page.render_for_picking()?;
    let p = |panel: &str, x, y| frame.project_in(&panel.into(), (x, y)).map(Option::unwrap);
    let (left, top) = p("context", 10., 3.)?;
    let (right, bottom) = p("context", 20., 1.)?;
    let piece = frame.output().drawn_element(&band)?;
    assert!((piece.width() - (right - left)).abs() < 3.);
    assert!((piece.height() - (bottom - top)).abs() < 3.);
    assert!(frame
        .hit_test((left.midpoint(right), top.midpoint(bottom)))?
        .iter()
        .any(|h| h.source_rows().is_none()
            && h.element().is_some_and(|e| e.reference() == Some(&band))));
    for (index, start_y, y) in [(0, bottom, 1.), (1, top, 3.)] {
        let (end_x, end_y) = p("zoom", 20., y)?;
        let hits = frame.hit_test((left.midpoint(end_x), start_y.midpoint(end_y)))?;
        assert_eq!(hits[0].element().unwrap().reference(), Some(&links[index]));
        assert!(hits[0].source_rows().is_none());
    }
    let smaller = page.clone().size(820, 400).render()?;
    assert!(smaller.drawn_element(&band)?.width() < piece.width());
    let explicit = ZoomRegion::new("context", "zoom")
        .source_window(AxisWindow2D::new((2., 30.), (1., 3.))?)
        .connectors(false);
    let changed = page.set_zoom_region(explicit)?;
    assert_eq!(changed.get_zoom_regions().len(), 1);
    assert!(changed.elements(root(ElementRole::Connector))?.is_empty());
    let new = changed.render_for_picking()?;
    assert_eq!(fraction(&frame, "zoom")?, fraction(&new, "zoom")?);
    let fresh = changed.element_ref(root(ElementRole::ReferenceBand))?;
    assert!(new.output().drawn_element(&fresh)?.width() > piece.width() * 3.);
    assert!((frame.output().drawn_element(&band)?.width() - piece.width()).abs() < 1e-6);
    Ok(())
}

#[test]
fn broken_context_leaves_gap_unpainted_and_inheritance_rejects_cycles() -> Result<()> {
    let input = line(4.)
        .x_breaks([AxisInterval::open(5., 10.)?])?
        .y_limits(0., 4.);
    let page = Canvas::facet_zoom(input, FacetZoom::x(2., 16.)?.connectors(false))?.size(1100, 450);
    let reverse = ZoomRegion::new("zoom", (0, 0)).inherit_axes([AxisRef::Y])?;
    let Err(cycle) = page.clone().set_zoom_region(reverse) else {
        panic!("accepted cyclic window inheritance")
    };
    assert!(cycle
        .to_string()
        .contains("cycle in zoom Y axis inheritance"));
    assert!(page
        .clone()
        .range_group(AxisRef::Y, ["context", "zoom"])
        .and_then(|p| p.preflight())
        .unwrap_err()
        .to_string()
        .contains("cannot also participate in a range group"));
    let frame = page.render_for_picking()?;
    let point = |x| {
        frame
            .project_in(&"context".into(), (x, 2.))
            .map(Option::unwrap)
    };
    let (x0, y) = point(5.)?;
    let (x1, _) = point(10.)?;
    let band = |at| -> Result<bool> {
        Ok(frame.hit_test(at)?.iter().any(|h| {
            h.element()
                .is_some_and(|e| e.role() == ElementRole::ReferenceBand)
        }))
    };
    assert!(band(point(4.)?)?);
    assert!(band(point(14.)?)?);
    assert!(!band(point(19.)?)?);
    assert!(!band((x0.midpoint(x1), y))?);
    let detached = page.remove_zoom_region((0, 0), "zoom")?;
    assert!(detached.get_zoom_regions().is_empty());
    let after = detached.render_for_picking()?;
    for name in ["context", "zoom"] {
        assert!(after.project_in(&name.into(), (13., 2.))?.is_some());
    }
    assert!(!after
        .elements()
        .iter()
        .any(|e| e.role() == ElementRole::ReferenceBand));
    Ok(())
}

#[test]
fn temporal_reader_follows_exact_context_inside_a_nested_mount() -> Result<()> {
    use lichtung_plot::data::{TimeValues, Timestamp};
    let at = |offset: i128| Timestamp::from_unix_ns(1_800_000_000_000_000_000_i128 + offset);
    let plot = Plot::scatter(
        TimeValues::new("clock", [at(0)?, at(20)?])?,
        N::new("value", [0., 10.]),
    );
    let page = Canvas::facet_zoom(
        &plot,
        FacetZoom::y(4., 6.)?.side(ZoomSide::Top).show_region(false),
    )?;
    let parent = PanelPath::from((0, 0));
    let context = parent.clone().panel_named("context");
    let detail = parent.clone().panel_named("zoom");
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, page)?
        .size(980, 800)
        .axis_in(
            &context,
            AxisRef::X,
            AxisOptions::new().axis_limits(at(5)?.into(), at(7)?.into())?,
        )?;
    assert!(nested
        .elements(root(ElementRole::ReferenceBand).panel(parent.clone()))?
        .is_empty());
    let links = nested.elements(root(ElementRole::Connector).panel(parent))?;
    assert_eq!(links.len(), 2);
    let frame = nested.render_for_picking()?;
    for panel in [&context, &detail] {
        let rect = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(panel))?;
        let (x, _) = frame.project_in(panel, (at(6)?, 5.))?.unwrap();
        assert!((x - rect.left() - rect.width() / 2.).abs() < 1e-5);
    }
    let mut found = Vec::new();
    for offset in [5, 7] {
        let (x0, y0) = frame.project_in(&context, (at(offset)?, 6.))?.unwrap();
        let (x1, y1) = frame.project_in(&detail, (at(offset)?, 4.))?.unwrap();
        let hits = frame.hit_test((x0.midpoint(x1), y0.midpoint(y1)))?;
        let link = hits
            .iter()
            .filter_map(|h| h.element()?.reference())
            .find(|reference| links.contains(reference))
            .unwrap();
        found.push(link.clone());
    }
    assert_ne!(found[0], found[1]);
    Ok(())
}

#[test]
fn zoom_preserves_both_theme_slots_and_uses_ordinary_editable_tracks() -> Result<()> {
    use lichtung_plot::{
        layout::TrackSize,
        recipe::{CanvasRecipeScope, RecipeFigure},
        Theme,
    };
    let source = Theme::nature().with_context(|| line(4.).theme(Theme::science()));
    let page = Theme::publication()
        .with_context(|| Canvas::facet_zoom(&source, FacetZoom::x(12., 14.5)?.zoom_ratio(2.)?))?;
    assert_eq!(page.get_default_theme(), Some(&Theme::publication()));
    for panel in ["context", "zoom"] {
        let child = page.get_panel(&panel.into())?;
        assert_eq!(child.get_default_theme(), source.get_default_theme());
        assert_eq!(child.get_theme(), source.get_theme());
    }
    assert_eq!(page.get_column_track(1), Some(TrackSize::weight(2.)?));
    let layout = page.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("expected Canvas")
    };
    assert!(template.get_zoom_regions().is_empty());
    assert_eq!(template.get_column_track(1), page.get_column_track(1));
    let edited = template
        .panel_named("context", &source)?
        .panel_named("zoom", &source)?
        .size(1100, 480)
        .render_for_picking()?;
    let context = fraction(&edited, "context")?;
    let zoom = fraction(&edited, "zoom")?;
    for (x, y) in [context, zoom] {
        assert!((x - 13. / 30.).abs() < 1e-5 && (y - 0.5).abs() < 1e-5);
    }
    assert!(!edited.elements().iter().any(|e| matches!(
        e.role(),
        ElementRole::ReferenceBand | ElementRole::Connector
    )));
    Ok(())
}

#[test]
fn detail_consumes_the_context_group_but_cannot_bridge_incompatible_units() -> Result<()> {
    use lichtung_plot::{
        formatting::{NumericUnit, NumericUnitPlacement},
        NumericFormat,
    };
    let unit = |name| {
        NumericFormat::default().unit(Some(NumericUnit::new(name, NumericUnitPlacement::PerLabel)))
    };
    let page = Canvas::grid(1, 3)?
        .panel(0, 0, line(4.))?
        .name_panel(0, 0, "context")?
        .panel(0, 1, line(100.).x_limits(12., 14.5))?
        .name_panel(0, 1, "zoom")?
        .panel(0, 2, line(10.).y_tick_format(unit("s")?))?
        .range_group(AxisRef::Y, [(0, 0), (0, 2)])?
        .set_zoom_region(ZoomRegion::new("context", "zoom").inherit_axes([AxisRef::Y])?)?
        .size(1260, 420);
    let frame = page.render_for_picking()?;
    let y = fraction(&frame, "zoom")?.1;
    assert!((y - fraction(&frame, "context")?.1).abs() < 1e-6 && (0.72..0.87).contains(&y));
    let incompatible = page.axis_in(
        "zoom",
        AxisRef::Y,
        AxisOptions::new().format(Some(unit("m")?)),
    )?;
    assert!(incompatible
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("conflicting units"));
    Ok(())
}
