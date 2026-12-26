use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    data::{DataRole, PanelData, PanelDraw, PanelRole, SourceRows},
    elements::{ElementEdit, ElementQuery, LayerSlot, Overlay, ViewTarget},
    kind,
    layout::{PanelPath, RectRef},
    plots::{HistogramInput, MatrixMark, PlotKind},
    stats::{HistogramBins, ScientificResult},
    Canvas, CategoryValues, NumericValues as N, Plot, Result, Theme,
};
use std::sync::{Arc, Mutex};

fn cell(x: &str, y: &str) -> PanelPath {
    PanelPath::root().matrix(x, y)
}

#[test]
fn original_keys_override_position_and_only_new_members_run() -> Result<()> {
    let a = N::new("A", [1., 2., 3.]);
    let b = N::new("B", [3., 1., 2.]);
    let c = N::new("C", [7., 7., 7.]);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let draw = PanelDraw::function(move |s: &PanelData| {
        assert!(s
            .x()
            .unwrap_err()
            .to_string()
            .contains("role X is not bound"));
        assert_eq!(s.category(DataRole::Hue)?.len(), 3);
        assert_eq!(s.category(DataRole::Group)?.len(), 3);
        assert_eq!(s.numeric("extra")?.get(2), Some(Some(19.)));
        assert_eq!(s.slots(), [0, 1, 2]);
        let id = s.source_rows().unwrap().get(0).unwrap();
        log.lock().unwrap().push((s.path().clone(), id));
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(1)))
    })
    .numeric("extra", N::new("mass", [9., 5., 19.]));
    let group = CategoryValues::new("group", ["g", "g", "g"])?;
    let grid = Plot::matrix_pairs(vec![a.clone(), b, c.clone()], vec![c, a])
        .corner(true)
        .hue(CategoryValues::new("arm", ["x", "x", "x"])?)
        .group(group.clone())
        .source_rows(SourceRows::new([10, 11, 12])?)
        .lower(|_: &PanelData| -> Result<Plot<kind::Scatter>> {
            panic!("equal key wins over lower")
        })?
        .diagonal(draw.clone())?
        .diagonal(draw)?
        .group(group)?;
    assert_eq!(*calls.lock().unwrap(), [(cell("A", "A"), 10)]);
    let Err(missing) = grid.clone().pair_mark("C", "C", MatrixMark::Blank) else {
        panic!("masked pair was editable")
    };
    assert!(missing.to_string().contains("no actual Matrix panel"));
    let grid = grid
        .corner(false)?
        .pair_mark("A", "A", MatrixMark::Blank)?
        .source_rows(SourceRows::new([91, 92, 93])?)?;
    assert_eq!(grid.get_panel(&cell("A", "A"))?.kind(), PlotKind::Drawing);
    assert!(grid
        .clone()
        .erase()
        .try_into_family::<kind::Matrix>()
        .is_err());
    let grid = grid
        .erase()
        .try_into_family::<kind::MappedMatrix>()?
        .clear_pair_mark("A", "A")?;
    assert_eq!(
        *calls.lock().unwrap(),
        [
            (cell("A", "A"), 10),
            (cell("C", "C"), 10),
            (cell("C", "C"), 91),
            (cell("A", "A"), 91)
        ]
    );
    assert!(grid
        .get_recipe()
        .err()
        .unwrap()
        .to_string()
        .contains("matrix.diagonal.draw"));
    let invalid =
        PanelDraw::function(|_: &PanelData| -> Result<Plot<kind::Scatter>> { panic!("bad field") })
            .numeric("bad", N::new("bad", [1.]));
    let Err(err) = grid.clone().upper(invalid) else {
        panic!("accepted an unaligned panel field")
    };
    assert!(
        err.to_string().contains("matrix.upper.draw")
            && err.to_string().contains("has 1 rows, expected 3")
    );
    let Err(err) = grid.clone().diagonal(|s: &PanelData| {
        if s.path() == &cell("A", "A") {
            return Err(lichtung_plot::Error::Data("late failure".into()));
        }
        Ok(Plot::scatter(s.value()?, s.value()?))
    }) else {
        panic!("lost diagonal callback failure")
    };
    assert!(err.to_string().contains("late failure"));
    assert_eq!(grid.get_panel(&cell("C", "C"))?.kind(), PlotKind::Histogram);
    grid.size(1400, 900).render()?;
    assert_eq!(calls.lock().unwrap().len(), 4);
    Ok(())
}

