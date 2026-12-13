use super::*;

struct TrajectoryData {
    condition: AxisValues,
    value: NumericValues,
    subject: CategoryValues,
    status: Option<CategoryValues>,
}

fn trajectory_data(
    condition: AxisValues,
    value: NumericValues,
    subject: CategoryValues,
) -> TrajectoryData {
    TrajectoryData {
        condition,
        value,
        subject,
        status: None,
    }
}

fn numeric_trajectory_data() -> TrajectoryData {
    let mut data = trajectory_data(
        NumericValues::new("condition", [2.0, 2.0, 1.0, 1.0]).into(),
        NumericValues::new("value", [20.0, 40.0, 10.0, 30.0]),
        CategoryValues::new("subject", ["s1", "s2", "s1", "s2"]).unwrap(),
    );
    data.status =
        Some(CategoryValues::new("status", ["case", "control", "control", "case"]).unwrap());
    data
}

fn trajectory(data: &TrajectoryData) -> Plot<lichtung_plot::kind::Trajectory> {
    Plot::trajectory(
        data.condition.clone(),
        data.value.clone(),
        data.subject.clone(),
    )
}

fn trajectory_with_hue(data: &TrajectoryData) -> Plot<lichtung_plot::kind::Trajectory> {
    trajectory(data).hue(data.status.clone().unwrap())
}

fn svg<K: lichtung_plot::kind::Marker>(plot: Plot<K>, name: &str) -> String {
    render_svg(plot, name).unwrap()
}

fn connector_tags(svg: &str) -> Vec<&str> {
    svg.lines()
        .filter(|line| {
            line.starts_with("<polyline ") && line.contains("stroke-width=\"1.400390625\"")
        })
        .collect()
}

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
fn numeric_trajectory_sorts_within_groups_and_never_connects_groups() {
    let output = svg(
        trajectory_with_hue(&numeric_trajectory_data()),
        "numeric-trajectory",
    );
    let connectors = connector_tags(&output);
    assert_eq!(connectors.len(), 2);
    assert!(connectors.iter().all(|line| {
        let points = points(line);
        points.len() == 2 && points[0].0 < points[1].0
    }));
}

#[test]
fn numeric_path_preserves_source_order_and_repeated_x_values() {
    use lichtung_plot::guides::LegendPolicy;
    let plot = Plot::line_path(
        NumericValues::new("rate", [0.0, 0.0, 1.0, 0.5]),
        NumericValues::new("sensitivity", [0.0, 0.4, 1.0, 0.8]),
    );
    let output = svg(plot.clone(), "numeric-path");
    assert_eq!(connector_tags(&output).len(), 1);
    let connector = points(connector_tags(&output)[0]);
    assert_eq!(connector.len(), 4);
    assert_eq!(connector[0].0.to_bits(), connector[1].0.to_bits());
    assert!(connector[2].0 > connector[3].0);
    assert_eq!(output.matches("<circle ").count(), 4);
    assert_eq!(
        svg(plot.clone().legend(LegendPolicy::Hidden), "hidden"),
        output
    );
    let hidden = svg(plot.show_markers(false), "markers-hidden");
    assert_eq!(connector_tags(&hidden).len(), 1);
    assert_eq!(hidden.matches("<circle ").count(), 0);
}

#[test]
fn path_grouping_is_optional_and_real_groups_never_connect() {
    let x = NumericValues::new("x", [0., 5., 1., 4., 0., 3.]);
    let y = NumericValues::new("y", [0., 5., 1., 4., 2., 3.]);
    let group = CategoryValues::new("path", ["A", "B", "A", "B", "A", "B"]).unwrap();
    let output = svg(
        Plot::line_path_grouped(x.clone(), y.clone(), group.clone()),
        "grouped",
    );
    let connectors = connector_tags(&output);
    assert_eq!(connectors.len(), 2);
    let first = points(connectors[0]);
    let second = points(connectors[1]);
    assert_eq!(first.len(), 3);
    assert_eq!(second.len(), 3);
    assert!(first[0].0 < first[1].0 && first[1].0 > first[2].0);
    assert!(second[0].0 > second[1].0 && second[1].0 > second[2].0);
    // Neutral path hue colors vertices, without introducing a grouping key.
    let neutral = svg(
        Plot::line_path(x.clone(), y.clone()).hue(group),
        "neutral-hue",
    );
    assert_eq!(connector_tags(&neutral).len(), 1);
    assert_eq!(points(connector_tags(&neutral)[0]).len(), 6);
    assert!(Plot::line(x, y)
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("duplicate x"));
    assert!(
        Plot::line_path(NumericValues::new("x", [0.]), NumericValues::new("y", [1.]))
            .preflight()
            .is_err()
    );
}

