use super::*;

#[test]
fn text_only_canvas_reserves_its_local_clip_inside_the_panel_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::TextPanel,
        output::Format,
        text::{TextBounds, TextLayout, TextOverflow},
        Text,
    };
    let body = Text::new("Unbroken").layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(10.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, TextPanel::new("Title", body)?)?;
    let data = canvas.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&data).unwrap()).unwrap();
    for (source, clipped) in [("Title", false), ("Unbroken", true)] {
        let node = svg
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(source))
            .unwrap();
        assert_eq!(
            node.ancestors().any(|n| n.has_attribute("clip-path")),
            clipped
        );
    }
    Ok(())
}

fn assert_px(actual: f64, expected: f64) {
    assert_eq!(
        actual.to_bits(),
        expected.to_bits(),
        "expected {expected} px, got {actual} px"
    );
}

fn check_odd_gap_origin_and_object_position(
    asset: lichtung_plot::composition::ImageAsset,
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, ObjectPosition, PanelImage},
        layout::{GridGap, Insets, Length, PositionComponent, RectRef, RelativeSpacing},
        Text, Theme,
    };

    let base = Theme::publication();
    let one_q = Length::px(RelativeSpacing::ratio(1, 1024)?)?;
    let three_q = Length::px(RelativeSpacing::ratio(3, 1024)?)?;
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero().left(one_q).top(Length::px(12.0)?))?
        .canvas_grid_gap(GridGap::all(three_q))?;
    let theme = base.customize().composition(comp).build()?;
    let image = PanelImage::from(asset)
        .fit(ObjectFit::None)
        .position(ObjectPosition::new(
            PositionComponent::fraction(1.0)?,
            PositionComponent::fraction(0.0)?,
        ));
    let titled = Canvas::split(
        [PositionComponent::fraction(0.5)?],
        [PositionComponent::px(80.0)?],
    )?
    .theme(theme)
    .title("Header above cuts")
    .size(400, 260)
    .panel(0, 0, image)?
    .panel(0, 1, Text::new("B"))?
    .panel(1, 0, Text::new("C"))?;
    let titled_out = titled.render()?;
    let titled_report = titled_out.layout_report()?;
    let left_cell = titled_report.rect(&RectRef::panel((0, 0)))?;
    let right_cell = titled_report.rect(&RectRef::panel((0, 1)))?;
    let lower_cell = titled_report.rect(&RectRef::panel((1, 0)))?;
    // Content span is 400*1024 - 1 = 409599 quanta from origin 1 -> midpoint 1 + 204799.5
    // rounds nearest-even to absolute 204800 (relative 204799). Gap 3 deducts 1 before and 2 after.
    assert_px(left_cell.left(), 1.0 / 1024.0);
    assert_px(left_cell.width(), 204_798.0 / 1024.0);
    assert_px(right_cell.left(), 204_802.0 / 1024.0);
    assert_px(
        ((right_cell.left() - (left_cell.left() + left_cell.width())) * 1024.0).round(),
        3.0,
    );
    // Vertical cut at 80 px is measured from the post-title content origin, not page top 0.
    assert!(left_cell.top() > 20.0);
    assert_px(
        ((left_cell.height() - (80.0 - 1.0 / 1024.0)) * 1024.0).round(),
        0.0,
    );
    assert_px(
        ((lower_cell.top() - (left_cell.top() + 80.0 + 2.0 / 1024.0)) * 1024.0).round(),
        0.0,
    );
    // ObjectPosition::fraction(1.0) still aligns the 10x10 image to the right edge of its
    // frame ((frame - object) * 1.0), leaving the left side background white.
    let pixels = titled_out.pixels()?;
    assert_eq!(
        assets::sample(
            &pixels,
            (left_cell.left() + 5.0).floor(),
            (left_cell.top() + 5.0).floor()
        ),
        [255, 255, 255, 255]
    );
    assert_eq!(
        assets::sample(
            &pixels,
            (left_cell.left() + left_cell.width() - 5.0).floor(),
            (left_cell.top() + 5.0).floor(),
        ),
        [20, 80, 160, 255]
    );
    Ok(())
}

