use super::*;
use crate::coordinates::GridLines;
use crate::layout::PixelRect;
use crate::orchestrator::root::PreparedGridLineSource;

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

fn run_grid(
    plan: &AxisSystemPlan,
    req: &crate::text::TextRequestContext<'_, '_>,
    decls: &[GridLines],
) -> Option<Vec<[Point2D; 2]>> {
    let resolved: Vec<_> = (0..decls.len())
        .map(|index| (index, PreparedGridLineSource::Standalone))
        .collect();
    build_plot_grid_lines(
        decls,
        |_| None,
        &resolved,
        plan,
        |_| None,
        req,
        || unreachable!("exact ticks need no binding"),
        &FitScope::root(),
    )
    .unwrap()
    .map(|g| g.lines)
}

#[test]
fn grid_lines_exact_projection_and_no_grid() {
    use crate::coordinates::{Axis as PublicAxis, AxisOptions, AxisTick, MajorTicks};
    let text = crate::text::TextService::default();
    let theme = crate::Theme::publication().resolve().unwrap();
    let req = crate::text::TextRequestContext::new(&theme, &text);
    let envelope = Layout::envelope(PixelRect::new(40., 240., 10., 110.));
    let mut plan = envelope.plan_axes(&req).unwrap();
    let ticks = MajorTicks::exact([
        AxisTick::new(0., "0"),
        AxisTick::new(2., "2"),
        AxisTick::new(10., "10"),
    ]);
    for (rev, want) in [(false, [40., 80., 240.]), (true, [240., 200., 40.])] {
        let ax = PublicAxis::bottom((0., 10.)).unwrap().major(ticks.clone());
        let ax = ax.options(AxisOptions::new().reversed(rev));
        let grid = GridLines::major(&ax);
        assert!(!grid.is_minor() && grid.get_axis() == &ax);
        let lines = run_grid(&plan, &req, &[grid]).unwrap();
        assert!(lines.iter().map(|s| s[0].x).eq(want));
        assert!(
            lines
                .iter()
                .all(|s| s[0].y.to_bits() == 10_f64.to_bits()
                    && s[1].y.to_bits() == 110_f64.to_bits())
        );
    }
    plan.standard.axes.grid = None;
    let ax = PublicAxis::bottom((0., 10.)).unwrap().major(ticks);
    assert!(run_grid(&plan, &req, &[GridLines::major(&ax)]).is_none());
}

#[test]
fn standalone_grid_lines_share_science_and_isolate_variants() {
    use crate::coordinates::{
        Axis as PublicAxis, AxisOptions, AxisScale, AxisTick, MajorTicks, MinorTicks,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let n = Arc::new(AtomicUsize::new(0));
    let c = n.clone();
    let scale = AxisScale::function(
        move |x| {
            c.fetch_add(1, Relaxed);
            Ok(x * x)
        },
        |s| Ok(s.sqrt()),
    );
    let fmt = crate::NumericFormat::default().set_function(|_| panic!("grid formatter called"));
    let minor = |values: &[f64]| MinorTicks::positions(values.iter().copied()).unwrap();
    let options = AxisOptions::new()
        .scale(scale.clone())
        .minor_ticks(minor(&[2., 5.]).format(Some(fmt)));
    let ticks = [
        AxisTick::new(1., "A"),
        AxisTick::new(3.125, "B"),
        AxisTick::new(7., "C"),
    ];
    let src = PublicAxis::bottom((1., 7.))
        .unwrap()
        .major(MajorTicks::exact(ticks));
    let src = src.options(options);
    let text = crate::text::TextService::default();
    let theme = crate::Theme::publication().resolve().unwrap();
    let req = crate::text::TextRequestContext::new(&theme, &text);
    let envelope = Layout::envelope(PixelRect::new(40., 240., 10., 110.));
    let plan = envelope.plan_axes(&req).unwrap();
    let xs = |decls: &[GridLines]| -> Vec<f64> {
        let lines = run_grid(&plan, &req, decls).unwrap();
        lines.into_iter().map(|s| s[0].x).collect()
    };
    let once = xs(&[GridLines::major(&src), GridLines::minor(&src)]);
    let first = n.swap(0, Relaxed);
    assert!(first > 0);
    let four: Vec<_> = (0..4)
        .flat_map(|_| [GridLines::major(&src), GridLines::minor(&src)])
        .collect();
    let rep = xs(&four);
    assert_eq!(rep.len(), once.len() * 4);
    assert!(rep.chunks_exact(once.len()).all(|c| c == once.as_slice()));
    assert_eq!(n.load(Relaxed), first);
    let alt = src
        .clone()
        .options(AxisOptions::new().scale(scale).minor_ticks(minor(&[4.])));
    let mixed = xs(&[GridLines::minor(&src), GridLines::minor(&alt)]);
    assert!(mixed.len() == 3 && mixed[0] < mixed[2] && mixed[2] < mixed[1]);
}