#[test]
fn natural_width_reserves_diagonal_axes_along_shared_columns() -> Result<()> {
    let plot = Plot::matrix(vec![
        N::new("Column 1", [0., 1., 2., 3., 4.]),
        N::new("Column 2", [1., 3., 2., 4., 1.]),
    ])
    .diagonal(|s: &PanelData| Ok(Plot::ecdf(s.value()?)))?;
    let frame = plot.render_for_picking()?;
    let report = frame.output().layout_report()?;
    for (x, y) in [("Column 1", "Column 2"), ("Column 2", "Column 1")] {
        let diagonal = report.rect(&RectRef::plot_area(cell(x, x)))?;
        let pair = report.rect(&RectRef::plot_area(cell(x, y)))?;
        assert!((diagonal.left() - pair.left()).abs() < 0.001);
        assert!((diagonal.width() - pair.width()).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn histogram_owns_counts_and_ids_while_pairs_share_variable_spans() -> Result<()> {
    let t = N::new("t", [0., 1., 3., 4.]);
    let v = N::new("v", [2.; 4]);
    let w = N::new("w", [1., 4., 2., 8.]);
    let diagonal = cell("v", "v");
    let target = ViewTarget::panel(diagonal.clone());
    let plot = Plot::matrix_pairs(vec![t, v.clone()], vec![v, w])
        .source_rows(SourceRows::new([10, 11, 12, 13])?)
        .diagonal(|s: &PanelData| {
            Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(1)))
        })?
        .lower(|s: &PanelData| Ok(Plot::line_path(s.x()?, s.y()?)))?
        .axis_in(
            target.clone(),
            AxisRef::X,
            AxisOptions::new().limits(0., 8.)?,
        )?
        .axis_in(
            target.clone(),
            AxisRef::Y,
            AxisOptions::new().limits(0., 5.)?,
        )?
        .theme_in(target, Theme::nature())?;
    assert_eq!(plot.get_theme_in(&diagonal)?, Some(&Theme::nature()));
    assert!(plot
        .stat_result_in(&diagonal)
        .unwrap_err()
        .to_string()
        .contains("no native density result"));
    let run = plot.render_with_results()?;
    assert_eq!(run.results().len(), 1);
    assert_eq!(run.results()[0].panel(), &diagonal);
    let ScientificResult::Histogram(histogram) = run.results()[0].value() else {
        panic!("wrong diagonal statistic")
    };
    assert_eq!(
        histogram.geometry().get_bins().bin_height().get(0),
        Some(Some(4.))
    );
    let frame = plot.render_for_picking()?;
    let bin = frame.project_in(&diagonal, (2., 3.))?.unwrap();
    let lower = frame.project_in(&cell("t", "w"), (0., 1.))?.unwrap();
    let left = frame.project_in(&cell("t", "v"), (0., 2.))?.unwrap();
    let right = frame.project_in(&cell("v", "w"), (2., 1.))?.unwrap();
    assert!((lower.0 - left.0).abs() < 0.001);
    assert!((lower.1 - right.1).abs() < 0.001);
    assert!((right.0 - bin.0).abs() < 0.001);
    let report = frame.output().layout_report()?;
    let rect = report.rect(&RectRef::plot_area(&diagonal))?;
    assert!((bin.0 - rect.left() - rect.width() / 4.).abs() < 0.001);
    assert!((bin.1 - rect.top() - rect.height() * 0.4).abs() < 0.001);
    assert!(frame
        .hit_test(bin)?
        .iter()
        .any(|hit| hit.panel() == &diagonal
            && hit
                .source_rows()
                .is_some_and(|ids| ids.as_slice() == [10, 11, 12, 13])));
    Ok(())
}

// The recipe depends on the parent rows. The independent plot owns two
// rows of its own, including the one hidden through the mount.
fn rebind_with_hidden_row(plot: Plot<kind::MappedMatrix>) -> Result<Plot<kind::MappedMatrix>> {
    let fixed = cell("b", "b");
    let old = plot.element_ref(
        ElementQuery::root()
            .panel(cell("a", "a"))
            .slot(LayerSlot::Primary),
    )?;
    let kept = plot.element_ref(
        ElementQuery::root()
            .panel(fixed.clone())
            .slot(LayerSlot::Primary),
    )?;
    let plot = plot
        .edit_elements([kept.row_id(usize::MAX)], [ElementEdit::visible(false)])?
        .source_rows(SourceRows::new([51, 52, 53])?)?
        .hue(CategoryValues::new("h", ["p", "p", "q"])?)?
        .group(CategoryValues::new("g", ["a", "b", "b"])?)?;
    plot.element_info(&kept)?;
    assert!(plot
        .panel_draw(&cell("a", "a"))?
        .unwrap()
        .get_recipe()
        .is_some());
    let original = plot.panel_draw(&fixed)?.unwrap().get_plot().unwrap();
    let edited = plot.get_panel(&fixed)?;
    for (snapshot, visible) in [(original, true), (&edited, false)] {
        let frame = snapshot.render_for_picking()?;
        let point = frame.project((1., 9.))?.unwrap();
        assert_eq!(
            frame
                .hit_test(point)?
                .iter()
                .any(|hit| hit.source_rows().is_some()),
            visible
        );
    }
    assert!(plot.element_info(&old).is_err());
    assert_eq!(
        plot.get_panel(&cell("a", "a"))?
            .data(DataRole::Y)?
            .numeric()?
            .get(0),
        Some(Some(2.))
    );
    Ok(plot)
}

#[test]
fn explicit_pair_recipe_and_blank_overlay_have_distinct_canvas_occurrences() -> Result<()> {
    let a = N::new("a", [2., 2., 2.]);
    let b = N::new("b", [4., 7., 1.]);
    let recipe = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    let draw = PanelDraw::recipe(&recipe)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let independent = Plot::scatter(N::new("u", [1., 6.]), N::new("z", [9., 12.]))
        .source_rows(SourceRows::new([usize::MAX, 99])?);
    let blank = cell("b", "a");
    let plot = Plot::matrix(vec![a, b])
        .off_diagonal(draw)?
        .diagonal(MatrixMark::Pair)?
        .pair_mark("b", "b", &independent)?
        .upper(MatrixMark::Blank)?
        .overlay_with(
            Plot::scatter(N::new("ref", [5.]), N::new("r", [2.]))
                .source_rows(SourceRows::new([93])?),
            Overlay::target(ViewTarget::panel(blank.clone())),
        )?;
    assert!(plot.panel_draw(&blank)?.is_none());
    let plot = rebind_with_hidden_row(plot)?;
    let page = Canvas::grid(1, 2)?
        .size(1800, 960)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let frame = page.render_for_picking()?;
    for col in 0..2 {
        let fixed = PanelPath::root().panel(0, col).matrix("b", "b");
        assert!(!frame.elements().iter().any(|mark| mark.panel() == &fixed
            && mark
                .source_rows()
                .is_some_and(|ids| ids.as_slice().contains(&usize::MAX))));
        let parent = PanelPath::root().panel(0, col);
        for (path, pos, id, slot) in [
            (
                parent.clone().matrix("b", "a"),
                (5., 2.),
                93,
                LayerSlot::Added(0),
            ),
            (
                parent.clone().matrix("b", "b"),
                (6., 12.),
                99,
                LayerSlot::Primary,
            ),
            (parent.matrix("a", "b"), (2., 7.), 52, LayerSlot::Primary),
        ] {
            let point = frame.project_in(&path, pos)?.unwrap();
            assert!(frame.hit_test(point)?.iter().any(|hit| hit.panel() == &path
                && hit.layer_slot() == Some(slot)
                && hit.source_rows().is_some_and(|ids| ids.as_slice() == [id])));
            page.element_ref(ElementQuery::root().panel(path).slot(slot))?;
        }
    }
    Ok(())
}

#[test]
fn retained_density_and_real_child_axes_coexist() -> Result<()> {
    use lichtung_plot::TextTarget;
    let x = N::new("x", [1., 3., 7., 9.]);
    let y = N::new("y", [2.; 4]);
    let path = cell("y", "y");
    let plot = Plot::matrix(vec![x, y])
        .pair_mark("y", "y", |s: &PanelData| {
            Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(1)))
        })?
        .upper(MatrixMark::Blank)?
        .axis_in(
            ViewTarget::panel(path.clone()),
            AxisRef::X,
            AxisOptions::new().label("bin center"),
        )?;
    let run = plot.render_with_results()?;
    let output = run.output();
    let variable = output
        .text_metrics_in(&path, TextTarget::MatrixVariableTitle(AxisRef::X))?
        .visible_bounds()
        .unwrap();
    let axis = output
        .text_metrics_in(&path, TextTarget::axis_title(AxisRef::X))?
        .visible_bounds()
        .unwrap();
    assert!(
        variable.top() + variable.height() <= axis.top()
            || axis.top() + axis.height() <= variable.top()
    );
    assert_eq!(run.results().len(), 2);
    assert!(run
        .results()
        .iter()
        .any(|e| e.panel() == &path && matches!(e.value(), ScientificResult::Histogram(_))));
    assert!(
        run.results()
            .iter()
            .any(|e| e.panel() == &cell("x", "x")
                && matches!(e.value(), ScientificResult::Density(_)))
    );
    Ok(())
}
