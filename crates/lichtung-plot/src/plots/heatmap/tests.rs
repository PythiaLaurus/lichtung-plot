use super::*;

fn payload(result: &PlotRenderResult) -> &HeatmapPayload {
    let crate::layout::interior::MarkPayload::Heatmap(payload) =
        &result.marks.as_ref().unwrap().payload
    else {
        panic!("selected Heatmap payload")
    };
    payload
}

#[test]
fn annotation_contrast_uses_the_composited_cell_color() {
    let original_source = Plot::heatmap(
        crate::CategoryValues::new("column", ["a"]).unwrap(),
        crate::CategoryValues::new("row", ["one"]).unwrap(),
        crate::NumericValues::new("value", [1.0]),
    )
    .continuous_color_scale(
        crate::scales::ContinuousColorScale::sequential(
            None,
            Some(crate::scales::ColorDomain::exact(0.0, 1.0).unwrap()),
        )
        .unwrap(),
    )
    .annotations(true)
    .erase();
    let mut theme = crate::Theme::publication().resolve().unwrap();
    theme.typography.annotations.contrast.light.font_size = 22.0;
    theme.typography.annotations.contrast.dark.font_size = 11.0;
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    let panel = PixelRect::new(0.0, 400.0, 0.0, 300.0);
    let opaque = original_source
        .preflight_panel(original_source.kind(), panel, &theme)
        .unwrap();
    assert_eq!(
        payload(&opaque).cells[0]
            .text
            .as_ref()
            .unwrap()
            .plan
            .style
            .font_size
            .to_bits(),
        22.0_f64.to_bits()
    );
    let mapped = original_source.with_alpha(
        AlphaTarget::Fill,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new("cell confidence", [0.0]).unwrap(),
        ),
    );
    let transparent = mapped
        .preflight_panel(mapped.kind(), panel, &theme)
        .unwrap();
    let cell = &payload(&transparent).cells[0];
    assert_eq!(cell.fill.color.get_alpha().to_bits(), 0.0_f64.to_bits());
    let plan = &cell.text.as_ref().unwrap().plan;
    assert_eq!(plan.style.font_size.to_bits(), 11.0_f64.to_bits());
}

#[test]
fn cell_alpha_retains_original_members_through_normalized_order_and_missing_grid_cells() {
    let source = Plot::heatmap(
        crate::CategoryValues::new("column", [" B", "A", " B", "A"]).unwrap(),
        crate::CategoryValues::new("row", ["two", "one", "one", "two"]).unwrap(),
        crate::NumericValues::nullable("value", [Some(1.0), None, Some(-1.0), Some(0.0)]),
    )
    .source_rows(crate::data::SourceRows::new([100, 200, 300, 400]).unwrap())
    .x_category_order(crate::coordinates::CategoryOrder::explicit(["A", "B"]))
    .y_category_order(crate::coordinates::CategoryOrder::explicit(["one", "two"]))
    .with_alpha(
        AlphaTarget::Fill,
        crate::alpha::AlphaEncoding::observations(
            crate::alpha::AlphaValues::new("cell confidence", [0., 0.25, 1., 0.5]).unwrap(),
        ),
    )
    .labels(crate::formatting::Labels::raw())
    .erase();
    let operation = crate::font::canonical::OperationContext::new();
    let scope = crate::orchestrator::registration::Scope::new(
        source.description(),
        &operation,
        0,
        crate::layout::ComponentAddress::root()
            .child(crate::layout::AddressRole::PlotBody, 0)
            .unwrap(),
        crate::orchestrator::registration::RowSelection::Selected {
            input_slots: vec![3, 2, 0, 1],
            diagnostic_rows: vec![400, 300, 100, 200],
        },
        None,
        None,
    )
    .unwrap();
    let row_source =
        crate::data::source::RowSourceContext::new(source.description(), &scope, &operation);
    let (prepared, _) = prepare(
        source.description(),
        crate::data::PlotData::checked(source.description(), &scope, &row_source, &operation)
            .unwrap(),
        source
            .description()
            .continuous_selection_in(crate::Theme::publication().color_scales())
            .unwrap(),
        scope
            .numeric_binding(source.description(), &row_source, &operation)
            .unwrap(),
        crate::orchestrator::registration::ContinuousMaterialization::Local,
    )
    .unwrap();
    assert_eq!(
        prepared
            .fill_alphas
            .iter()
            .map(|member| member.map(|member| (
                member.slot,
                member.source_row,
                member.value.unwrap().alpha
            )))
            .collect::<Vec<_>>(),
        [
            None,
            Some((2, 300, 1.0)),
            Some((3, 400, 0.5)),
            Some((0, 100, 0.0))
        ]
    );
}

#[test]
fn merged_label_uses_first_widest_visible_run_in_physical_units() {
    let hidden = [true, false, false, true, false, true, false, true];
    let edges = [0., 1., 2., 3., 4., 7., 8., 11., 12.];
    let span = |run: std::ops::Range<usize>| (edges[run.start], edges[run.end]);
    // Two narrow adjacent cells must not displace the wider, single cell.
    assert_eq!(widest_run(&hidden, span), Some((1, 4., 7.)));
}
