use lichtung_plot::{
    composition::{ImageAsset, Placement},
    elements::LayerSlot,
    layout::PanelPath,
    output::{AccessibilityIssue as Issue, AccessibilityRole as Role, PublicationItem},
    plots::Cell,
    text::{
        TextBounds, TextElision, TextEllipsis, TextFailure, TextLayout, TextOverflow,
        TextVisibility,
    },
    Canvas, FormulaBox, NumericValues, Output, Plot, Result, Text, TextRun, TextSyntax,
};

fn points() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("day", [1., 2., 3.]),
        NumericValues::new("rate", [2., 1., 4.]),
    )
}

fn text_owners(output: &Output) -> Result<Vec<usize>> {
    let page = output.publication_page()?;
    let report = output.accessibility();
    assert!(std::ptr::eq(report.nodes(), page.accessibility().nodes()));
    let mut ids = Vec::new();
    for (index, item) in page.items().enumerate() {
        if matches!(item, PublicationItem::GlyphRun { .. }) {
            let id = page
                .item_node(index)
                .expect("each native text mark has an owner");
            assert!(report.node(id).unwrap().label().is_some());
            ids.push(id);
        } else if matches!(
            item,
            PublicationItem::Pop
                | PublicationItem::PushClip { .. }
                | PublicationItem::PushGroup { .. }
                | PublicationItem::PushTransform(_)
        ) {
            assert_eq!(page.item_node(index), None);
        }
    }
    assert_eq!(page.item_node(page.items().len()), None);
    for node in report.nodes() {
        for &child in node.children() {
            assert_eq!(report.node(child).unwrap().parent(), Some(node.index()));
        }
    }
    Ok(ids)
}

#[test]
fn logical_heading_and_description_survive_ellipsis_and_repeated_reads() -> Result<()> {
    let title = Text::new("abcdefghijklmno").layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(78.), None, None)?)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::End).marker("!"),
                TextFailure::Error,
            )),
    );
    let plot = points()
        .title(title)
        .subtitle(Text::math(r"\frac{a}{b}"))
        .alt_text(Text::from_markup("Trend <b>α</b>", TextSyntax::Html)?);
    let out = plot.clone().render()?;
    let root = out.accessibility().root();
    assert_eq!(root.alt_text(), Some("Trend α"));
    assert_eq!(root.label(), Some("abcdefghijklmno"));
    let title_id = root.children()[0];
    let nodes = out.accessibility().nodes();
    assert_eq!(nodes[title_id].role(), Role::Heading);
    assert!(nodes
        .iter()
        .any(|n| n.role() == Role::Subtitle && n.label() == Some("(a)/(b)")));
    assert!(nodes
        .iter()
        .any(|n| n.role() == Role::Tick && n.axis().is_some()));
    assert!(nodes
        .iter()
        .any(|n| n.role() == Role::Series && n.omitted_markers() == 3));
    assert!(text_owners(&out)?.contains(&title_id));
    assert_eq!(text_owners(&out)?, text_owners(&out.clone())?);
    let changed = plot
        .alt_text("Changed")
        .title(Text::new("Gone").layout(TextLayout::default().visibility(TextVisibility::hidden())))
        .render()?;
    assert_eq!(changed.accessibility().root().label(), None);
    assert_eq!(root.alt_text(), Some("Trend α"));
    Ok(())
}

#[test]
fn overlays_belong_to_their_actual_panel_and_slot() -> Result<()> {
    let chart = points()
        .title("Same")
        .alt_text("Main")
        .overlay(points().alt_text("Second series"))?;
    let out = Canvas::grid(1, 2)?
        .size(1200, 500)
        .title("Both")
        .alt_text("Study")
        .panel(0, 0, &chart)?
        .panel(0, 1, &chart)?
        .render()?;
    let report = out.accessibility();
    assert_eq!(report.root().alt_text(), Some("Study"));
    assert_eq!(report.root().label(), Some("Both"));
    let page = out.publication_page()?;
    for col in 0..2 {
        let path = PanelPath::root().panel(0, col);
        let panel = report
            .nodes()
            .iter()
            .find(|n| n.role() == Role::Panel && n.panel() == &path)
            .unwrap();
        assert_eq!(panel.alt_text(), Some("Main"));
        assert_eq!(panel.label(), Some("Same"));
        let layer = report
            .nodes()
            .iter()
            .find(|n| n.role() == Role::Overlay && n.panel() == &path)
            .unwrap();
        assert_eq!(layer.alt_text(), Some("Second series"));
        assert_eq!(layer.layer(), Some(LayerSlot::Added(0)));
        assert_eq!(layer.omitted_markers(), 3);
        assert!(page
            .items()
            .enumerate()
            .any(|(i, _)| page.item_node(i) == Some(layer.index())));
    }
    text_owners(&out)?;
    Ok(())
}

