//! Dash distances follow the original contour across a label gap.
use super::{line, numbers};
use lichtung_plot::{
    elements::{ElementEdit, LayerSlot},
    layout::{PanelPath, RectRef},
    style::{DashUnit, LineCap, LineJoin, LinePattern, PathEffect, Stroke},
    Color, Element, Plot, Result,
};

#[test]
fn a_cut_in_a_painted_space_leaves_the_next_round_cap_intact() -> Result<()> {
    let base = Plot::line_path(numbers("x", [1., 9.]), numbers("y", [5., 5.]))
        .size(360, 240)
        .x_limits(1., 9.)
        .y_limits(0., 10.)
        .show_markers(false);
    let road = base.element_ref(line(&base.element_ref(LayerSlot::Primary)?))?;
    let stroke = Stroke::new(Color::rgb(130, 0, 0), 4.)?
        .cap(LineCap::Round)
        .pattern(
            LinePattern::dashes([3., 2.25], 0.875)?
                .dash_unit(DashUnit::LineWidth)
                .gap_paint(Color::rgb(0, 0, 190)),
        );
    let frame = base
        .edit_elements([road.clone()], [ElementEdit::stroke(stroke)])?
        .add(
            Element::pathtext(&road, " ")
                .align(lichtung_plot::text::PathAlign::End)
                .at(16.5)?
                .gap(0.)?,
        )?
        .render_for_picking()?;
    let (x, y) = frame.project((1., 5.))?.unwrap();
    let hit = |station| -> Result<bool> {
        Ok(frame
            .hit_test((x + station, y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)))
    };
    // Within a natural space the cut removes the second paint. The
    // untouched round cap at 17.5 still projects back to 15.5.
    assert!(!hit(15.)? && hit(15.75)?);
    Ok(())
}

#[test]
fn a_cut_before_a_dashed_corner_preserves_the_join_limit() -> Result<()> {
    let plot = Plot::line_path(numbers("x", [0., 0.5, 0.5]), numbers("y", [0.5, 0.5, 0.9]))
        .show_markers(false)
        .size(640, 360)
        .x_limits(0., 1.)
        .y_limits(0., 1.);
    let road = plot.element_ref(line(&plot.element_ref(LayerSlot::Primary)?))?;
    let area = plot
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let corner = area.width() / 2.;
    let plot = plot
        .edit_elements(
            [road.clone()],
            [
                ElementEdit::line_width(10.)?,
                ElementEdit::line_pattern(Some(LinePattern::dashes([corner + 15., 25.], 5.)?)),
                ElementEdit::line_cap(LineCap::Square),
                ElementEdit::line_join(LineJoin::Miter),
            ],
        )?
        .add(Element::pathtext(&road, " ").at(44.)?.gap(6.)?)?;
    // A right angle needs a miter limit of at least sqrt(2).
    for (limit, miter) in [(2., true), (1.2, false)] {
        let frame = plot
            .clone()
            .edit_elements([road.clone()], [ElementEdit::miter_limit(limit)?])?
            .render_for_picking()?;
        let at = (
            area.left() + corner + 3.,
            area.top() + area.height() / 2. + 3.,
        );
        assert_eq!(
            frame
                .hit_test(at)?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)),
            miter
        );
    }
    Ok(())
}

#[test]
fn only_reserved_scientific_connectors_require_an_effect_stroke() -> Result<()> {
    use lichtung_plot::style::Paint;
    let fill = PathEffect::paint(Some(Paint::Solid(Color::rgb(30, 140, 70))), None)?;
    let base = Plot::line_path(numbers("x", [1., 4., 9.]), numbers("y", [6., 8., 6.]))
        .show_markers(false)
        .primary_path_effects([fill.clone()]);
    let road = base.element_ref(line(&base.element_ref(LayerSlot::Primary)?))?;
    let plot = base.add_named(Element::pathtext(&road, " ").gap(5000.)?, "label")?;
    assert!(plot
        .render()
        .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")));
    let label = plot.element_ref("label")?;
    plot.clone()
        .edit_elements([label], [ElementEdit::opacity(0.)?])?
        .render()?;
    Ok(())
}
