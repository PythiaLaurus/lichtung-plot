use lichtung_plot::{
    guides::{
        CanvasLegendPolicy, LegendContent, LegendEntry, LegendGroup, LegendGroupKind, LegendRef,
        LegendSymbol,
    },
    kind,
    layout::PanelPath,
    output::Format,
    scales::ScaleChannel,
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, TextTarget,
};

fn hue_scatter() -> Result<Plot<kind::Scatter>> {
    Ok(Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
    .hue(CategoryValues::new("group", ["A", "A", "B", "B"])?))
}

fn svg(output: &Output) -> Result<String> {
    Ok(String::from_utf8(output.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

#[test]
fn replace_mixes_authored_and_native_groups_and_entries() -> Result<()> {
    let mixed = LegendGroup::entries([
        LegendEntry::new("authored", LegendSymbol::line(Color::rgb(4, 5, 6))),
        LegendRef::group(LegendGroupKind::Entries)
            .field("group")
            .entry("B")
            .into(),
    ])?;
    let content = LegendContent::replace([
        LegendGroup::from(
            LegendRef::group(LegendGroupKind::Entries)
                .field("group")
                .channel(ScaleChannel::PointColor)
                .entry("A"),
        ),
        mixed,
        LegendGroup::from(LegendRef::group(LegendGroupKind::Entries).field("group")),
        LegendGroup::from(
            LegendRef::group(LegendGroupKind::Entries)
                .field("group")
                .entry("A"),
        ),
    ])?;
    let plot = hue_scatter()?.legend_content(content.clone());
    let page = Canvas::grid(1, 1)?.size(900, 540).panel(0, 0, &plot)?;
    let out = page.render()?;
    let panel = PanelPath::from((0, 0));
    for target in [
        TextTarget::guide_title(0),
        TextTarget::guide_entry(0, 0),
        TextTarget::guide_entry(1, 0),
        TextTarget::guide_entry(1, 1),
        TextTarget::guide_title(2),
        TextTarget::guide_entry(2, 0),
        TextTarget::guide_entry(2, 1),
        TextTarget::guide_entry(3, 0),
    ] {
        assert!(out
            .text_metrics_in(&panel, target)?
            .visible_bounds()
            .is_some());
    }
    assert!(out
        .text_metrics_in(&panel, TextTarget::guide_title(1))
        .is_err());
    assert_eq!(plot.get_legend_content(), &content);

    let display = svg(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let fills: Vec<String> = doc
        .descendants()
        .filter(|node| node.has_tag_name("circle"))
        .filter(|node| {
            node.attribute("cx")
                .is_some_and(|cx| cx.parse::<f64>().is_ok_and(|cx| cx > 780.))
        })
        .map(|node| node.attribute("fill").unwrap().to_owned())
        .collect();
    assert_eq!(fills.len(), 5);
    assert_eq!(fills[0], fills[2]);
    assert_eq!(fills[0], fills[4]);
    assert_eq!(fills[1], fills[3]);
    assert_ne!(fills[0], fills[1]);
    Ok(())
}

#[test]
fn shared_replace_reuses_merged_colorbar_at_original_numeric_scope() -> Result<()> {
    use lichtung_plot::{formatting::NumericLabels, NumericFormat};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let format = NumericFormat::default().set_function(move |ctx| {
        assert!(ctx.owner().is_shared() && ctx.owner().canvas_cell().is_none());
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(
            ctx.values()
                .iter()
                .enumerate()
                .map(|(index, _)| format!("tick-{index}"))
                .collect(),
        ))
    });
    let heat = |values: [f64; 2], format: &NumericFormat| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("x", ["A", "B"])?,
            CategoryValues::new("y", ["r", "r"])?,
            NumericValues::new("temperature", values),
        )
        .color_label_format(format.clone()))
    };
    let out = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::replace([LegendRef::group(
            LegendGroupKind::Colorbar,
        )
        .field("temperature")
        .channel(ScaleChannel::FillColor)])?)
        .panel(0, 0, heat([1., 5.], &format)?)?
        .panel(0, 1, heat([5., 9.], &format)?)?
        .render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(out
        .text_metrics(TextTarget::guide_title(0))?
        .visible_bounds()
        .is_some());
    assert!(out
        .text_metrics(TextTarget::guide_number(0, 0))?
        .visible_bounds()
        .is_some());
    assert!(svg(&out)?.contains(">tick-0</text>"));

    calls.store(0, Ordering::SeqCst);
    let missing = LegendRef::group(LegendGroupKind::Colorbar).field("missing");
    let error = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::replace([missing])?)
        .panel(0, 0, heat([1., 5.], &format)?)?
        .panel(0, 1, heat([5., 9.], &format)?)?
        .render()
        .unwrap_err()
        .to_string();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(error.contains("shared legend owner"), "{error}");
    assert!(error.contains("missing"), "{error}");
    Ok(())
}

#[test]
fn replace_reuses_native_alpha_interval_members() -> Result<()> {
    use lichtung_plot::scales::{AlphaEncoding, AlphaValues};

    let alpha = AlphaValues::threshold(
        NumericValues::new("confidence", [1., 4., 6., 9.]),
        [5.],
        [0.2, 0.8],
    )?;
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
    .point_alpha(AlphaEncoding::observations(alpha))?
    .legend_content(LegendContent::replace([
        LegendRef::group(LegendGroupKind::Alpha)
            .field("confidence")
            .channel(ScaleChannel::PointAlpha)
            .alpha_interval(None::<f64>, 5.),
        LegendRef::group(LegendGroupKind::Alpha)
            .field("confidence")
            .alpha_interval(5., None::<f64>),
    ])?);
    let out = plot.render()?;
    for section in 0..2 {
        assert!(out
            .text_metrics(TextTarget::guide_title(section))?
            .visible_bounds()
            .is_some());
        assert!(out
            .text_metrics(TextTarget::guide_entry(section, 0))?
            .visible_bounds()
            .is_some());
        assert!(out
            .text_metrics(TextTarget::guide_entry(section, 1))
            .is_err());
    }
    Ok(())
}