#[test]
fn repeated_frozen_figures_have_independent_occurrences() -> Result<()> {
    let child = Plot::drawing()
        .size(180, 90)
        .title("Same")
        .alt_text("Badge")
        .render()?;
    let base = Plot::drawing()
        .size(380, 130)
        .title("Base")
        .caption("End")
        .render()?;
    let composed = base.compose([
        Placement::at(&child, (0., 32.))?,
        Placement::at(&child, (190., 32.))?,
    ])?;
    let page = composed.output();
    let ids = text_owners(page)?;
    let nodes = page.accessibility().nodes();
    let figures: Vec<_> = nodes
        .iter()
        .filter(|n| n.alt_text() == Some("Badge"))
        .collect();
    assert_eq!(figures.len(), 2);
    for (i, figure) in figures.iter().enumerate() {
        assert_eq!(figure.placement(), Some(i));
        assert!(ids.contains(&figure.children()[0]));
    }
    assert_ne!(figures[0].children()[0], figures[1].children()[0]);
    assert_eq!(page.accessibility().root().label(), Some("Base"));
    let last = *page.accessibility().root().children().last().unwrap();
    assert_eq!(nodes[last].role(), Role::Caption);
    let frame = Canvas::grid(1, 2)?
        .size(900, 250)
        .panel(0, 0, page)?
        .panel(0, 1, page)?
        .render()?;
    let ids = text_owners(&frame)?;
    let headings: Vec<_> = frame
        .accessibility()
        .nodes()
        .iter()
        .filter(|n| n.role() == Role::Heading && n.label() == Some("Same"))
        .collect();
    assert_eq!(headings.len(), 4);
    assert!(headings.iter().all(|h| ids.contains(&h.index())));
    Ok(())
}

#[test]
fn unreadable_sources_are_not_silently_described() -> Result<()> {
    let asset=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><rect width="12" height="6" fill="red"/></svg>"#)?;
    let flat = asset.compose([])?;
    assert!(!flat.output().accessibility().has_text());
    assert!(flat
        .output()
        .accessibility()
        .nodes()
        .iter()
        .any(|n| n.issue() == Some(Issue::UnlabelledImage)));
    let graphic = Text::runs(vec![TextRun::formula(FormulaBox::from_asset(asset, 8.)?)]);
    let output = Plot::drawing().title(graphic.clone()).render()?;
    assert!(output
        .accessibility()
        .nodes()
        .iter()
        .any(|n| n.issue() == Some(Issue::UnlabelledFormula)));
    assert!(output.accessibility().root().label().is_none());
    let err = Plot::drawing()
        .alt_text(graphic.clone())
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("alt_text") && err.contains("run [0]"), "{err}");
    let covered = Plot::drawing().title(graphic.alt_text("ratio")).render()?;
    assert_eq!(covered.accessibility().root().label(), Some("ratio"));
    Ok(())
}

#[test]
fn table_header_spans_and_cell_anchors_survive_paint_passes() -> Result<()> {
    let table = Plot::table([[Cell::new("a"), Cell::new("b")]])?
        .row_headers(["sample"])?
        .set_column_header(0, Cell::new("Group").span(1, 2)?)?
        .alt_text("Read across");
    let out = Canvas::grid(1, 1)?.panel(0, 0, table)?.render()?;
    let nodes = out.accessibility().nodes();
    let header = nodes
        .iter()
        .find(|n| n.role() == Role::ColumnHeader)
        .unwrap();
    assert_eq!(
        (header.column(), header.span(), header.label()),
        (Some(0), [1, 2], Some("Group"))
    );
    let table = &nodes[header.parent().unwrap()];
    assert_eq!(table.role(), Role::Table);
    assert_eq!(
        nodes[table.parent().unwrap()].alt_text(),
        Some("Read across")
    );
    let cells: Vec<_> = nodes.iter().filter(|n| n.role() == Role::Cell).collect();
    assert_eq!(cells.len(), 2);
    for cell in &cells {
        let headers: Vec<_> = out
            .accessibility()
            .cell_headers(cell.index())
            .map(|id| nodes[id].label())
            .collect();
        assert_eq!(headers, [Some("Group"), Some("sample")]);
    }
    assert!(cells
        .iter()
        .any(|c| c.row() == Some(0) && c.column() == Some(1) && c.label() == Some("b")));
    text_owners(&out)?;
    Ok(())
}

