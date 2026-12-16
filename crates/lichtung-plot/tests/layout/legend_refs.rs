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
    let valid = LegendRef::group(LegendGroupKind::Colorbar)
        .field("temperature")
        .channel(ScaleChannel::FillColor);
    let out = page
        .clone()
        .legend_content(LegendContent::replace([valid.clone()])?)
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
        .legend_content(LegendContent::replace([valid, missing])?)
        .render()
        .unwrap_err()
        .to_string();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(error.contains("shared legend owner"), "{error}");
    assert!(error.contains("missing"), "{error}");
    Ok(())
}

#[test]
fn replace_alpha_reference_formats_only_the_selected_channel_once() -> Result<()> {
    use lichtung_plot::{data::Bounds, formatting::NumericLabels, NumericFormat};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let format = |kind: &'static str, counter: Arc<AtomicUsize>| {
        NumericFormat::default().set_function(move |ctx| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(NumericLabels::new(
                ctx.values()
                    .iter()
                    .enumerate()
                    .map(|(index, _)| format!("{kind}-{index}"))
                    .collect(),
            ))
        })
    };
    let plot = Plot::point_interval(
        CategoryValues::new("category", ["a", "b", "c"])?,
        NumericValues::new("estimate", [1., 2., 3.]),
        Bounds::new(
            NumericValues::new("lower", [0., 1., 2.]),
            NumericValues::new("upper", [2., 3., 4.]),
        ),
    )
    .point_alpha(AlphaEncoding::observations(AlphaValues::threshold(
        NumericValues::new("power", [1., 2., 3.]),
        [2.5],
        [0.3, 0.9],
    )?))?
    .line_alpha(AlphaEncoding::observations(AlphaValues::threshold(
        NumericValues::new("weight", [1., 2., 3.]),
        [2.5],
        [0.3, 0.9],
    )?))?
    .point_alpha_label_format(format("point", calls[0].clone()))
    .line_alpha_label_format(format("line", calls[1].clone()))
    .size(900, 520);
    let count = || {
        (
            calls[0].load(Ordering::SeqCst),
            calls[1].load(Ordering::SeqCst),
        )
    };
    let run = |content: LegendContent| {
        for call in &calls {
            call.store(0, Ordering::SeqCst);
        }
        plot.clone().legend_content(content).render().is_ok()
    };
    let power = LegendRef::group(LegendGroupKind::Alpha).field("power");
    assert!(run(LegendContent::replace([power.clone(), power])?));
    assert_eq!(count(), (1, 0));
    assert!(run(LegendContent::replace([LegendRef::group(
        LegendGroupKind::Alpha,
    )
    .field("weight")])?));
    assert_eq!(count(), (0, 1));
    assert!(!run(LegendContent::replace([LegendRef::group(
        LegendGroupKind::Alpha
    )])?));
    assert_eq!(count(), (0, 0));
    assert!(!run(LegendContent::replace([LegendRef::group(
        LegendGroupKind::Alpha
    )
    .field("weight")
    .alpha_interval(1., 2.)])?));
    assert_eq!(count(), (0, 0));
    Ok(())
}

#[test]
fn native_refs_reject_missing_targets_with_owner_and_keep_hidden_structural() -> Result<()> {
    use lichtung_plot::data::{RawKey, UnavailableKey};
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
    let nested = LegendRef::group(LegendGroupKind::Entries).entry((true, f64::NAN));
    assert!(LegendContent::replace([nested])
        .unwrap_err()
        .to_string()
        .contains("non-finite"));
    let unavailable = RawKey::Unavailable(UnavailableKey::new("external")?);
    assert!(LegendContent::replace([
        LegendRef::group(LegendGroupKind::Alpha).alpha_sample(unavailable)
    ])
    .unwrap_err()
    .to_string()
    .contains("Unavailable"));
    let bad_pair = LegendRef::group(LegendGroupKind::Entries).entry_pair([("arm", "a")])?;
    assert!(LegendContent::replace([bad_pair])
        .unwrap_err()
        .to_string()
        .contains("exactly two"));
    Ok(())
}

fn counting_format(
    prefix: &'static str,
    counter: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> lichtung_plot::NumericFormat {
    use lichtung_plot::formatting::NumericLabels;
    use std::sync::atomic::Ordering;
    lichtung_plot::NumericFormat::default().set_function(move |ctx| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(
            ctx.values()
                .iter()
                .enumerate()
                .map(|(index, _)| format!("{prefix}-{index}"))
                .collect(),
        ))
    })
}

fn counting_build_group(
    counter: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> Result<LegendGroup> {
    use std::sync::atomic::Ordering;
    LegendGroup::entries([LegendEntry::new(
        "custom",
        LegendSymbol::build(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(lichtung_plot::Element::rect(0., 0., 8., 8.)?
                .fill(lichtung_plot::style::Paint::Solid(Color::rgb(12, 34, 56))))
        }),
    )])
}