#[test]
fn shared_replace_materializes_selected_alpha_once_at_shared_scope() -> Result<()> {
    use lichtung_plot::{
        formatting::NumericLabels,
        scales::{AlphaEncoding, AlphaValues},
        NumericFormat,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let format = NumericFormat::default().set_function(move |ctx| {
        assert!(ctx.owner().is_shared() && ctx.owner().canvas_cell().is_none());
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(
            ctx.values()
                .iter()
                .enumerate()
                .map(|(index, _)| format!("a-{index}"))
                .collect(),
        ))
    });
    let alpha = AlphaValues::threshold(
        NumericValues::new("confidence", [1., 4., 6., 9.]),
        [5.],
        [0.2, 0.8],
    )?;
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
    .point_alpha(AlphaEncoding::observations(alpha))?
    .point_alpha_label_format(format);
    let out = Canvas::grid(1, 2)?
        .size(1000, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::replace([
            LegendRef::group(LegendGroupKind::Alpha)
                .field("confidence")
                .channel(ScaleChannel::PointAlpha)
                .alpha_interval(None::<f64>, 5.),
            LegendRef::group(LegendGroupKind::Alpha)
                .field("confidence")
                .alpha_interval(5., None::<f64>),
        ])?)
        .panel(0, 0, &plot)?
        .panel(0, 1, plot)?
        .render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    for section in 0..2 {
        assert!(out
            .text_metrics(TextTarget::guide_title(section))?
            .visible_bounds()
            .is_some());
        assert!(out
            .text_metrics(TextTarget::guide_entry(section, 0))?
            .visible_bounds()
            .is_some());
    }
    assert!(svg(&out)?.contains("a-0"));
    Ok(())
}

#[test]
fn replace_selects_ordered_pair_fields_and_keys() -> Result<()> {
    use lichtung_plot::guides::LegendComposition;

    let base = Plot::line(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
    .group(CategoryValues::new("arm", ["a", "a", "b", "b"])?)
    .hue(CategoryValues::new("site", ["x", "y", "x", "y"])?)
    .legend_composition(LegendComposition::Combined);
    let selected = LegendRef::group(LegendGroupKind::Entries)
        .fields(["arm", "site"])?
        .entry_pair([("arm", "a"), ("site", "y")])?;
    let out = base
        .clone()
        .legend_content(LegendContent::replace([selected])?)
        .render()?;
    assert!(out
        .text_metrics(TextTarget::guide_title(0))?
        .visible_bounds()
        .is_some());
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());
    assert!(out.text_metrics(TextTarget::guide_entry(0, 1)).is_err());
    let reversed = LegendRef::group(LegendGroupKind::Entries)
        .fields(["site", "arm"])?
        .entry_pair([("arm", "a"), ("site", "y")])?;
    assert!(base
        .legend_content(LegendContent::replace([reversed])?)
        .render()
        .is_err());
    Ok(())
}

#[test]
fn native_refs_reject_missing_targets_with_owner_and_keep_hidden_structural() -> Result<()> {
    use lichtung_plot::guides::LegendPolicy;

    let missing = LegendRef::group(LegendGroupKind::Entries)
        .field("missing")
        .entry("A");
    let error = hue_scatter()?
        .legend_content(LegendContent::replace([missing.clone()])?)
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("plot legend owner"), "{error}");
    assert!(error.contains("missing"), "{error}");
    assert!(error.contains("entries"), "{error}");

    hue_scatter()?
        .legend(LegendPolicy::Hidden)
        .legend_content(LegendContent::replace([missing.clone()])?)
        .render()?;
    for policy in [CanvasLegendPolicy::PerPlot, CanvasLegendPolicy::Hidden] {
        Canvas::grid(1, 1)?
            .legend_policy(policy)
            .legend_content(LegendContent::replace([missing.clone()])?)
            .panel(0, 0, hue_scatter()?)?
            .render()?;
    }

    let entry_group = LegendGroup::entries([
        LegendEntry::new("authored", LegendSymbol::point(None)),
        LegendRef::group(LegendGroupKind::Entries)
            .field("group")
            .entry("A")
            .into(),
    ])?;
    assert!(LegendGroupKind::parse("colorbar").is_ok());
    let independent = lichtung_plot::guides::Legend::groups([entry_group.clone()]);
    assert!(independent
        .unwrap_err()
        .to_string()
        .contains("automatic legend baseline"));
    assert!(LegendContent::append(entry_group)
        .unwrap_err()
        .to_string()
        .contains("LegendContent::replace"));

    let tick = LegendRef::group(LegendGroupKind::Colorbar).entry(0.0);
    assert!(LegendContent::replace([tick])
        .unwrap_err()
        .to_string()
        .contains("not selectable members"));
    let conflict = LegendRef::group(LegendGroupKind::Entries)
        .field("a")
        .fields(["b", "c"])?;
    assert!(LegendContent::replace([conflict])
        .unwrap_err()
        .to_string()
        .contains("mutually exclusive"));
    Ok(())
}