#[test]
fn panel_reading_order_and_guide_units_follow_the_selected_owners() -> Result<()> {
    use lichtung_plot::{
        layout::{PanelTagSequence, ReadingDirection},
        scales::{ScaleChannel, SizeScale},
    };
    let chart = points()
        .point_size(
            NumericValues::new("area", [3., 4., 7.]),
            SizeScale::area(2., 5.)?,
        )
        .point_size_label(Text::math(r"x^2").alt_text("area in square metres"));
    let page = Canvas::grid(1, 2)?
        .size(1500, 560)
        .auto_panel_tags(PanelTagSequence::lower_alpha().direction(ReadingDirection::RightToLeft))
        .panel(0, 0, &chart)?
        .panel(0, 1, &chart)?
        .render()?;
    let report = page.accessibility();
    let panels: Vec<_> = report
        .root()
        .children()
        .iter()
        .map(|&i| &report.nodes()[i])
        .filter(|n| n.role() == Role::Panel)
        .collect();
    assert_eq!(panels[0].panel(), &PanelPath::root().panel(0, 1));
    for p in panels {
        let scale = report
            .nodes()
            .iter()
            .find(|n| n.role() == Role::Guide && n.panel() == p.panel() && n.scale().is_some())
            .unwrap();
        assert_eq!(scale.label(), Some("area in square metres"));
        assert_eq!(scale.scale().unwrap().channel(), ScaleChannel::PointSize);
        assert_eq!(scale.scale().unwrap().panel(), p.panel());
    }
    text_owners(&page)?;
    Ok(())
}

#[test]
fn faceted_descriptions_stay_on_the_declaring_group() -> Result<()> {
    use lichtung_plot::{layout::FacetSpec, CategoryValues};
    let chart = points()
        .title("Rates")
        .alt_text("Two sites")
        .facet(FacetSpec::column(CategoryValues::new(
            "Site",
            ["East", "West", "East"],
        )?));
    let out = Canvas::grid(1, 1)?
        .size(1000, 500)
        .panel(0, 0, chart)?
        .render()?;
    let nodes = out.accessibility().nodes();
    let path = PanelPath::root().panel(0, 0);
    assert_eq!(
        nodes
            .iter()
            .filter(|n| n.alt_text() == Some("Two sites"))
            .count(),
        1
    );
    let owner = nodes
        .iter()
        .find(|n| n.panel() == &path && n.role() == Role::Panel)
        .unwrap();
    assert_eq!(owner.alt_text(), Some("Two sites"));
    assert_eq!(owner.label(), Some("Rates"));
    for name in ["East", "West"] {
        let cell = path.clone().facet(name);
        let label = format!("Site = {name}");
        assert!(nodes.iter().any(|n| n.panel() == &cell
            && n.role() == Role::Header
            && n.label() == Some(label.as_str())));
    }
    Ok(())
}

#[test]
fn requested_histogram_domains_preserve_normalization_and_shape() -> Result<()> {
    use lichtung_plot::{
        output::AccessibilityStatistic,
        plots::{HistogramComposite, HistogramInput, HistogramKde},
        stats::{HistogramBins, HistogramStat, ScientificResult},
    };
    let plot = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "distance",
        [0., 0.5, 3., 4.],
    )))
    .bins(HistogramBins::Count(3))
    .stat(HistogramStat::Density)
    .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal));
    assert!(plot
        .render()?
        .accessibility()
        .nodes()
        .iter()
        .all(|n| n.summaries().is_empty()));
    let rendered = plot.render_with_results()?;
    let ScientificResult::Histogram(actual) = rendered.results()[0].value() else {
        panic!("histogram")
    };
    let series = rendered
        .output()
        .accessibility()
        .nodes()
        .iter()
        .find(|n| n.role() == Role::Series)
        .unwrap();
    assert_eq!(series.summaries().len(), 3);
    for (i, summary) in series.summaries().iter().enumerate() {
        assert_eq!(
            summary.statistic(),
            AccessibilityStatistic::Histogram(HistogramStat::Density)
        );
        assert_eq!((summary.result(), summary.domain()), (0, i));
        assert_eq!(summary.shape(), actual.domains()[i].shape());
    }
    Ok(())
}

