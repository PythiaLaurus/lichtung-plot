//! Axis-free standalone Table roots participate in the same operation as
//! scientific plots, without registering a synthetic scientific occurrence.

use crate::builder::PlotDescription;
use crate::canvas::table::{TableLayout, TableSource};
use crate::layout::fit::PlanError;
use crate::layout::kernel::{root_dimension, FeedbackRound, PreparedStage};
use crate::layout::{ComponentAddress, PixelRect, PreparedTextRequirement, RootRequest, RootSize};
use crate::text::{TextRequestContext, TextService};
use crate::theme::ResolvedTheme;
use crate::Result;

use super::plan::{MeasuredOwnedPlan, MeasuredRootContent};
use super::root::{CompositionIntrinsics, PreparedComposition, Root, RootLayoutCaches, RootSource};

pub(super) fn prepare<'src>(
    plot: &'src PlotDescription,
    theme: ResolvedTheme,
    stage: &mut PreparedStage<'_>,
) -> Result<Root<'src>> {
    let owner = ComponentAddress::root();
    let source = TableSource::prepare(
        plot,
        theme,
        &owner,
        crate::layout::PanelPath::root(),
        crate::canvas::table::Mount::Root,
        &stage.operation(),
    )?;
    let text = TextService::default();
    let mut requirements = Vec::new();
    source.census(&mut requirements, stage)?;
    PreparedTextRequirement::append_preference_metrics(
        &mut requirements,
        &TextRequestContext::new(&source.theme, &text),
        &owner,
        stage,
    )?;
    let census =
        text.prepare_font_environment_from_requirements(requirements, stage, "table text census")?;
    let layout = TableLayout::prepare(&source, &text, None)?;
    let operation = stage.operation();
    Ok(Root {
        source: RootSource::Plot(plot),
        identity: operation.root_identity(),
        operation,
        next_candidate: std::cell::Cell::new(0),
        root_appearance: source.theme.clone(),
        floating_guides: crate::canvas::guide_panel::FloatingGuides::default(),
        plots: Vec::new(),
        scientific_results: std::sync::Arc::default(),
        root_text: layout.titles,
        composition: PreparedComposition::Table(Box::new(layout)),
        composition_intrinsics: CompositionIntrinsics::Single,
        census,
        text,
        plot_intrinsics: Vec::new(),
        insets: super::insets::PreparedInsets::default(),
        nested_canvases: Vec::new(),
        canvas_children: Vec::new(),
        caches: std::cell::RefCell::new(RootLayoutCaches::new(
            crate::decorations::plan::children::ChildPlans::facets(),
        )),
    })
}

pub(super) fn measure(
    root: &Root<'_>,
    table: &TableLayout,
    assigned: RootRequest,
    round: &mut FeedbackRound,
) -> Result<MeasuredOwnedPlan> {
    let size = if let Some(size) = assigned.exact_size() {
        size
    } else {
        let width = assigned.select_width(
            root.root_appearance
                .root_outer_width(table.preferred_width)?,
        )?;
        let height = match assigned.exact_height() {
            Some(height) => height,
            None => f64::from(root_dimension(table.height(width, &root.text)?)?),
        };
        RootSize::new(width, height)
    };
    let (width, height) = size.layout_dimensions()?;
    let plan = table
        .measure(
            PixelRect::new(0., width, 0., height),
            height,
            &root.text,
            round,
            None,
        )
        .map_err(PlanError::into_error)?
        .expect("standalone table has no projection dependency");
    Ok(MeasuredOwnedPlan {
        measurement: root.assignment_factory().assign(size),
        size,
        frame: plan.frame.clone(),
        root_paint: root.root_appearance.surfaces.canvas_root,
        content: MeasuredRootContent::Table(plan),
        inset_levels: Vec::new(),
        inset_roots: super::insets::InsetRootIndex::default(),
    })
}