#[test]
fn canvas_split_quantized_cuts_spans_overwrites_odd_gap_and_origin() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        layout::{GridCellState, PositionComponent, RectRef, ReservedSlot},
        Text,
    };

    let split = Canvas::split(
        [PositionComponent::fraction(0.5)?],
        [PositionComponent::fraction(0.5)?],
    )?;
    assert_eq!(split.get_x_cuts().len(), 1);
    assert_px(split.get_x_cuts()[0].get_fraction(), 0.5);
    assert_px(split.get_x_cuts()[0].get_offset(), 0.0);
    assert_eq!(split.get_y_cuts().len(), 1);

    // DF16 counterexample: 444 outer width - 32 root padding = 412 content width,
    // central cut 0.5, default 12px column gap -> [0, 200] and [212, 412] from origin 16,
    // and full-width span = 412.
    let page = split
        .clone()
        .size(444, 240)
        .panel(0, 0, Text::new("Left"))?
        .panel(0, 1, Text::new("Right"))?
        .panel_span(1, 0, 1, 2, Text::new("Across"))?;
    let report = page.layout_report()?;
    let c00 = report.rect(&RectRef::panel((0, 0)))?;
    let c01 = report.rect(&RectRef::panel((0, 1)))?;
    let span = report.rect(&RectRef::panel((1, 0)))?;
    assert_px(c00.left(), 16.0);
    assert_px(c00.width(), 200.0);
    assert_px(c01.left(), 228.0);
    assert_px(c01.width(), 200.0);
    assert_px(span.left(), 16.0);
    assert_px(span.width(), 412.0);
    let covered = report
        .grid_cells()
        .iter()
        .find(|cell| cell.row() == 1 && cell.column() == 1)
        .expect("covered cell report");
    assert_eq!(covered.state(), GridCellState::Covered);
    assert_eq!(covered.anchor(), Some((1, 0)));

    // Strict insertion rejects covered cells; set_panel removes the whole intersecting span.
    assert!(page.clone().panel(1, 1, Text::new("Conflict")).is_err());
    let replaced = page.clone().set_panel(1, 1, Text::new("Replaced"))?;
    assert!(replaced
        .slots()
        .iter()
        .all(|slot| !(slot.row() == 1 && slot.column() == 0)));
    let refilled = replaced.panel(1, 0, Text::new("Freed"))?;
    assert_eq!(refilled.slots().len(), 4);

    // Reservation + floating slot borrow retain exact occupancy and footprint.
    let asset = lichtung_plot::composition::ImageAsset::from_png_bytes(&assets::rgba_png(
        10,
        10,
        &[20, 80, 160, 255].repeat(100),
    ))?;
    let reserved = split
        .size(444, 240)
        .reserve(0, 0, ReservedSlot::at_least(50.0, 20.0)?)?
        .panel_placement(Placement::in_slot(&asset, 0, 0)?)?;
    assert!(!reserved.slots()[0].is_filled());
    let res_report = reserved.layout_report()?;
    assert_px(res_report.rect(&RectRef::slot(0, 0))?.width(), 200.0);

    check_odd_gap_origin_and_object_position(asset)
}

