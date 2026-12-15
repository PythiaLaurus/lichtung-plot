use super::*;
use crate::layout::PixelRect;

fn layout(
    panel: PixelRect,
    x: Vec<DisplayTick>,
    y: Vec<DisplayTick>,
    source: TickSource,
) -> Layout {
    let mut layout = Layout::envelope(PixelRect::new(80.0, 770.0, 60.0, 570.0));
    layout.projection = Projection::new((0.0, 3.0), (0.0, 3.0), panel.as_tuple()).with_categories(
        [x.len(), y.len()]
            .map(|count| (source == TickSource::SUPPLIED && count > 0).then_some(count)),
    );
    layout.x_axis.ticks = x;
    layout.y_axis.ticks = y;
    layout.x_axis.source = source;
    layout.y_axis.source = source;
    layout
}

#[test]
fn numeric_marks_ticks_and_grid_share_odd_quantum_spans_and_fractional_origins() {
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    for origin in [0.0, 1.0 / 1024.0, 0.1, -0.1] {
        let end = origin + 81_923.0 / 1024.0;
        let mut layout = layout(
            PixelRect::new(origin, end, origin, end),
            [1.0, 2.0, 3.0]
                .map(|value| DisplayTick::new(value, ""))
                .into(),
            [1.0, 2.0, 3.0]
                .map(|value| DisplayTick::new(value, ""))
                .into(),
            TickSource::EXACT,
        );
        layout.projection = Projection::new((1.0, 3.0), (1.0, 3.0), (origin, end, origin, end));
        let plan = layout.plan_axes(&theme).unwrap();
        let origin = crate::layout::kernel::nearest_spatial_quanta(origin).unwrap();
        for (index, offset) in [0, 40_962, 81_923].into_iter().enumerate() {
            let expected = (origin + offset) as f64 / 1024.0;
            let value = index as f64 + 1.0;
            let mark = layout.projection.project(value, value);
            assert_eq!(mark, (expected, expected));
            assert_eq!(
                plan.x_axis.ticks[index].segment[0].x.to_bits(),
                expected.to_bits()
            );
            assert_eq!(
                plan.y_axis.ticks[index].segment[0].y.to_bits(),
                expected.to_bits()
            );
            let grid = plan.grid.as_ref().unwrap();
            assert_eq!(grid.lines[index][0].x.to_bits(), expected.to_bits());
            assert_eq!(grid.lines[index + 3][0].y.to_bits(), expected.to_bits());
        }
    }
}

#[test]
fn projected_exact_ticks_keep_grid_and_segments_on_the_scientific_marks() {
    use crate::coordinates::{Aspect, AxisInterval, AxisScale};
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    let panel = PixelRect::new(60., 560., 45., 365.);
    let values = [1., 10., 100.];
    let ticks = || values.map(|position| DisplayTick::new(position, "")).into();
    let mut layout = layout(panel, ticks(), ticks(), TickSource::EXACT);
    layout.projection = Projection::new((1., 100.), (1., 100.), panel.as_tuple())
        .with_axis_transforms(
            AxisScale::Log10,
            AxisScale::Linear,
            true,
            true,
            vec![],
            vec![AxisInterval::open(20., 50.).unwrap()],
            Aspect::Auto,
        )
        .unwrap();
    let plan = layout.plan_axes(&theme).unwrap();
    let grid = &plan.grid.as_ref().unwrap().lines;
    for (index, value) in values.into_iter().enumerate() {
        let (x, y) = layout.projection.project(value, value);
        let horizontal = &plan.x_axis.ticks[index];
        let vertical = &plan.y_axis.ticks[index];
        assert!(horizontal.label.is_none() && vertical.label.is_none());
        for point in horizontal.segment.iter().chain(&grid[index]) {
            assert_eq!(point.x.to_bits(), x.to_bits());
        }
        for point in vertical.segment.iter().chain(&grid[index + values.len()]) {
            assert_eq!(point.y.to_bits(), y.to_bits());
        }
    }
}

#[test]
fn explicit_grid_lines_project_exact_coordinates_forward_and_reversed() {
    use crate::coordinates::{Axis as PublicAxis, AxisOptions, AxisTick, GridLines, MajorTicks};
    use crate::orchestrator::root::PreparedGridLineSource;

    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let request = crate::text::TextRequestContext::new(&theme, &text);
    let panel = PixelRect::new(40.0, 240.0, 10.0, 110.0);
    let plan = Layout::envelope(panel).plan_axes(&request).unwrap();
    let ticks = MajorTicks::exact([
        AxisTick::new(0.0, "0"),
        AxisTick::new(2.0, "2"),
        AxisTick::new(10.0, "10"),
    ]);
    for (reversed, expected) in [
        (false, [40.0_f64, 80.0, 240.0]),
        (true, [240.0, 200.0, 40.0]),
    ] {
        let axis = PublicAxis::bottom((0.0, 10.0))
            .unwrap()
            .major(ticks.clone())
            .options(AxisOptions::new().reversed(reversed));
        let grid = GridLines::major(&axis);
        let breaks = grid.validate_component().unwrap();
        let built = build_plot_grid_lines(
            &[grid],
            |_| &breaks,
            &[PreparedGridLineSource::Standalone],
            &plan,
            |_| None,
            &request,
            || unreachable!("exact ticks do not require numeric binding"),
            &FitScope::root(),
        )
        .unwrap()
        .unwrap();
        let xs: Vec<f64> = built.lines.iter().map(|seg| seg[0].x).collect();
        assert_eq!(xs, expected);
        assert!(built
            .lines
            .iter()
            .all(|seg| seg[0].y.to_bits() == 10.0_f64.to_bits()
                && seg[1].y.to_bits() == 110.0_f64.to_bits()));
    }
}