#[test]
fn publication_spec_and_frozen_final_size_audit_public_contract() -> Result<()> {
    use lichtung_plot::{
        composition::{ImageAsset, ObjectFit, Placement},
        layout::{Rect, SizeUnit},
        output::{
            Format, PngSizing, PublicationCheck, PublicationSeverity, PublicationSpec,
            PublicationVenue,
        },
        scales::SizeScale,
        text::{FontFamily, FontStack, GenericFontFamily, TextWeight},
        theme::TextTheme,
        Color, Text, Theme,
    };

    let nature = PublicationSpec::nature(1)?;
    let science = PublicationSpec::science(2)?;
    let chi = PublicationSpec::chi(1)?;
    let custom = PublicationSpec::custom(120.0)?;
    assert_eq!(
        (nature.venue(), nature.width_mm()),
        (PublicationVenue::Nature, 89.0)
    );
    assert_eq!(
        (science.venue(), science.width_mm()),
        (PublicationVenue::Science, 121.0)
    );
    assert_eq!(
        (chi.venue(), chi.width_mm()),
        (PublicationVenue::Chi, 86.868)
    );
    assert_eq!(
        (custom.venue(), custom.width_mm()),
        (PublicationVenue::Custom, 120.0)
    );
    assert!(PublicationSpec::nature(3).is_err());
    assert!(PublicationSpec::science(4).is_err());
    assert!(PublicationSpec::chi(0).is_err());
    assert!(PublicationSpec::custom(-1.0).is_err());

    let bold_8pt = TextTheme::new(
        FontStack::new([FontFamily::generic(GenericFontFamily::SansSerif)])?,
        Color::rgb(0, 0, 0),
        8.0 * (4.0 / 3.0),
        TextWeight::Bold,
        1.2,
    )?;
    let body_6pt = TextTheme::new(
        FontStack::new([FontFamily::generic(GenericFontFamily::SansSerif)])?,
        Color::rgb(0, 0, 0),
        6.0 * (4.0 / 3.0),
        TextWeight::Normal,
        1.2,
    )?;

    // Independent of Theme: Science theme rendered at Nature 1-col width.
    let figure = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 3.0]),
        NumericValues::new("y", [2.0, 1.0, 4.0]),
    )
    .theme(Theme::science())
    .size_with_unit(nature.width_mm(), 65.0, SizeUnit::Millimeter)?
    .point_size(
        NumericValues::new("s", [1.0, 1.0, 1.0]),
        SizeScale::radius(2.0, 2.0)?,
    )
    .point_size_legend(false)
    .panel_tag(Text::new("a").style(bold_8pt))?
    .title(Text::new("Rates").style(body_6pt))
    .render()?;

    let png = Plot::drawing()
        .size(100, 100)
        .render()?
        .encode(Format::png().sizing(PngSizing::Source))?;
    let raster = ImageAsset::from_png_bytes(&png)?;
    let composed = figure
        .compose([
            Placement::boxed(&raster, Rect::new(8.0, 8.0, 96.0, 96.0)?)?.fit(ObjectFit::Fill)
        ])?
        .output()
        .clone();

    let nat_report = composed.publication_report(nature)?;
    assert!((nat_report.scale() - 1.0).abs() < 1e-12);
    assert!((nat_report.final_height_mm() - 65.0).abs() < 1e-6);
    assert_eq!(nat_report.panel_tag_count(), 1);
    assert!(nat_report.font_count() > 0);
    assert!(!nat_report.findings().iter().any(|f| {
        f.severity() == PublicationSeverity::Warning && f.check() == PublicationCheck::PanelTag
    }));

    let sci_report = composed.publication_report(science)?;
    assert!(sci_report.scale() > 1.3);
    assert!(sci_report.has_warnings());
    assert!(sci_report.findings().iter().any(|f| {
        f.severity() == PublicationSeverity::Warning
            && f.check() == PublicationCheck::RasterResolution
    }));
    assert!(sci_report.findings().iter().any(|f| {
        f.severity() == PublicationSeverity::Warning && f.check() == PublicationCheck::MarkerSize
    }));

    let chi_report = composed.publication_report(chi)?;
    assert!(!chi_report.has_warnings());
    assert!(chi_report.min_text_pt().is_some());
    assert!(chi_report.min_raster_dpi().is_some());
    Ok(())
}
