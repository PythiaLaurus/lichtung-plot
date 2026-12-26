use lichtung_plot::{
    guides::{
        CanvasLegendPolicy, GuideHit, Legend, LegendComposition, LegendContent, LegendEdit,
        LegendEntry, LegendGroup, LegendGroupKind, LegendRef, LegendSymbol,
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
    let mut paints = Vec::new();
    let panel = out
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::panel(owner.clone()))?;
    for circle in doc.descendants().filter(|node| node.has_tag_name("circle")) {
        let cx = circle.attribute("cx").unwrap().parse::<f64>().unwrap();
        let cy = circle.attribute("cy").unwrap().parse::<f64>().unwrap();
        if cx < panel.left() {
            continue;
        }
        let fill = Color::hex(circle.attribute("fill").unwrap())?;
        paints.push((fill.red(), fill.green(), fill.blue()));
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
    // A complete native section keeps automatic glyphs. Only individually
    // selected members acquire authored symbol addresses.
    assert_eq!(repeated, a);
    assert_eq!(paints, [a, b, a, b, a]);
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
    let display = svg(&out)?;
    assert!(display.contains(">Arm × Site</text>") && display.contains(">A, Y</text>"));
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
    use lichtung_plot::{
        formatting::{NumericLabels, NumericRangeOrigin},
        guides::LegendPolicy,
        layout::RectRef,
        scales::{ContinuousColorScale, ScaleShare},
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
        let domain = ctx.domain().unwrap();
        assert_eq!(domain.origin(), NumericRangeOrigin::ParentResolved);
        assert_eq!(domain.data_limits(), Some((1., 10.)));
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(
            ctx.values()
                .iter()
                .enumerate()
                .map(|(index, _)| format!("tick-{index}"))
                .collect(),
        ))
    });
    let heat = |values: [f64; 2], unit| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("x", ["A", "B"])?,
            CategoryValues::new("y", ["r", "r"])?,
            NumericValues::new("temperature", values).unit(unit)?,
        )
        .color_label("Temperature")
        .color_label_format(format.clone()))
    };
    let receiver = heat([41., 50.], "°F")?
        .scale_target_unit(ScaleChannel::FillColor, "°C")?
        .legend(LegendPolicy::Hidden);
    let publication = lichtung_plot::Theme::publication();
    let authored = ContinuousColorScale::sequential(
        Some(publication.color_scales().get_sequential().clone()),
        None,
    )?;
    let authored_heat = heat([5., 9.], "degC")?.continuous_color_scale(authored);
    let page = Canvas::grid(1, 3)?
        .size(1500, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heat([1., 5.], "°C")?)?
        .panel(0, 1, authored_heat)?
        .panel(0, 2, receiver)?
        .scale_group_channel_with(ScaleShare::Full, ScaleChannel::FillColor, [(0, 1), (0, 2)])?;
    let valid = LegendRef::group(LegendGroupKind::Colorbar)
        .field("temperature")
        .channel(ScaleChannel::FillColor)
        .domain(1., 10.)?
        .owner((0, 0));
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

    // Every cell representing 5 °C uses the same mapping as the shared
    // scientific source, including the hidden Full receiver of 41 °F.
    let pixels = out.pixels()?;
    let report = out.layout_report()?;
    let color_at = |column, fraction| -> Result<[u8; 4]> {
        let area = report.rect(&RectRef::plot_area(PanelPath::from((0, column))))?;
        let x = area.left() + area.width() * fraction;
        let y = area.top() + area.height() / 2.;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let offset = y as usize * pixels.stride() + x as usize * 4;
        Ok(pixels.as_bytes()[offset..offset + 4].try_into().unwrap())
    };
    let common = color_at(0, 0.75)?;
    assert_eq!(svg(&out)?.matches(">tick-0</text>").count(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!([color_at(1, 0.25)?, color_at(2, 0.25)?], [common; 2]);
    assert_ne!(color_at(0, 0.25)?, common);

    calls.store(0, Ordering::SeqCst);
    let one_ulp = valid.clone().domain(1., 10.0_f64.next_up())?;
    let miss_ulp = LegendContent::replace([one_ulp])?;
    assert!(page.clone().legend_content(miss_ulp).render().is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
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
        plot.clone().legend_content(content).render()
    };
    let power = LegendRef::group(LegendGroupKind::Alpha).field("power");
    let point = run(LegendContent::replace([power.clone(), power])?)?;
    let point = svg(&point)?;
    assert_eq!(point.matches("point-0</text>").count(), 4);
    assert!(!point.contains("line-0"));
    assert_eq!(count(), (1, 0));
    let alpha = LegendRef::group(LegendGroupKind::Alpha);
    let weight = alpha.clone().field("weight");
    let line = run(LegendContent::replace([weight.clone()])?)?;
    let line = svg(&line)?;
    assert_eq!(line.matches("line-0</text>").count(), 2);
    assert!(!line.contains("point-0"));
    assert_eq!(count(), (0, 1));
    for invalid in [alpha, weight.alpha_interval(1., 2.)] {
        assert!(run(LegendContent::replace([invalid])?).is_err());
        assert_eq!(count(), (0, 0));
    }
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

#[test]
fn shared_alpha_unit_target_and_domain_disambiguate_before_formatting() -> Result<()> {
    use lichtung_plot::plots::{BarInput, HistogramGeometry, HistogramInput};
    use lichtung_plot::scales::{AlphaTarget, AlphaUnitKind};
    use lichtung_plot::{data::Bounds, formatting::NumericLabels, stats::HistogramStat};
    use std::sync::{atomic::AtomicUsize, atomic::Ordering::SeqCst, Arc};

    let fmt = |c: &Arc<AtomicUsize>| {
        let c = c.clone();
        lichtung_plot::NumericFormat::default().set_function(move |ctx| {
            c.fetch_add(1, SeqCst);
            Ok(NumericLabels::new(
                (0..ctx.values().len()).map(|i| format!("x{i}")).collect(),
            ))
        })
    };
    let (bin_n, agg_n) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let score = || AlphaValues::linear(NumericValues::new("score", [2., 8.]), (0., 10.), (0.2, 1.));
    let lo = NumericValues::new("lo", [0., 5.]);
    let hi = NumericValues::new("hi", [5., 10.]);
    let bins = HistogramGeometry::bins(
        lo.clone(),
        hi.clone(),
        NumericValues::new("n", [3., 7.]),
        HistogramStat::Count,
    );
    let hist = Plot::histogram(HistogramInput::geometry(bins))
        .fill_alpha(AlphaEncoding::bins(Bounds::new(lo, hi), [], score()?)?)?
        .fill_alpha_label_format(fmt(&bin_n));
    let cat = CategoryValues::new("cat", ["A", "B"])?;
    let bar = Plot::bar(
        cat.clone(),
        BarInput::estimates(NumericValues::new("v", [4., 6.])),
    )
    .fill_alpha(AlphaEncoding::keyed([cat], score()?)?)?
    .fill_alpha_label_format(fmt(&agg_n));
    let page = Canvas::grid(1, 2)?
        .size(1100, 480)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, hist)?
        .panel(0, 1, bar)?;
    let base = || LegendRef::group(LegendGroupKind::Alpha).field("score");
    let run = |r| {
        page.clone()
            .legend_content(LegendContent::replace([r])?)
            .render()
    };
    let err = run(base().channel(ScaleChannel::FillAlpha))
        .unwrap_err()
        .to_string();
    assert_eq!((bin_n.load(SeqCst), agg_n.load(SeqCst)), (0, 0));
    assert!(err.contains("target fill unit bin domain [0, 10]"), "{err}");
    assert!(
        err.contains("target fill unit aggregate domain [0, 10]"),
        "{err}"
    );
    let exact = base()
        .target(AlphaTarget::Fill)
        .unit(AlphaUnitKind::Bin)
        .domain(0., 10.)?;
    let out = run(exact)?;
    assert_eq!(svg(&out)?.matches(">x0</text>").count(), 1);
    assert_eq!((bin_n.load(SeqCst), agg_n.load(SeqCst)), (1, 0));
    Ok(())
}

#[test]
fn owner_filters_shared_legend_members_and_aliases() -> Result<()> {
    let full = AlphaValues::categorical(CategoryValues::new("level", ["a", "b", "c"])?, |_| 0.5)?;
    let plot = |levels: [&str; 4], keys: [usize; 4]| -> Result<Plot<kind::Scatter>> {
        Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4.]),
            NumericValues::new("y", [2., 1., 4., 3.]),
        )
        .hue(CategoryValues::new("group", levels)?)
        .point_alpha(AlphaEncoding::observations(full.select(keys)?))
    };
    let page = Canvas::grid(1, 2)?
        .size(1100, 520)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, plot(["A", "A", "B", "B"], [0, 1, 0, 1])?)?
        .panel(0, 1, plot(["B", "B", "C", "C"], [1, 2, 1, 2])?)?;
    let entries = |owner| {
        LegendRef::group(LegendGroupKind::Entries)
            .field("group")
            .owner(owner)
    };
    let out = page
        .clone()
        .legend_content(LegendContent::replace([entries((0, 0))])?)
        .render()?;
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 2))?
        .visible_bounds()
        .is_some());
    let shown = svg(&out)?;
    for key in ["A", "B", "C"] {
        assert_eq!(shown.matches(&format!(">{key}</text>")).count(), 1);
    }
    assert!(page
        .clone()
        .legend_content(LegendContent::replace([entries((0, 0)).entry("C")])?)
        .render()
        .is_err());
    let error = page
        .clone()
        .legend_content(LegendContent::edit([
            LegendEdit::remove(entries((0, 0)).entry("B")),
            LegendEdit::remove(entries((0, 1)).entry("B")),
        ])?)
        .render()
        .unwrap_err();
    assert!(matches!(error, lichtung_plot::Error::Data(_)));
    let alpha = |owner: (usize, usize), level: &str| -> LegendRef {
        LegendRef::group(LegendGroupKind::Alpha)
            .field("level")
            .owner(owner)
            .alpha_sample(level)
    };
    let selected = page
        .clone()
        .legend_content(LegendContent::replace([alpha((0, 1), "c")])?)
        .render()?;
    assert_eq!(svg(&selected)?.matches(">C</text>").count(), 1);
    assert!(page
        .legend_content(LegendContent::replace([alpha((0, 0), "c")])?)
        .render()
        .is_err());
    Ok(())
}

