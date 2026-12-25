use super::*;

fn points(tag: &str) -> Vec<(f64, f64)> {
    tag.split_once("points=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .split_whitespace()
        .map(|point| {
            let (x, y) = point.split_once(',').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect()
}

#[test]
fn a_gap_cuts_only_its_own_source_ordered_path() -> lichtung_plot::Result<()> {
    use lichtung_plot::{data::SourceRows, elements::ElementRole, plots::GapPolicy};

    // The missing point belongs to A. B continues in decreasing x order across that row.
    let plot = Plot::line_path_grouped(
        NumericValues::new("x", [0., 5., 1., 3., 4., 2., 3.]),
        NumericValues::new("y", [0., 5., 1., f64::NAN, 4., 2., 3.]),
        CategoryValues::new("path", ["A", "B", "A", "A", "B", "A", "A"])?,
    )
    .source_rows(SourceRows::new([80, 51, 62, 73, 44, 95, 16])?)
    .gaps(GapPolicy::Break);
    let frame = plot.render_for_picking()?;
    let mut routes = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Line)
        .map(|e| (e.source_rows().unwrap().as_slice(), e.parts().len()))
        .collect::<Vec<_>>();
    routes.sort_unstable();
    assert_eq!(routes, [(&[51, 44][..], 1), (&[80, 62, 95, 16][..], 2)]);
    assert!(!frame
        .hit_test(frame.project((1.5, 1.5))?.unwrap())?
        .iter()
        .any(|h| h.element().is_some_and(|e| e.role() == ElementRole::Line)));
    Ok(())
}

#[test]
fn line_group_tags_match_the_declared_original_dimensions() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{GroupDimension, GroupKey, KeyValues, RawKey, RawKeyValues},
        elements::{ElementQuery, ElementRole, LayerSlot},
    };
    let x = NumericValues::new("x", [0., 0., 1., 1.]);
    let y = NumericValues::new("y", [1., 3., 1., 3.]);
    let original = RawKey::Tuple(vec![7.into(), "a".into()]);
    let second = RawKey::from(9);
    let group = CategoryValues::new("route", ["u", "v", "u", "v"])?.with_key_values(
        KeyValues::Raw(RawKeyValues::new(
            "route",
            [
                original.clone(),
                second.clone(),
                original.clone(),
                second.clone(),
            ],
        )?),
    )?;
    let hue = CategoryValues::new("color", ["same"; 4])?;
    let path = Plot::line_path_grouped(x, y, group).hue(hue);
    let a = GroupKey::tuple(["same".into(), original.clone()]);
    // Hue participates only for a colored connector. The tuple-valued
    // route key is itself one dimension, not its display alias.
    let root = path.element_ref(LayerSlot::Primary)?;
    let neutral = path.element_info(&root)?;
    assert_eq!(neutral.group_dimensions(), &[GroupDimension::Group.into()]);
    assert_eq!(neutral.group_keys()[0].get_single(), Some(&original));
    let colored = path.style(lichtung_plot::plots::LinePathStyle::Hue);
    let root = colored.element_ref(LayerSlot::Primary)?;
    let road = colored.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
    let selected = road.group(a.clone());
    let frame = colored.render_for_picking()?;
    assert!(frame
        .elements()
        .iter()
        .any(|item| item.reference() == Some(&selected)));
    assert!(!frame.output().drawn_element(&selected)?.is_empty());
    let markers = colored.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    assert!(!frame.output().drawn_element(&markers.group(a))?.is_empty());
    Ok(())
}

#[test]
fn frozen_line_group_shorthand_requires_the_actual_installation() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementQuery, ElementRole, LayerSlot};
    let source = Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
    .group(CategoryValues::new("route", ["a", "a"])?);
    let host = source.clone().overlay(source)?;
    let slot = LayerSlot::Added(0);
    let retired = host.element_ref(slot)?;
    let replacement = host.read_element(&retired)?;
    let host = host.replace_element(&retired, replacement)?;
    let current = host.element_ref(slot)?;
    let leaf = host.element_ref(ElementQuery::children(&current).role(ElementRole::Line))?;
    let frame = host.render_for_picking()?;
    let out = frame.output();
    assert!(frame
        .elements()
        .iter()
        .any(|item| item.reference() == Some(&leaf.group("a"))));
    assert!(!out.drawn_element(&current.group("a"))?.is_empty());
    assert!(out.drawn_element(&retired.group("a")).is_err());
    Ok(())
}

#[test]
fn outgoing_width_uses_the_original_slot_after_facet_and_sort() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisInterval, data::SourceRows, layout::FacetSpec, output::Format,
        scales::WidthScale,
    };
    // Outgoing slots are 4,0 in a and 3,5 in b. Their IDs either alias
    // another observation or fall outside the six-element width column.
    let plot = Plot::line(
        NumericValues::new("x", [2., 3., 3., 1., 1., 2.]),
        NumericValues::new("y", [1.; 6]),
    )
    .size(800, 300)
    .x_limits(1., 3.)
    .y_limits(0., 2.)
    .source_rows(SourceRows::new([56, 1, 8, 2, 0, 99])?)
    .line_width(
        NumericValues::new("width", [8., 7., 6., 10., 4., 12.]),
        WidthScale::linear(4., 12.)?.domain(4., 12.)?,
    )
    .line_width_legend(false)
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "b", "a", "b", "a", "b"],
    )?));
    let broken = plot.x_breaks([AxisInterval::open(1.25, 1.75)?])?;
    let bytes = broken.render()?.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let widths = doc
        .descendants()
        .filter(|n| n.has_tag_name("polyline"))
        .filter_map(|n| n.attribute("stroke-width")?.parse::<f64>().ok())
        .filter(|w| *w >= 4.)
        .collect::<Vec<_>>();
    assert_eq!(widths, [4., 4., 8., 10., 10., 12.]);
    Ok(())
}

#[test]
fn custom_dash_phase_and_width_follow_the_actual_connector_including_replay(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot},
        output::Format,
        style::{DashUnit, LinePattern},
    };
    let base = Plot::line_path(
        NumericValues::new("x", [0.3, 2., 8.]),
        NumericValues::new("y", [0.43; 3]),
    )
    .size(520, 300)
    .x_limits(0., 10.)
    .y_limits(0., 1.)
    .show_markers(false);
    let root = base.element_ref(LayerSlot::Primary)?;
    let line = base.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
    let pattern = LinePattern::dashes([14., 12.], 5.)?.dash_unit(DashUnit::LineWidth);
    let frame = base
        .edit_elements(
            [line.clone()],
            [
                ElementEdit::line_width(3.0002)?,
                ElementEdit::line_pattern(Some(pattern)),
            ],
        )?
        .render_for_picking()?;
    let out = frame.output();
    let bytes = out.encode(Format::svg())?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let tag = svg
        .lines()
        .find(|s| s.starts_with("<polyline ") && s.contains("stroke-width=\"3\""))
        .unwrap();
    let (x, y) = points(tag)[0];
    for (distance, expected) in [(12., false), (23., true)] {
        assert_eq!(
            frame
                .hit_test((x + 3. * distance, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&line)),
            expected,
            "{tag} at {distance}"
        );
    }
    let frozen = Plot::drawing()
        .size(520, 300)
        .add(out.drawn_element(&line)?)?
        .render()?
        .encode(Format::svg())?;
    for stroke in [tag, std::str::from_utf8(&frozen).unwrap()] {
        assert!(stroke.contains("stroke-dasharray=\"42 36\""));
        assert!(stroke.contains("stroke-dashoffset=\"15\""));
    }
    Ok(())
}
