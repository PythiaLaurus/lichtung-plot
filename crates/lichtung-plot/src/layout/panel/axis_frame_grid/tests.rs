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

#[test]
fn tick_directions_orient_major_and_minor_segments_keep_labels_outside_and_update_outward_space() {
    use crate::theme::TickDirection;

    let panel = PixelRect::new(60., 360., 40., 240.);
    let make_theme = |x_maj, x_min, y_maj, y_min| {
        let base = crate::Theme::publication();
        let ticks = base
            .axes()
            .get_ticks()
            .unwrap()
            .clone()
            .length(6)
            .unwrap()
            .x_major_direction(x_maj)
            .unwrap()
            .x_minor_direction(x_min)
            .unwrap()
            .y_major_direction(y_maj)
            .unwrap()
            .y_minor_direction(y_min)
            .unwrap();
        base.customize()
            .axes(base.axes().clone().ticks(Some(ticks)).unwrap())
            .build()
            .unwrap()
            .resolve()
            .unwrap()
    };
    let make_layout = |reversed: bool| {
        let mut l = layout(
            panel,
            [1.0, 2.0].map(|v| DisplayTick::new(v, "100")).into(),
            [1.0, 2.0].map(|v| DisplayTick::new(v, "100")).into(),
            TickSource::EXACT,
        );
        l.x_axis.minor_ticks = vec![AxisTick::new(1.5, "1")];
        l.y_axis.minor_ticks = vec![AxisTick::new(1.5, "1")];
        l.projection = Projection::new((0.0, 3.0), (0.0, 3.0), panel.as_tuple())
            .with_axis_transforms(
                crate::coordinates::AxisScale::Linear,
                crate::coordinates::AxisScale::Linear,
                reversed,
                reversed,
                vec![],
                vec![],
                crate::coordinates::Aspect::Auto,
            )
            .unwrap();
        l
    };

    let text = crate::text::TextService::default();
    let t_out = make_theme(
        TickDirection::Outward,
        TickDirection::Outward,
        TickDirection::Outward,
        TickDirection::Outward,
    );
    let t_in = make_theme(
        TickDirection::Inward,
        TickDirection::Inward,
        TickDirection::Inward,
        TickDirection::Inward,
    );
    let t_both = make_theme(
        TickDirection::Both,
        TickDirection::Both,
        TickDirection::Both,
        TickDirection::Both,
    );
    // Independent X vs Y and major vs minor directions.
    let t_indep = make_theme(
        TickDirection::Inward,
        TickDirection::Outward,
        TickDirection::Outward,
        TickDirection::Inward,
    );

    let plan_for = |theme: &crate::theme::ResolvedTheme, rev| {
        let req = crate::text::TextRequestContext::new(theme, &text);
        make_layout(rev).plan_axes(&req).unwrap()
    };

    let p_out = plan_for(&t_out, false);
    let p_in = plan_for(&t_in, false);
    let p_both = plan_for(&t_both, false);
    let p_indep = plan_for(&t_indep, false);
    let p_in_rev = plan_for(&t_in, true);

    // Reserved outward space shrinks for Both and shrinks further for Inward.
    assert!(p_in.requirements.bottom < p_both.requirements.bottom);
    assert!(p_both.requirements.bottom < p_out.requirements.bottom);
    assert!(p_in.requirements.left < p_both.requirements.left);
    assert!(p_both.requirements.left < p_out.requirements.left);
    // Independent X (Inward major + Outward minor) vs Y (Outward major + Inward minor):
    // X bottom reserve is between pure Inward and Outward, while Y left matches full Outward.
    assert!(p_indep.requirements.bottom > p_in.requirements.bottom);
    assert!(p_indep.requirements.bottom < p_out.requirements.bottom);
    assert!((p_indep.requirements.left - p_out.requirements.left).abs() < 0.01);

    // Check segment geometry and even split for Both (major length 6, minor length 3.6).
    for (plan, expect_inward, expect_outward) in [
        (&p_out, false, true),
        (&p_in, true, false),
        (&p_both, true, true),
        (&p_in_rev, true, false),
    ] {
        let x_seg = plan.x_axis.ticks[0].segment;
        let y_seg = plan.y_axis.ticks[0].segment;
        assert!(((x_seg[0].y - x_seg[1].y).abs() - 6.0).abs() < 0.01);
        assert!(((y_seg[0].x - y_seg[1].x).abs() - 6.0).abs() < 0.01);
        assert_eq!(x_seg[0].y.max(x_seg[1].y) > panel.y0, expect_inward);
        assert_eq!(x_seg[0].y.min(x_seg[1].y) < panel.y0, expect_outward);
        assert_eq!(y_seg[0].x.max(y_seg[1].x) > panel.x0, expect_inward);
        assert_eq!(y_seg[0].x.min(y_seg[1].x) < panel.x0, expect_outward);
        let x_lbl = plan.x_axis.ticks[0].label.as_ref().unwrap().1.position.y;
        let y_lbl = plan.y_axis.ticks[0].label.as_ref().unwrap().1.position.x;
        assert!(x_lbl < panel.y0 && y_lbl < panel.x0);
    }

    // Both splits major (6 -> 3/3) and minor (3.6 -> 1.8/1.8) evenly across the spine.
    let bx = p_both.x_axis.ticks[0].segment;
    assert!(((bx[0].y - panel.y0) - 3.0).abs() < 0.01);
    assert!(((panel.y0 - bx[1].y) - 3.0).abs() < 0.01);
    let bmx = p_both.x_axis.minor_ticks[0].1;
    assert!(((bmx[0].y - panel.y0) - 1.8).abs() < 0.01);
    assert!(((panel.y0 - bmx[1].y) - 1.8).abs() < 0.01);

    // Independent X major=Inward / X minor=Outward / Y major=Outward / Y minor=Inward.
    let ix = p_indep.x_axis.ticks[0].segment;
    let imx = p_indep.x_axis.minor_ticks[0].1;
    let iy = p_indep.y_axis.ticks[0].segment;
    let imy = p_indep.y_axis.minor_ticks[0].1;
    assert!(ix[0].y > panel.y0 && ix[1].y > panel.y0);
    assert!(imx[0].y <= panel.y0 && imx[1].y < panel.y0);
    assert!(iy[0].x < panel.x0 && iy[1].x < panel.x0);
    assert!(imy[0].x > panel.x0 && imy[1].x >= panel.x0);
    // Inward minor label moves closer to the spine than outward minor label while staying outside.
    let in_minor_lbl_x = p_indep.y_axis.minor_ticks[0]
        .2
        .as_ref()
        .unwrap()
        .1
        .position
        .x;
    let out_minor_lbl_x = p_out.y_axis.minor_ticks[0].2.as_ref().unwrap().1.position.x;
    assert!(in_minor_lbl_x < panel.x0 && in_minor_lbl_x > out_minor_lbl_x);
}