#[test]
fn shared_guide_uses_the_union_but_checks_members_on_the_exact_facet() -> Result<()> {
    let facets = hue_scatter()?.facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("station", ["N", "N", "S", "S"])?,
    ));
    let sibling = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    )
    .hue(CategoryValues::new("group", ["C", "B"])?);
    let page = Canvas::grid(1, 2)?
        .size(1440, 560)
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_composition(LegendComposition::Separate)
        .panel(0, 0, sibling)?
        .panel(0, 1, facets)?
        .name_panel(0, 1, "stations")?;
    let owner = LegendRef::group(LegendGroupKind::Entries)
        .field("group")
        .owner(PanelPath::from("stations").facet("S"));
    let out = page
        .clone()
        .legend_content(LegendContent::replace([owner.clone()])?)
        .render()?;
    let selected = page
        .clone()
        .legend_content(LegendContent::replace([owner.clone().entry("B")])?)
        .render()?;
    for (output, expected) in [(&out, vec!["A", "B", "C"]), (&selected, vec!["B"])] {
        let display = svg(output)?;
        let doc = roxmltree::Document::parse(&display).unwrap();
        let mut keys: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .filter(|text| matches!(*text, "A" | "B" | "C"))
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, expected);
    }
    // A belongs to N only; the common palette and legend do not give S that entry.
    let err = page
        .legend_content(LegendContent::replace([owner.entry("A")])?)
        .render()
        .unwrap_err();
    assert!(matches!(err, lichtung_plot::Error::Data(_)), "{err}");
    Ok(())
}
