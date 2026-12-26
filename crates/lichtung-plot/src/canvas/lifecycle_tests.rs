use super::*;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

#[test]
fn shared_guide_formatter_runs_once_on_the_combined_color_domain() {
    use crate::formatting::{NumericPurpose, NumericRole};
    use crate::NumericFormat;
    let guide_calls = Arc::new(AtomicUsize::new(0));
    let guide = {
        let invocations = guide_calls.clone();
        NumericFormat::from_specifier(".0f")
            .unwrap()
            .set_function(move |context| {
                assert_eq!(context.role(), NumericRole::ContinuousColor);
                assert!(context.owner().is_shared());
                assert_eq!(context.domain().unwrap().data_limits(), Some((1.01, 3.2)));
                assert_eq!(context.purpose(), NumericPurpose::ActualSet);
                invocations.fetch_add(1, Ordering::SeqCst);
                Ok(context.format_builtin()?.explanation("Combined guide"))
            })
    };
    let heatmap = |values| {
        Plot::heatmap(
            crate::CategoryValues::new("column", ["raw_a", "raw_b"]).unwrap(),
            crate::CategoryValues::new("row", ["raw_row", "raw_row"]).unwrap(),
            crate::NumericValues::new("color", values),
        )
        .color_label_format(guide.clone())
    };
    let root = Canvas::grid(1, 2)
        .unwrap()
        .size(960, 440)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heatmap([1.01, 1.02]))
        .unwrap()
        .panel(0, 1, heatmap([3.1, 3.2]))
        .unwrap()
        .preflight_plan()
        .unwrap();
    assert_eq!(guide_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        root.plan()
            .retained_text()
            .iter()
            .filter(|(_, text)| text.source == "Combined guide")
            .count(),
        1
    );
}

#[test]
fn position_functions_consume_shared_views_once_and_freeze_without_optional_reuse(
) -> crate::Result<()> {
    use crate::formatting::{NumericIdentity, NumericOperand, NumericPurpose};
    let observed = Arc::new(Mutex::new(std::collections::BTreeSet::new()));
    let calls = observed.clone();
    let frozen = Arc::new(AtomicBool::new(false));
    let guard = frozen.clone();
    let generation = crate::coordinates::TickGeneration::function(move |context| {
        assert!(!guard.load(Ordering::SeqCst));
        assert_eq!(
            context.domain().origin(),
            crate::formatting::NumericRangeOrigin::ParentResolved
        );
        let range = context.domain().data_limits().unwrap();
        assert!(range.0 <= 0.0 && range.1 >= 120.0);
        assert!(calls.lock().unwrap().insert((
            context.owner().canvas_cell().unwrap(),
            range.0.to_bits(),
            range.1.to_bits(),
            context.span().to_bits()
        )));
        Ok(vec![80.0, 20.0, 20.0, -1e6, 1e6].into())
    });
    let guard = frozen.clone();
    let formatted = Arc::new(Mutex::new(Vec::new()));
    let seen = formatted.clone();
    let format = crate::NumericFormat::default().set_function(move |context| {
        assert!(!guard.load(Ordering::SeqCst));
        if context.purpose() == NumericPurpose::ActualSet {
            let positions = context
                .values()
                .iter()
                .map(|v| match (v.identity(), v.operand()) {
                    (
                        NumericIdentity::Tick {
                            axis: AxisRef::X,
                            source_index,
                        },
                        NumericOperand::Binary64(raw),
                    ) => (source_index, raw),
                    _ => panic!("lost tick identity"),
                });
            assert!(positions.eq([(0, 80.), (1, 20.), (2, 20.)]));
            seen.lock()
                .unwrap()
                .push(context.owner().canvas_cell().unwrap());
        }
        context.format_builtin()
    });
    let plot = |range| {
        Plot::scatter(
            crate::NumericValues::new("x", range),
            crate::NumericValues::new("y", [0.0, 1.0]),
        )
        .x_tick_generation(generation.clone())
        .x_tick_format(format.clone())
    };
    let panels = [(0, 0), (0, 1)];
    let canvas = Canvas::grid(2, 2)?
        .size(1600, 600)
        .panel(0, 0, plot([0.0, 100.0]))?
        .panel_span(0, 1, 2, 1, plot([20.0, 120.0]))?
        .range_group(AxisRef::X, panels)?;
    for disabled in [false, true] {
        frozen.store(false, Ordering::SeqCst);
        observed.lock().unwrap().clear();
        formatted.lock().unwrap().clear();
        crate::decorations::plan::children::DISABLE_CHILD_REUSE.with(|flag| flag.set(disabled));
        let result = canvas.preflight_plan();
        crate::decorations::plan::children::DISABLE_CHILD_REUSE.with(|flag| flag.set(false));
        let root = result?;
        for cell in panels {
            assert!(observed.lock().unwrap().iter().any(|entry| entry.0 == cell));
        }
        let mut owners = std::mem::take(&mut *formatted.lock().unwrap());
        owners.sort_unstable();
        assert_eq!(owners, panels);
        frozen.store(true, Ordering::SeqCst);
        let counters = capture_counters();
        let mut backend = root.plan().take_svg_backend()?;
        Canvas::render_preflighted(&root, &mut backend)?;
        assert_eq!(capture_counters(), counters);
    }
    Plot::scatter(
        crate::NumericValues::new("x", [0.0, 1.0]),
        crate::NumericValues::new("y", [0.0, 1.0]),
    )
    .x_ticks(vec![
        crate::coordinates::AxisTick::new(0.0, "start"),
        crate::coordinates::AxisTick::new(1.0, "end"),
    ])
    .x_tick_generation(crate::coordinates::TickGeneration::function(|_| {
        panic!("replaced locator")
    }))
    .x_tick_format(
        crate::NumericFormat::default().set_function(|_| panic!("exact labels supplied")),
    )
    .preflight()?;
    Ok(())
}