#[test]
fn canvas_split_natural_sizing_root_requests_wrapping_headers_and_feedback(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{GridGap, PositionComponent, RectRef, ReservedSlot},
        NumericValues, Plot, Text, Theme,
    };

    let scatter = || {
        Plot::scatter(
            NumericValues::new("time", [0.0, 2.0, 5.0, 10.0]),
            NumericValues::new("signal", [1.0, 3.0, 2.0, 4.0]),
        )
    };

    // Bare [] inference on y_cuts, wrapped prose in fixed 240px left column, and
    // Plot axis-gutter + ContentHeight feedback in flexible right column.
    let long_note = "Measured sensor calibration note with multiple words that must wrap inside the fixed left column instead of widening the split cut.";
    let strip = Canvas::split([240.0], [])?
        .panel(0, 0, Text::new(long_note))?
        .panel(0, 1, scatter())?;
    let out = strip.render()?;
    let report = out.layout_report()?;
    let note_rect = report.rect(&RectRef::panel((0, 0)))?;
    let plot_area = report.rect(&RectRef::plot_area((0, 1)))?;
    assert_px(note_rect.left(), 16.0);
    assert_px(note_rect.width(), 234.0);
    // Plot y-axis gutter stays inside column 1 (starts at 16 + 246 = 262), never crossing cut.
    assert!(plot_area.left() > 262.0);
    assert!(note_rect.height() > 50.0);

    // DF16 linear natural sizing: 30% track with 90px demand contributes 300px content width
    // (332px outer width with default 16+16 padding); verify Natural, MaxWidth, and ExactWidth.
    let base = Theme::publication();
    let zero_gap = base
        .customize()
        .composition(
            base.composition()
                .clone()
                .canvas_grid_gap(GridGap::zero())?,
        )
        .build()?;
    let prop = Canvas::split([PositionComponent::fraction(0.3)?], [])?
        .theme(zero_gap.clone())
        .reserve(0, 0, ReservedSlot::at_least(90.0, 40.0)?)?
        .reserve(0, 1, ReservedSlot::at_least(50.0, 40.0)?)?;
    let natural = prop.layout_report()?;
    assert_px(natural.viewport().width(), 332.0);
    assert_px(natural.rect(&RectRef::slot(0, 0))?.width(), 90.0);

    let capped_loose = prop.clone().max_width(400).layout_report()?;
    assert_px(capped_loose.viewport().width(), 332.0);
    assert!(prop.clone().max_width(240).preflight().is_err());

    let exact_w = prop.width(532).layout_report()?;
    assert_px(exact_w.viewport().width(), 532.0);
    assert_px(exact_w.rect(&RectRef::slot(0, 0))?.width(), 150.0);

    // Negative-slope middle track [fraction(0.5), px(240)] caps natural width at a
    // fractional upper bound (240 - 0.5*S >= 40.3 -> S <= 399.4 -> outer <= 431.4 -> 431).
    let upper_capped = Canvas::split(
        [
            PositionComponent::fraction(0.5)?,
            PositionComponent::px(240.0)?,
        ],
        [],
    )?
    .theme(zero_gap)
    .reserve(0, 0, ReservedSlot::at_least(150.0, 30.0)?)?
    .reserve(0, 1, ReservedSlot::at_least(40.3, 30.0)?)?
    .reserve(0, 2, ReservedSlot::at_least(100.0, 30.0)?)?
    .panel(
        0,
        2,
        Text::new("A wide trailing label that prefers more than 200 pixels of horizontal room"),
    )?;
    let capped_report = upper_capped.layout_report()?;
    assert_px(capped_report.viewport().width(), 431.0);
    assert!(capped_report.rect(&RectRef::slot(0, 1))?.width() >= 40.3);

    // Fixed-height y-cut row with a Plot under automatic height must fit inside its fixed
    // cut height rather than triggering a bogus ContentHeight miss, while row 1 grows.
    let stacked = Canvas::split([], [140.0])?
        .panel(0, 0, scatter())?
        .panel(1, 0, scatter())?;
    let stacked_report = stacked.layout_report()?;
    let top_row = stacked_report.rect(&RectRef::panel((0, 0)))?;
    let bottom_row = stacked_report.rect(&RectRef::panel((1, 0)))?;
    assert!(top_row.height() < 134.0);
    assert!(bottom_row.height() > top_row.height());

    // Headers and row titles work on a 2x2 split, and combined fraction+offset cut works.
    let headed = Canvas::split(
        [PositionComponent::new(1.0, -180.0)?],
        [PositionComponent::px(120.0)?],
    )?
    .column_header(0, 1, "Main")?
    .column_header(1, 1, "Side")?
    .row_header(0, 1, "R0")?
    .row_title(1, "Lower section")?
    .panel(0, 0, Text::new("A"))?
    .panel(0, 1, Text::new("B"))?
    .panel(1, 0, Text::new("C"))?
    .panel(1, 1, Text::new("D"))?;
    let headed_report = headed.layout_report()?;
    let side = headed_report.rect(&RectRef::panel((0, 1)))?;
    assert_px(side.width(), 174.0);
    Ok(())
}

