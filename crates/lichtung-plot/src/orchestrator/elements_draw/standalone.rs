//! Train an independent scientific placement, optionally borrowing one axis.
use crate::coordinates::AxisScale;
use crate::elements::drawn::{CapturedPanelProjection, PanelAxisKind};
use crate::elements::projection::{CategoryProjectionMetadata, SelectedAxisBehavior};
use crate::elements::{AuthoredLayer, DomainUse};
use crate::layout::{AxisSide, FrozenProjectionAxis};
use crate::orchestrator::registration::PrimaryInput;
use crate::theme::ResolvedTheme;
use crate::{Error, Layer, Result};

/// Reuse the mounted identities. Detached layers get the same private
/// panel root as a direct Canvas declaration, never a new public Drawing.
pub(super) fn authored_host(
    layer: std::borrow::Cow<'_, AuthoredLayer>,
    installation: Option<&super::placement::Installation<'_>>,
) -> Result<crate::builder::PlotDescription> {
    match installation {
        Some(site) => Ok(site.host.clone()),
        None => crate::canvas::panel_host(Layer::from_authored(layer.into_owned()).into(), false),
    }
}

/// The private Drawing supplies a coordinate system, never a sheet of paper.
/// Use only the destination's component theme, even when preparation happens
/// inside a different construction context.
pub(super) fn train(
    mut host: crate::builder::PlotDescription,
    parent_theme: Option<&crate::Theme>,
    constraint: Option<crate::layout::RootRequest>,
    mut installation: Option<super::placement::Installation<'_>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<super::StandaloneOutput> {
    let mut theme = parent_theme
        .cloned()
        .unwrap_or_else(crate::Theme::publication);
    theme.surfaces.canvas_root = crate::Color::TRANSPARENT;
    theme.surfaces.plot_panel = crate::Color::TRANSPARENT;
    host.payload_mut().default_theme = Some(std::sync::Arc::new(theme));
    if let Some(req) = constraint {
        host.set_sizing_request(req);
    }
    if let Some(capture) = installation.as_mut().and_then(|site| site.capture.as_mut()) {
        return crate::orchestrator::lifecycle::place_trained_panel(&host, capture);
    }
    let scene = crate::orchestrator::render_scene_with_builds(
        crate::orchestrator::root::RootSource::Plot(&host),
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
        picks,
    )?;
    Ok(super::StandaloneOutput::Frozen(
        crate::composition::FixedSource::frozen(crate::Output::new(scene)),
    ))
}

fn validate_borrowed_side(
    layer: &AuthoredLayer,
    captured: &CapturedPanelProjection,
    borrowed: AxisSide,
) -> Result<usize> {
    let provider = &captured.projection.0;
    let (side, axis, name) = match borrowed {
        AxisSide::Bottom => (0, layer.x_axis.as_ref(), "Layer x-axis"),
        AxisSide::Left => (1, layer.y_axis.as_ref(), "Layer y-axis"),
    };
    match captured.resolve_axis(side, axis)?.behavior {
        SelectedAxisBehavior::Independent { mapping, .. } => {
            provider.precheck_scaled_mapping(mapping, name)?;
        }
        SelectedAxisBehavior::Primary | SelectedAxisBehavior::Converted { .. } => {
            provider.precheck_primary_axis(borrowed, name)?;
        }
    }
    Ok(side)
}

pub(super) fn prepare_single_axis(
    layer: std::borrow::Cow<'_, AuthoredLayer>,
    captured: &CapturedPanelProjection,
    borrowed: AxisSide,
    theme: &ResolvedTheme,
    installation: Option<super::placement::Installation<'_>>,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<super::StandaloneOutput> {
    let provider = &captured.projection.0;
    let side = validate_borrowed_side(&layer, captured, borrowed)?;
    let independent = 1 - side;

    // Prepare only domains. No rendering, tick generation, or custom mark
    // expansion is needed to obtain the Drawing's own observation window.
    let mut source = authored_host(layer, installation.as_ref())?;
    source.added_layers_mut()[0]
        .as_authored_mut()
        .expect("one authored Layer")
        .domain_use = [DomainUse::XOnly, DomainUse::YOnly][independent];
    let unit = crate::builder::PlotDescription::shared_axis_target(&[&source], independent)?;
    let axes = captured.select_axes(None, None)?;
    let declaration = source.added_layers_spec()[0]
        .as_authored()
        .expect("one authored Layer");
    if let std::borrow::Cow::Owned(copy) = super::measurements::authored(
        declaration,
        captured,
        &axes,
        Some((independent, unit.as_ref())),
    )? {
        *source.added_layers_mut()[0]
            .as_authored_mut()
            .expect("one authored Layer") = copy;
    }
    let (collector, window) =
        crate::orchestrator::scientific_overlay::collect_primary_temporal_domain(
            &source,
            independent,
            None,
            None,
            None,
            &[],
        )?;
    let temporal = collector.build(window)?;
    let mut times = [None, None];
    times[independent] = temporal.as_ref();
    let inputs =
        [source.x_axis_spec(), source.y_axis_spec()].map(|spec| PrimaryInput::new(spec, None));
    let drawing = crate::plots::drawing::prepare(&source, inputs, &[], times, [false; 2])?;
    let (range, categories) = if independent == 0 {
        (drawing.x_range, drawing.x_categories)
    } else {
        (drawing.y_range, drawing.y_categories)
    };
    let range = range.ok_or_else(|| {
        Error::Data(
            format!(
                "Layer has no trainable independent {}-axis domain",
                ["x", "y"][independent]
            )
            .into(),
        )
    })?;
    let categories = categories
        .map(CategoryProjectionMetadata::drawing)
        .transpose()?;

    let mut selected = axes;
    let local = &mut selected.axes[independent];
    local.temporal = temporal.as_ref();
    local.categories = categories.as_ref();
    local.kind = if let Some(axis) = &temporal {
        PanelAxisKind::Temporal(axis.kind)
    } else if categories.is_some() {
        PanelAxisKind::Categorical
    } else {
        PanelAxisKind::Numeric
    };
    let trained = FrozenProjectionAxis {
        range,
        scale: AxisScale::Linear,
        scaled_range: range,
        reversed: false,
        breaks: Vec::new(),
        break_map: None,
        category_count: categories.as_ref().map(|c| c.positions.len()),
    };
    // Keep the actual frozen primary mapping behind a converted axis. The
    // authored transform resolves the secondary exactly once at emission.
    let frozen = provider.frozen_axis_input(borrowed);
    let projection = match borrowed {
        AxisSide::Bottom => provider.with_frozen_axes(frozen, trained),
        AxisSide::Left => provider.with_frozen_axes(trained, frozen),
    };
    super::prepare_standalone_authored_projected_layer(
        source.added_layers_spec()[0]
            .as_authored()
            .expect("one authored Layer"),
        captured,
        &projection,
        &selected,
        theme,
        installation,
        picks,
    )
}
