use lichtung_plot::{
    guides::{
        CanvasLegendPolicy, LegendAnchor, LegendContent, LegendEdit, LegendEntry, LegendGroupKind,
        LegendRef, LegendSymbol,
    },
    kind,
    output::Format,
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result,
};

fn texts(output: &Output, wanted: &[&str]) -> Result<Vec<String>> {
    let display =
        String::from_utf8(output.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap();
    let doc = roxmltree::Document::parse(&display).unwrap();
    Ok(doc
        .descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| node.text())
        .filter(|text| wanted.contains(text))
        .map(str::to_owned)
        .collect())
}

fn hue_plot(labels: &[&str]) -> Result<Plot<kind::Scatter>> {
    let len = labels.len();
    let xs = [0., 1., 2., 3., 4., 5.];
    let ys = [5., 4., 3., 2., 1., 0.];
    Ok(Plot::scatter(
        NumericValues::new("x", xs[..len].iter().copied()),
        NumericValues::new("y", ys[..len].iter().copied()),
    )
    .hue(CategoryValues::new("group", labels.iter().copied())?))
}

fn entry_ref(label: &str) -> LegendRef {
    LegendRef::group(LegendGroupKind::Entries)
        .field("group")
        .entry(label)
}

fn note(label: &str) -> LegendEntry {
    LegendEntry::new(label, LegendSymbol::point(Color::rgb(40, 50, 60)))
}

#[test]
fn edit_same_gap_order_and_move_rename() -> Result<()> {
    let a = entry_ref("A");
    let b = entry_ref("B");
    let c = entry_ref("C");
    let content = LegendContent::edit([
        LegendEdit::insert(LegendAnchor::after(a), [note("after-a")])?,
        LegendEdit::insert(LegendAnchor::before(b.clone()), [note("before-b")])?,
        LegendEdit::move_to(c.clone(), LegendAnchor::after(b)),
        LegendEdit::update(c).label("C-moved").into(),
    ])?;
    let out = hue_plot(&["A", "A", "B", "B", "C", "C"])?
        .legend_content(content)
        .render()?;
    assert_eq!(
        texts(&out, &["A", "after-a", "before-b", "B", "C-moved"])?,
        ["A", "after-a", "before-b", "B", "C-moved"]
    );
    Ok(())
}

#[test]
fn edit_removed_anchor_conflicts() -> Result<()> {
    let a = entry_ref("A");
    let error = hue_plot(&["A", "A", "B", "B"])?
        .legend_content(LegendContent::edit([
            LegendEdit::remove(a.clone()),
            LegendEdit::insert(LegendAnchor::after(a), [note("late")])?,
        ])?)
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("conflict") && error.contains("anchor"),
        "{error}"
    );
    Ok(())
}

#[test]
fn shared_edit_resolves_merged_member_and_rejects_child_edit() -> Result<()> {
    let b = entry_ref("B");
    let child_edit = hue_plot(&["A", "A", "B", "B"])?.legend_content(LegendContent::edit([
        LegendEdit::update(b.clone()).label("local-B"),
    ])?);
    let error = Canvas::grid(1, 1)?
        .size(900, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, child_edit)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("shared") && error.contains("edit"),
        "{error}"
    );
    let out = Canvas::grid(1, 2)?
        .size(1100, 520)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::edit([
            LegendEdit::update(b).label("shared-B")
        ])?)
        .panel(0, 0, hue_plot(&["A", "A", "A", "A"])?)?
        .panel(0, 1, hue_plot(&["B", "B", "B", "B"])?)?
        .render()?;
    let shown = texts(&out, &["A", "B", "shared-B"])?;
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.contains(&"A".into()) && shown.contains(&"shared-B".into()));
    Ok(())
}