#[test]
fn canvas_split_rejects_invalid_cuts_fixed_overflow_and_lossy_recipes() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        composition::Placement,
        layout::{GridGap, PositionComponent, ReservedSlot},
        recipe::CanvasRecipeScope,
        Text, Theme,
    };

    // Construction rejections preserve declaration order without sorting and cite real positions.
    let oob = Canvas::split([0.0], []).err().expect("zero cut rejects");
    assert!(oob.to_string().contains("x_cuts[0]"));
    let dup = Canvas::split([240.0, 240.0], [])
        .err()
        .expect("coincident cuts reject");
    assert!(dup.to_string().contains("x_cuts[0]") && dup.to_string().contains("x_cuts[1]"));
    let inv = Canvas::split([], [300.0, 200.0])
        .err()
        .expect("inverted cuts reject");
    assert!(inv.to_string().contains("y_cuts[0]") && inv.to_string().contains("y_cuts[1]"));

    // Layout-time rejections: out-of-bounds, coincident/inverted mixed cuts, and gap collapse.
    let oob_layout = Canvas::split([240.0], [])?
        .size(200, 160)
        .panel(0, 0, Text::new("A"))?
        .preflight()
        .expect_err("cut past content width rejects");
    assert!(oob_layout.to_string().contains("x_cuts[0]"));

    let mixed = Canvas::split(
        [
            PositionComponent::px(240.0)?,
            PositionComponent::fraction(0.5)?,
        ],
        [],
    )?
    .panel(0, 0, Text::new("A"))?
    .panel(0, 1, Text::new("B"))?
    .panel(0, 2, Text::new("C"))?;
    let coincide = mixed
        .clone()
        .size(512, 160)
        .preflight()
        .expect_err("content 480 makes px(240) and fraction(0.5) coincide");
    assert!(
        coincide.to_string().contains("x_cuts[0]") && coincide.to_string().contains("x_cuts[1]")
    );
    let inverted = mixed
        .size(432, 160)
        .preflight()
        .expect_err("content 400 makes px(240) > fraction(0.5)");
    assert!(
        inverted.to_string().contains("x_cuts[0]") && inverted.to_string().contains("x_cuts[1]")
    );

    let gap_collapse = Canvas::split([5.0], [])?
        .panel(0, 0, Text::new("A"))?
        .preflight()
        .expect_err("5px cut with 12px default gap collapses track 0");
    assert!(gap_collapse.to_string().contains("column 0"));

    // Fixed 80px track cannot satisfy hard 90px requirement even under Natural sizing.
    let base = Theme::publication();
    let zero_gap = base
        .customize()
        .composition(
            base.composition()
                .clone()
                .canvas_grid_gap(GridGap::zero())?,
        )
        .build()?;
    let fixed_overflow = Canvas::split([80.0], [])?
        .theme(zero_gap)
        .reserve(0, 0, ReservedSlot::at_least(90.0, 40.0)?)?
        .preflight()
        .expect_err("fixed 80px track rejects hard 90px");
    assert!(fixed_overflow.to_string().contains("column 0..1"));

    // Recipe capture rejects Full/Layout scopes (and Placement wrapping a split Canvas)
    // so cuts cannot be silently dropped, while Style preserves cuts on apply_style.
    let split = Canvas::split([240.0], [])?
        .panel(0, 0, Text::new("A"))?
        .panel(0, 1, Text::new("B"))?;
    assert!(split.get_recipe().is_err());
    assert!(split
        .get_recipe_with_scope(CanvasRecipeScope::Layout)
        .is_err());
    let placed = Placement::at(&split, (0.0, 0.0))?;
    assert!(placed.get_recipe().is_err());
    assert!(
        lichtung_plot::composition::CompositionPlan::new(&split, [])?
            .get_recipe()
            .is_err()
    );
    assert!(Canvas::grid(1, 1)?
        .reserve(0, 0, ReservedSlot::at_least(50.0, 20.0)?)?
        .panel_placement(Placement::in_slot(&split, 0, 0)?)?
        .get_recipe()
        .is_err());

    let style = split.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    let styled = split.apply_style(&style)?;
    assert_eq!(styled.get_x_cuts(), &[PositionComponent::px(240.0)?]);
    Ok(())
}