pub(super) fn capture_counters() -> ([usize; 6], [usize; 6]) {
    (
        [
            crate::data::SOURCE_COLUMN_READS.with(std::cell::Cell::get),
            crate::layout::Projection::test_projection_calls(),
            crate::font::canonical::FONT_SHAPE_CALLS.with(std::cell::Cell::get),
            crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get),
            crate::render::geometry::GEOMETRY_BACKEND_BEGINS.with(std::cell::Cell::get),
            crate::orchestrator::SELECTED_INTERIOR_MEASUREMENTS.with(std::cell::Cell::get),
        ],
        crate::font::canonical::planning_counts(),
    )
}

#[test]
fn shared_locator_uses_joint_span_excluding_density_strips() -> crate::Result<()> {
    use crate::layout::{MarginalRegion, PanelPath, RectRef};
    let spans = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&spans);
    let data = || crate::NumericValues::new("x", [1., 2., 3., 6., 8., 10.]);
    let marginal = Plot::marginal(
        data(),
        crate::NumericValues::new("y", [3., 6., 5., 9., 7., 5.]),
    );
    let peer = Plot::scatter(data(), data()).x_tick_generation(
        crate::coordinates::TickGeneration::function(move |ctx| {
            seen.lock().unwrap().push(ctx.span());
            Ok(vec![3., 5.].into())
        }),
    );
    let inner = Canvas::grid(1, 1)?.panel(0, 0, marginal)?;
    let out = Canvas::grid(1, 2)?
        .size(1450, 760)
        .subgrid(0, 0, inner)?
        .panel(0, 1, peer)?
        .range_group_with(
            AxisRef::X,
            crate::scales::RangeShare::Ticks,
            [PanelPath::from((0, 1)), PanelPath::from((0, 0)).panel(0, 0)],
        )?
        .render()?;
    let joint = PanelPath::from((0, 0))
        .panel(0, 0)
        .marginal(MarginalRegion::Joint);
    let width = out
        .layout_report()?
        .rect(&RectRef::plot_area(joint))?
        .width();
    assert!(spans
        .lock()
        .unwrap()
        .iter()
        .any(|span| (span - width).abs() < 0.001));
    Ok(())
}
