use lichtung_plot::{
    guides::{
        CanvasLegendPolicy, GuideHit, Legend, LegendComposition, LegendContent, LegendEntry,
        LegendGroup, LegendGroupKind, LegendRef, LegendSymbol,
    },
    kind,
    layout::PanelPath,
    output::Format,
    scales::{AlphaEncoding, AlphaValues, ScaleChannel},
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
fn replace_reuses_native_groups_and_members_at_their_real_owner() -> Result<()> {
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
    let page = Canvas::grid(1, 2)?
        .size(1100, 520)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(content)
        .panel(0, 0, hue_scatter()?)?
        .panel(0, 1, Legend::shared())?;
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let owner = PanelPath::from((0, 1));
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
            .text_metrics_in(&owner, target)?
            .visible_bounds()
            .is_some());
    }
    assert!(out
        .text_metrics_in(&owner, TextTarget::guide_title(1))
        .is_err());

    let display = svg(out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let mut hits = Vec::new();
    for circle in doc.descendants().filter(|node| node.has_tag_name("circle")) {
        let cx = circle.attribute("cx").unwrap().parse::<f64>().unwrap();
        let cy = circle.attribute("cy").unwrap().parse::<f64>().unwrap();
        for hit in frame.hit_test((cx, cy))? {
            if hit.panel() != &owner {
                continue;
            }
            if let Some(GuideHit::Symbol {
                section,
                index,
                color,
                ..
            }) = hit.guide()
            {
                hits.push((*section, *index, (color.red(), color.green(), color.blue())));
            }
        }
    }
    let at = |section: usize, index: usize| {
        hits.iter()
            .find(|&&(s, i, _)| s == section && i == index)
            .unwrap()
            .2
    };
    let (a, b, repeated) = (at(0, 0), at(1, 1), at(3, 0));
    assert_ne!(a, b);
    assert_eq!(repeated, a);
    Ok(())
}

#[test]
fn replace_selects_ordered_pair_fields_and_keys() -> Result<()> {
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
fn shared_replace_reuses_merged_colorbar_without_extra_formatting() -> Result<()> {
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
    let page = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heat([1., 5.], &format)?)?
        .panel(0, 1, heat([5., 9.], &format)?)?;
    let out = page
        .clone()
        .legend_content(LegendContent::replace([LegendRef::group(
            LegendGroupKind::Colorbar,
        )
        .field("temperature")
        .channel(ScaleChannel::FillColor)])?)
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

    calls.store(0, Ordering::SeqCst);
    let missing = LegendRef::group(LegendGroupKind::Colorbar).field("missing");
    let error = page
        .legend_content(LegendContent::replace([missing])?)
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
    let alpha = AlphaValues::threshold(
        NumericValues::new("confidence", [1., 4., 6., 9.]),
        [5.],
        [0.2, 0.8],
    )?;
    let out = Plot::scatter(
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
    ])?)
    .render()?;
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());
    assert!(out
        .text_metrics(TextTarget::guide_entry(1, 0))?
        .visible_bounds()
        .is_some());
    assert!(out.text_metrics(TextTarget::guide_entry(0, 1)).is_err());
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
    assert!(Legend::groups([entry_group.clone()])
        .unwrap_err()
        .to_string()
        .contains("automatic legend baseline"));
    assert!(LegendContent::append(entry_group)
        .unwrap_err()
        .to_string()
        .contains("LegendContent::replace"));
    assert!(
        LegendContent::replace([LegendRef::group(LegendGroupKind::Colorbar).entry(0.0)])
            .unwrap_err()
            .to_string()
            .contains("not selectable members")
    );
    let conflict = LegendRef::group(LegendGroupKind::Entries)
        .field("a")
        .fields(["b", "c"])?;
    assert!(LegendContent::replace([conflict])
        .unwrap_err()
        .to_string()
        .contains("mutually exclusive"));
    Ok(())
}