#[test]
fn shared_alpha_disambiguates_unit_target_and_domain_before_callbacks() -> Result<()> {
    use lichtung_plot::{
        data::Bounds,
        plots::{BarInput, HistogramGeometry, HistogramInput},
        scales::{AlphaTarget, AlphaUnitKind},
        stats::HistogramStat,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = [
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
    ];
    let note = counting_build_group(calls[2].clone())?;
    let bin_bounds = Bounds::new(
        NumericValues::new("lo", [0., 5.]),
        NumericValues::new("hi", [5., 10.]),
    );
    let score = || {
        AlphaValues::linear(
            NumericValues::new("score", [2., 8.]),
            (0., 10.),
            (0.25, 1.0),
        )
    };
    let hist = Plot::histogram(HistogramInput::geometry(HistogramGeometry::bins(
        NumericValues::new("lo", [0., 5.]),
        NumericValues::new("hi", [5., 10.]),
        NumericValues::new("count", [3., 7.]),
        HistogramStat::Count,
    )))
    .fill_alpha(AlphaEncoding::bins(bin_bounds, [], score()?)?)?
    .fill_alpha_label_format(counting_format("bin", calls[0].clone()));
    let bar = Plot::bar(
        CategoryValues::new("cat", ["A", "B"])?,
        BarInput::estimates(NumericValues::new("value", [4., 6.])),
    )
    .fill_alpha(AlphaEncoding::keyed(
        [CategoryValues::new("cat", ["A", "B"])?],
        score()?,
    )?)?
    .fill_alpha_label_format(counting_format("agg", calls[1].clone()));
    let page = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, hist)?
        .panel(0, 1, bar)?;
    let counts = || calls.each_ref().map(|c| c.load(Ordering::SeqCst));

    let ambiguous = LegendRef::group(LegendGroupKind::Alpha)
        .field("score")
        .channel(ScaleChannel::FillAlpha);
    let error = page
        .clone()
        .legend_content(LegendContent::replace([
            note.clone(),
            LegendGroup::from(ambiguous),
        ])?)
        .render()
        .unwrap_err()
        .to_string();
    assert_eq!(counts(), [0, 0, 0]);
    assert!(
        error.contains("target fill unit bin domain [0, 10]")
            && error.contains("target fill unit aggregate domain [0, 10]"),
        "{error}"
    );

    let bin_alpha = LegendRef::group(LegendGroupKind::Alpha)
        .field("score")
        .target(AlphaTarget::Fill)
        .unit(AlphaUnitKind::Bin);
    let near_miss = bin_alpha.clone().domain(0., 10.0_f64.next_up())?;
    assert!(page
        .clone()
        .legend_content(LegendContent::replace([
            note.clone(),
            LegendGroup::from(near_miss),
        ])?)
        .render()
        .is_err());
    assert_eq!(counts(), [0, 0, 0]);

    let exact_bin = bin_alpha.domain(0., 10.)?;
    page.legend_content(LegendContent::replace([
        note,
        LegendGroup::from(exact_bin),
    ])?)
    .render()?;
    assert_eq!(counts(), [1, 0, 1]);
    Ok(())
}

#[test]
fn colorbar_domain_uses_final_semantic_bounds_and_excludes_channel_blocks() -> Result<()> {
    use lichtung_plot::{
        guides::{LegendAnchor, LegendEdit},
        scales::ColorChannel,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let format = counting_format("v", calls[0].clone());
    let note = counting_build_group(calls[1].clone())?;
    let heat = |values: [f64; 2]| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("x", ["A", "B"])?,
            CategoryValues::new("y", ["r", "r"])?,
            NumericValues::new("temperature", values),
        )
        .color_label("fake [0, 1]")
        .color_label_format(format.clone()))
    };
    let shared = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heat([1., 5.])?)?
        .panel(0, 1, heat([5., 9.])?)?;
    let counts = || calls.each_ref().map(|c| c.load(Ordering::SeqCst));

    for wrong in [(1., 5.), (0., 1.), (1., 9.0_f64.next_up())] {
        let target = LegendRef::group(LegendGroupKind::Colorbar)
            .field("temperature")
            .domain(wrong.0, wrong.1)?;
        assert!(shared
            .clone()
            .legend_content(LegendContent::extend_with_edits(
                [note.clone()],
                [],
                [LegendEdit::update(target).label("renamed")],
            )?)
            .render()
            .is_err());
        assert_eq!(counts(), [0, 0]);
    }

    let merged = LegendRef::group(LegendGroupKind::Colorbar)
        .field("temperature")
        .domain(1., 9.)?;
    let out = shared
        .legend_content(LegendContent::edit([
            LegendEdit::update(merged.clone()).label("renamed").into(),
            LegendEdit::insert(LegendAnchor::after(merged), [note])?,
        ])?)
        .render()?;
    assert_eq!(counts(), [1, 1]);
    assert!(svg(&out)?.contains("renamed"));

    Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["r", "r"])?,
        NumericValues::new("const_v", [5., 5.]),
    )
    .legend_content(LegendContent::replace([LegendRef::group(
        LegendGroupKind::Colorbar,
    )
    .field("const_v")
    .domain(5., 5.)?])?)
    .render()?;

    let scatter_channel = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 3.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("temperature", [1., 9.])).unit("K"));
    assert!(scatter_channel
        .legend_content(LegendContent::replace([LegendRef::group(
            LegendGroupKind::Colorbar,
        )
        .field("temperature")
        .domain(1., 9.)?])?)
        .render()
        .is_err());
    Ok(())
}