#[test]
fn line_group_tags_match_the_declared_original_dimensions() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{GroupDimension, GroupKey, KeyValues, RawKey, RawKeyValues},
        elements::{ElementQuery, ElementRole, LayerSlot},
        plots::LinePathStyle,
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
    let line = Plot::line(x.clone(), y.clone())
        .group(group.clone())
        .hue(hue.clone())
        .show_markers(true);
    let path = Plot::line_path_grouped(x, y, group.clone()).hue(hue);
    let a = GroupKey::tuple(["same".into(), original.clone()]);
    let b = GroupKey::tuple(["same".into(), second]);
    for p in [
        line.into_drawing(),
        path.clone().style(LinePathStyle::Hue).into_drawing(),
    ] {
        let root = p.element_ref(LayerSlot::Primary)?;
        let road = p.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
        for r in [&root, &road] {
            let info = p.element_info(r)?;
            assert_eq!(
                info.group_dimensions(),
                &[GroupDimension::Hue.into(), GroupDimension::Group.into()]
            );
            assert_eq!(info.group_keys(), &[a.clone(), b.clone()]);
            assert!(p.element_info(&r.group("same")).is_err());
            assert!(p
                .element_info(&r.group(GroupKey::tuple(["same".into(), "u".into()])))
                .is_err());
        }
        let frame = p.render_for_picking()?;
        for key in [&a, &b] {
            let selected = road.group(key.clone());
            assert!(frame
                .elements()
                .iter()
                .any(|item| item.reference() == Some(&selected)));
            assert!(!frame.output().drawn_element(&selected)?.is_empty());
        }
        let markers = p.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
        assert!(!frame
            .output()
            .drawn_element(&markers.group(a.clone()))?
            .is_empty());
    }
    // Neutral ignores hue for connectivity; a single tuple-valued field
    // is still one dimension. Aligned copies of that field also collapse.
    let shadow = CategoryValues::new("optional", ["x"; 4])?;
    for plot in [
        path.clone().into_drawing().group(shadow),
        path.hue(group).style(LinePathStyle::Hue).into_drawing(),
    ] {
        let root = plot.element_ref(LayerSlot::Primary)?;
        let info = plot.element_info(&root)?;
        assert_eq!(info.group_dimensions(), &[GroupDimension::Group.into()]);
        assert_eq!(info.group_keys()[0].get_single(), Some(&original));
        let road = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
        assert!(!plot
            .render()?
            .drawn_element(&road.group(original.clone()))?
            .is_empty());
    }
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
        coordinates::{AxisInterval, Coordinates, Domain2D},
        data::SourceRows,
        layout::FacetSpec,
        output::Format,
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
    let coords = Coordinates::curvilinear_forward_only(Domain2D::rect((1., 3.), (0., 2.))?, Ok)?;
    for (case, expected) in [
        (plot.clone(), vec![4, 8, 10, 12]),
        (
            plot.clone().x_breaks([AxisInterval::open(1.25, 1.75)?])?,
            vec![4, 4, 8, 10, 10, 12],
        ),
        (plot.coordinates(coords), vec![4, 8, 10, 12]),
    ] {
        let bytes = case.render()?.encode(Format::svg())?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let widths = doc
            .descendants()
            .filter(|n| n.has_tag_name("polyline"))
            .filter_map(|n| n.attribute("stroke-width")?.parse::<f64>().ok())
            .filter(|w| *w >= 4.)
            .collect::<Vec<_>>();
        assert_eq!(
            widths,
            expected.into_iter().map(f64::from).collect::<Vec<_>>()
        );
    }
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
    for unit in [DashUnit::Px, DashUnit::LineWidth] {
        let scale = if unit == DashUnit::Px { 1. } else { 3. };
        let pattern = LinePattern::dashes([14., 12.], 5.)?.dash_unit(unit);
        let frame = base
            .clone()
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
                    .hit_test((x + scale * distance, y))?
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
            assert!(stroke.contains(&format!(
                "stroke-dasharray=\"{} {}\"",
                14. * scale,
                12. * scale
            )));
            assert!(stroke.contains(&format!("stroke-dashoffset=\"{}\"", 5. * scale)));
        }
    }
    // No vector edit: the theme's second color must reach the live
    // device and picks as well as the frozen connector.
    let theme = lichtung_plot::Theme::publication();
    let lines = theme.marks().get_data_lines();
    let path = lines.get_path_line().clone().width(3.)?.pattern(
        LinePattern::dashes([14., 12.], 5.)?.gap_paint(lichtung_plot::Color::rgb(220, 20, 0)),
    )?;
    let marks = theme
        .marks()
        .clone()
        .data_lines(lines.clone().path_line(path)?)?;
    let frame = base
        .theme(theme.customize().marks(marks).build()?)
        .render_for_picking()?;
    let out = frame.output();
    let replay = Plot::drawing()
        .size(520, 300)
        .add(out.drawn_element(&line)?)?
        .render()?;
    for output in [out, &replay] {
        let bytes = output.encode(Format::svg())?;
        let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let gap = svg
            .descendants()
            .find(|n| n.attribute("stroke-dasharray") == Some("12 14"))
            .unwrap();
        assert_eq!(gap.attribute("stroke-dashoffset"), Some("17"));
        let p = kurbo::BezPath::from_svg(gap.attribute("d").unwrap())
            .unwrap()
            .elements()[0]
            .end_point()
            .unwrap();
        assert!(frame
            .hit_test((p.x + 15., p.y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&line)));
    }
    Ok(())
}
