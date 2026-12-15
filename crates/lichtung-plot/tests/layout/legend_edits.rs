use lichtung_plot::{
    guides::{
        CanvasLegendPolicy, LegendAnchor, LegendContent, LegendEdit, LegendEditItem, LegendEntry,
        LegendGroup, LegendGroupKind, LegendPolicy, LegendRef, LegendSymbol,
    },
    kind,
    output::Format,
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result,
};

fn svg(output: &Output) -> Result<String> {
    Ok(String::from_utf8(output.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn legend_texts(output: &Output, wanted: &[&str]) -> Result<Vec<String>> {
    let display = svg(output)?;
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
    let xs = [0., 1., 2., 3., 4., 5., 6., 7., 8., 9.];
    let ys = [9., 8., 7., 6., 5., 4., 3., 2., 1., 0.];
    let len = labels.len();
    Ok(Plot::scatter(
        NumericValues::new("x", xs[..len].iter().copied()),
        NumericValues::new("y", ys[..len].iter().copied()),
    )
    .hue(CategoryValues::new("group", labels.iter().copied())?))
}

fn group_ref() -> LegendRef {
    LegendRef::group(LegendGroupKind::Entries).field("group")
}

fn entry_ref(label: &str) -> LegendRef {
    group_ref().entry(label)
}

fn group(label: &str) -> Result<LegendGroup> {
    LegendGroup::entries([LegendEntry::new(
        label,
        LegendSymbol::point(Color::rgb(90, 90, 90)),
    )])
}

fn entry(label: &str) -> LegendEntry {
    LegendEntry::new(label, LegendSymbol::point(Color::rgb(40, 50, 60)))
}

#[test]
fn incremental_edits_batch_same_original_gap_and_read_back_declarations() -> Result<()> {
    let ref_a = entry_ref("A");
    let ref_b = entry_ref("B");
    let ref_c = entry_ref("C");
    let ref_d = entry_ref("D");
    let edits = vec![
        LegendEdit::insert(LegendAnchor::after(ref_a.clone()), [entry("after-a")])?,
        LegendEdit::insert(LegendAnchor::before(ref_b.clone()), [entry("before-b")])?,
        LegendEdit::update(ref_a.clone()).label("A-renamed").into(),
        LegendEdit::update(ref_a.clone())
            .symbol(LegendSymbol::point(Color::rgb(12, 34, 56)))
            .into(),
        LegendEdit::move_to(ref_c.clone(), LegendAnchor::before(ref_a.clone())),
        LegendEdit::update(ref_c.clone()).label("C-renamed").into(),
        LegendEdit::remove(ref_d),
    ];
    let content = LegendContent::extend_with_edits([group("header")?], [group("footer")?], edits)?;
    assert!(!content.is_auto() && !content.is_replace());
    assert_eq!(content.prepend_groups().len(), 1);
    assert_eq!(content.append_groups().len(), 1);
    assert_eq!(content.edits().len(), 7);
    let (anchor, items) = content.edits()[0].insert_spec().unwrap();
    assert!(anchor.is_after() && anchor.reference() == &ref_a);
    assert!(matches!(items, [LegendEditItem::Entry(_)]));
    let (target, label, symbol) = content.edits()[2].update_spec().unwrap();
    assert!(target == &ref_a && label.is_some() && symbol.is_none());
    let (target, label, symbol) = content.edits()[3].update_spec().unwrap();
    assert!(target == &ref_a && label.is_none() && symbol.is_some());
    let (target, anchor) = content.edits()[4].move_spec().unwrap();
    assert!(target == &ref_c && anchor.is_before() && anchor.reference() == &ref_a);

    let out = hue_plot(&["A", "A", "B", "B", "C", "C", "D", "D"])?
        .legend_content(content)
        .render()?;
    let texts = legend_texts(
        &out,
        &[
            "header",
            "C-renamed",
            "A-renamed",
            "after-a",
            "before-b",
            "B",
            "footer",
        ],
    )?;
    assert_eq!(
        texts,
        [
            "header",
            "C-renamed",
            "A-renamed",
            "after-a",
            "before-b",
            "B",
            "footer"
        ]
    );
    Ok(())
}

#[test]
fn incremental_edit_conflicts_are_explicit_and_hidden_structure_stays_lazy() -> Result<()> {
    let base = hue_plot(&["A", "A", "B", "B", "C", "C"])?;
    let ref_a = entry_ref("A");
    let ref_group = group_ref();
    let replacement = group("replacement")?;
    let update_label = |reference: &LegendRef, label: &str| -> LegendEdit {
        LegendEdit::update(reference.clone()).label(label).into()
    };
    let cases: Vec<(Vec<LegendEdit>, &str)> = vec![
        (
            vec![
                LegendEdit::remove(ref_a.clone()),
                update_label(&ref_a, "renamed"),
            ],
            "removed",
        ),
        (
            vec![
                update_label(&ref_a, "first"),
                update_label(&ref_a, "second"),
            ],
            "duplicates a label",
        ),
        (
            vec![LegendEdit::move_to(
                ref_a.clone(),
                LegendAnchor::after(ref_a.clone()),
            )],
            "moved",
        ),
        (
            vec![
                LegendEdit::remove(ref_a.clone()),
                LegendEdit::insert(LegendAnchor::after(ref_a.clone()), [entry("late")])?,
            ],
            "anchor",
        ),
        (
            vec![
                LegendEdit::replace(ref_group.clone(), replacement.clone()),
                update_label(&ref_a, "renamed"),
            ],
            "child entry",
        ),
        (
            vec![
                LegendEdit::remove(ref_group.clone()),
                update_label(&ref_a, "renamed"),
            ],
            "child entry",
        ),
        (
            vec![
                LegendEdit::replace(ref_group.clone(), replacement.clone()),
                LegendEdit::insert(LegendAnchor::before(ref_group.clone()), [replacement])?,
            ],
            "anchor",
        ),
    ];
    for (edits, needle) in cases {
        let error = base
            .clone()
            .legend_content(LegendContent::edit(edits)?)
            .render()
            .unwrap_err()
            .to_string();
        assert!(error.contains("conflict"), "{error}");
        assert!(error.contains(needle), "{error}");
    }

    let missing = LegendRef::group(LegendGroupKind::Entries)
        .field("missing")
        .entry("A");
    base.clone()
        .legend(LegendPolicy::Hidden)
        .legend_content(LegendContent::edit([LegendEdit::remove(missing)])?)
        .render()?;
    let duplicate = LegendEdit::update(ref_a).label("one").label("two");
    assert!(LegendContent::edit([duplicate])
        .unwrap_err()
        .to_string()
        .contains("more than once"));
    Ok(())
}

#[test]
fn shared_edits_use_merged_baseline_and_per_plot_restores_local_edits() -> Result<()> {
    let two = || hue_plot(&["A", "A", "B", "B"]);
    let ref_a = entry_ref("A");
    let local_child = || -> Result<_> {
        Ok(two()?.legend_content(LegendContent::edit([
            LegendEdit::update(ref_a.clone()).label("local-A")
        ])?))
    };

    let error = Canvas::grid(1, 1)?
        .size(900, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, local_child()?)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("shared") && error.contains("edit"),
        "{error}"
    );

    let child_pre = group("child-pre")?;
    let child_post = group("child-post")?;
    let child = two()?.legend_content(LegendContent::extend([child_pre], [child_post])?);
    let canvas_content = LegendContent::extend_with_edits(
        [group("canvas-pre")?],
        [group("canvas-post")?],
        [LegendEdit::update(ref_a.clone()).label("shared-A")],
    )?;
    let out = Canvas::grid(1, 2)?
        .size(1100, 520)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(canvas_content)
        .panel(0, 0, child)?
        .panel(0, 1, two()?)?
        .render()?;
    let texts = legend_texts(
        &out,
        &[
            "canvas-pre",
            "child-pre",
            "shared-A",
            "B",
            "child-post",
            "canvas-post",
        ],
    )?;
    assert_eq!(
        texts,
        [
            "canvas-pre",
            "child-pre",
            "shared-A",
            "B",
            "child-post",
            "canvas-post"
        ]
    );

    let missing = LegendRef::group(LegendGroupKind::Entries)
        .field("missing")
        .entry("A");
    let out = Canvas::grid(1, 1)?
        .size(900, 480)
        .legend_policy(CanvasLegendPolicy::PerPlot)
        .legend_content(LegendContent::edit([LegendEdit::remove(missing.clone())])?)
        .panel(0, 0, local_child()?)?
        .render()?;
    assert_eq!(legend_texts(&out, &["local-A", "B"])?, ["local-A", "B"]);

    let error = Canvas::grid(1, 1)?
        .size(900, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::edit([LegendEdit::remove(missing)])?)
        .panel(0, 0, two()?)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(error.contains("shared legend owner"), "{error}");
    Ok(())
}
