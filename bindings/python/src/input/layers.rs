//! Independently bound append-only point layers, never reusable Python owners.

use lichtung_plot::{self as core, kind};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyBool;

use super::array::Role;
use super::columns::{self, Scalar};
use super::families;
use super::{binding::Source, Config, InputRoots, Prepared};
use crate::values::{text_intent, PyColor, PyTextLayout, TextIntent};

type Input<'a, 'py> = &'a Bound<'py, PyAny>;

enum PointRoute<'a, 'py> {
    Local,
    Target(core::elements::ViewTarget),
    Split(Input<'a, 'py>),
    SplitGrid(Input<'a, 'py>, Input<'a, 'py>),
}

fn point_route<'a, 'py, F>(
    facet: Input<'a, 'py>,
    target: Input<'a, 'py>,
    split: Input<'a, 'py>,
    split_row: Input<'a, 'py>,
    split_column: Input<'a, 'py>,
    resolve_selection: F,
) -> PyResult<PointRoute<'a, 'py>>
where
    F: FnOnce(&core::layout::PanelSelection) -> PyResult<core::elements::ViewTarget>,
{
    let facet = (!facet.is_none()).then_some(facet);
    let target = (!target.is_none()).then_some(target);
    let split = (!split.is_none()).then_some(split);
    let row = (!split_row.is_none()).then_some(split_row);
    let column = (!split_column.is_none()).then_some(split_column);
    if split.is_some() && (row.is_some() || column.is_some()) {
        return Err(PyTypeError::new_err(
            "point layer accepts either split or split_row and split_column, not both",
        ));
    }
    if row.is_some() != column.is_some() {
        return Err(PyTypeError::new_err(
            "point layer split_row and split_column must be supplied together",
        ));
    }
    let has_target = facet.is_some() || target.is_some();
    let has_split = split.is_some() || row.is_some() || column.is_some();
    if has_target && has_split {
        return Err(PyTypeError::new_err(
            "point layer accepts at most one of facet/target, split, or split_row and split_column",
        ));
    }
    if let Some(target) = crate::values::object_model::extract_view_target_with_selection(
        facet,
        target,
        resolve_selection,
    )? {
        return Ok(PointRoute::Target(target));
    }
    if let Some(split) = split {
        return Ok(PointRoute::Split(split));
    }
    if let (Some(row), Some(column)) = (row, column) {
        return Ok(PointRoute::SplitGrid(row, column));
    }
    Ok(PointRoute::Local)
}

#[derive(Clone, Copy)]
struct PointRouteRoles {
    split: &'static str,
    split_row: &'static str,
    split_column: &'static str,
}

const LINE_ROUTES: PointRouteRoles = PointRouteRoles {
    split: "point layer split",
    split_row: "point layer split row",
    split_column: "point layer split column",
};

const BAR_ROUTES: PointRouteRoles = PointRouteRoles {
    split: "bar point layer split",
    split_row: "bar point layer split row",
    split_column: "bar point layer split column",
};

trait RoutePointLayer: Sized {
    fn route_target(self, target: core::elements::ViewTarget) -> Self;
    fn route_split(self, split: core::layout::FacetBinding) -> Self;
}

impl RoutePointLayer for core::elements::PointLayer {
    fn route_target(self, target: core::elements::ViewTarget) -> Self {
        self.target(target)
    }

    fn route_split(self, split: core::layout::FacetBinding) -> Self {
        self.split(split)
    }
}

impl RoutePointLayer for core::elements::BarPointLayer {
    fn route_target(self, target: core::elements::ViewTarget) -> Self {
        self.target(target)
    }

    fn route_split(self, split: core::layout::FacetBinding) -> Self {
        self.split(split)
    }
}

fn apply_point_route<'py, L: RoutePointLayer>(
    layer: L,
    route: PointRoute<'_, 'py>,
    source: Option<&Source<'py>>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    roles: PointRouteRoles,
) -> PyResult<L> {
    match route {
        PointRoute::Local => Ok(layer),
        PointRoute::Target(target) => Ok(layer.route_target(target)),
        PointRoute::Split(value) => {
            let keys = columns::point_split_keys(source, value, roles.split, roots, aliases)?;
            Ok(layer.route_split(core::layout::FacetBinding::Wrap(keys)))
        }
        PointRoute::SplitGrid(row, column) => {
            let row = columns::point_split_keys(source, row, roles.split_row, roots, aliases)?;
            let column =
                columns::point_split_keys(source, column, roles.split_column, roots, aliases)?;
            Ok(layer.route_split(core::layout::FacetBinding::Grid { row, column }))
        }
    }
}

pub(crate) struct LinePointLayerArgs<'a, 'py> {
    pub(crate) data: Option<Input<'a, 'py>>,
    pub(crate) x: Input<'a, 'py>,
    pub(crate) y: Input<'a, 'py>,
    pub(crate) labels: Input<'a, 'py>,
    pub(crate) labels_at: Input<'a, 'py>,
    pub(crate) label_options: Option<core::elements::PointLabels>,
    pub(crate) color: Input<'a, 'py>,
    pub(crate) radius: Input<'a, 'py>,
    pub(crate) alpha: Input<'a, 'py>,
    pub(crate) legend_label: Input<'a, 'py>,
    pub(crate) legend_label_style: Input<'a, 'py>,
    pub(crate) legend_label_layout: Input<'a, 'py>,
    pub(crate) label_text_layout: Input<'a, 'py>,
    pub(crate) unset: Input<'a, 'py>,
    pub(crate) facet: Input<'a, 'py>,
    pub(crate) target: Input<'a, 'py>,
    pub(crate) split: Input<'a, 'py>,
    pub(crate) split_row: Input<'a, 'py>,
    pub(crate) split_column: Input<'a, 'py>,
}

#[derive(Clone, Copy)]
pub(crate) struct BarPointLayerArgs<'a, 'py> {
    pub(crate) data: Option<Input<'a, 'py>>,
    pub(crate) category: Input<'a, 'py>,
    pub(crate) value: Input<'a, 'py>,
    pub(crate) series: Input<'a, 'py>,
    pub(crate) color: Input<'a, 'py>,
    pub(crate) radius: Input<'a, 'py>,
    pub(crate) facet: Input<'a, 'py>,
    pub(crate) target: Input<'a, 'py>,
    pub(crate) split: Input<'a, 'py>,
    pub(crate) split_row: Input<'a, 'py>,
    pub(crate) split_column: Input<'a, 'py>,
}

pub(crate) fn line_point_layer<'py>(
    py: Python<'py>,
    config: &Config<kind::Line>,
    roots: &InputRoots,
    args: LinePointLayerArgs<'_, 'py>,
) -> PyResult<Prepared<kind::Line>> {
    append_line(py, config, roots, args)
}

pub(crate) fn bar_point_layer<'py>(
    py: Python<'py>,
    config: &Config<kind::Bar>,
    roots: &InputRoots,
    args: BarPointLayerArgs<'_, 'py>,
) -> PyResult<Prepared<kind::Bar>> {
    append_bar(
        py,
        config,
        roots,
        args,
        core::Plot::<kind::Bar>::point_layer,
    )
}

pub(crate) fn horizontal_bar_point_layer<'py>(
    py: Python<'py>,
    config: &Config<kind::HorizontalBar>,
    roots: &InputRoots,
    args: BarPointLayerArgs<'_, 'py>,
) -> PyResult<Prepared<kind::HorizontalBar>> {
    append_bar(
        py,
        config,
        roots,
        args,
        core::Plot::<kind::HorizontalBar>::point_layer,
    )
}

/// These are instructions for one new layer, not owner defaults or retained args.
struct LineOptions {
    color: Option<core::Color>,
    radius: Option<u32>,
    alpha: Option<f64>,
    legend: Option<TextIntent>,
    label_layout: Option<core::text::TextLayout>,
}

impl LineOptions {
    fn prepare(args: &LinePointLayerArgs<'_, '_>) -> PyResult<Self> {
        if args.legend_label.is_none()
            && (!args.legend_label_style.is(args.unset) || !args.legend_label_layout.is(args.unset))
        {
            return Err(PyTypeError::new_err(
                "legend_label_style and legend_label_layout require legend_label",
            ));
        }
        Ok(Self {
            color: (!args.color.is_none())
                .then(|| {
                    args.color
                        .extract::<PyRef<'_, PyColor>>()
                        .map(|color| color.native)
                })
                .transpose()?,
            radius: (!args.radius.is_none())
                .then(|| radius(args.radius))
                .transpose()?,
            alpha: (!args.alpha.is_none())
                .then(|| super::alpha_number(args.alpha))
                .transpose()?,
            legend: (!args.legend_label.is_none())
                .then(|| {
                    text_intent(
                        args.legend_label,
                        args.legend_label_style,
                        args.legend_label_layout,
                        args.unset,
                    )
                })
                .transpose()?,
            label_layout: (!args.label_text_layout.is_none())
                .then(|| {
                    args.label_text_layout
                        .extract::<PyRef<'_, PyTextLayout>>()
                        .map(|layout| layout.native.clone())
                })
                .transpose()?,
        })
    }

    fn apply(self, mut layer: core::elements::PointLayer) -> PyResult<core::elements::PointLayer> {
        if let Some(color) = self.color {
            layer = layer.color(color);
        }
        if let Some(radius) = self.radius {
            layer = layer.radius(radius).map_err(crate::native_error)?;
        }
        if let Some(alpha) = self.alpha {
            layer = layer.alpha(alpha).map_err(crate::native_error)?;
        }
        if let Some(legend) = self.legend {
            layer = layer.legend_label(legend.native);
            if legend.clear_style {
                layer = layer.clear_legend_label_style();
            }
            if legend.clear_layout {
                layer = layer.clear_legend_label_layout();
            }
        }
        if let Some(layout) = self.label_layout {
            layer = layer.label_text_layout(layout);
        }
        Ok(layer)
    }
}

fn integer(value: &Bound<'_, PyAny>, name: &str) -> PyResult<()> {
    if value.is_instance_of::<PyBool>() || super::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(format!(
            "{name} requires an integer, not bool"
        )));
    }
    Ok(())
}

fn radius(value: &Bound<'_, PyAny>) -> PyResult<u32> {
    integer(value, "radius")?;
    value.extract()
}

#[allow(
    clippy::too_many_lines,
    reason = "complete independent line point-layer binding and route validation"
)]
fn append_line<'py>(
    py: Python<'py>,
    config: &Config<kind::Line>,
    roots: &InputRoots,
    args: LinePointLayerArgs<'_, 'py>,
) -> PyResult<Prepared<kind::Line>> {
    families::required(&[("x", args.x), ("y", args.y)])?;
    // All incomplete forms and literal instructions precede source discovery.
    let options = LineOptions::prepare(&args)?;
    let route = point_route(
        args.facet,
        args.target,
        args.split,
        args.split_row,
        args.split_column,
        |selection| {
            config
                .native
                .select_panels(selection)
                .map_err(crate::native_error)
        },
    )?;
    let (source, mut local_roots) = families::context(args.data)?;
    let polars = columns::polars_route(
        source.as_ref(),
        &[
            args.x,
            args.y,
            args.labels,
            args.labels_at,
            args.split,
            args.split_row,
            args.split_column,
        ],
    )?;
    let mut aliases = Vec::new();
    let x = Scalar::prepare(
        source.as_ref(),
        args.x,
        Role::Numeric,
        "point layer x",
        &mut local_roots,
        &mut aliases,
    )?;
    let y = Scalar::prepare(
        source.as_ref(),
        args.y,
        Role::Numeric,
        "point layer y",
        &mut local_roots,
        &mut aliases,
    )?;
    let x = x.numeric_on_route("point layer x", 1, polars)?;
    let y = y.numeric_on_route("point layer y", 1, polars)?;
    let len = x.len();
    let mut column = |input: Input<'_, 'py>, role: &'static str| {
        Scalar::prepare(
            source.as_ref(),
            input,
            Role::Category,
            role,
            &mut local_roots,
            &mut aliases,
        )?
        .category_on_route(role, 1, polars)
    };
    let mut layer: core::elements::PointLayer = if polars {
        let mut layer = pl::elements::PointLayerAdapter::new(x, y).map_err(super::pl_error)?;
        if !args.labels.is_none() {
            layer = layer
                .labels(column(args.labels, "point layer labels")?)
                .map_err(super::pl_error)?;
        }
        layer.into()
    } else {
        let mut layer = nd::elements::PointLayerAdapter::new(x, y).map_err(super::nd_error)?;
        if !args.labels.is_none() {
            layer = layer
                .labels(column(args.labels, "point layer labels")?)
                .map_err(super::nd_error)?;
        }
        layer.into()
    };
    if let Some(label_options) = args.label_options {
        let labels = super::labels::capture(
            args.labels_at,
            &label_options,
            || Ok((len, None)),
            || column(args.labels_at, "labels_at"),
        )?;
        layer = layer
            .labels_at(labels, label_options)
            .map_err(crate::native_error)?;
    }
    let layer = options.apply(layer)?;
    let layer = apply_point_route(
        layer,
        route,
        source.as_ref(),
        &mut local_roots,
        &mut aliases,
        LINE_ROUTES,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    layer
        .validate_route(&config.native)
        .map_err(crate::native_error)?;
    // Auxiliary field names need no future owner lookup or axis-label aliases.
    // Their source, key registry and all imported buffers end before commit.
    Ok(Prepared {
        config: config
            .clone()
            .map_native(|native| native.point_layer(layer)),
        roots: roots.clone_ref(py),
    })
}

#[allow(
    clippy::too_many_lines,
    reason = "complete independent bar point-layer binding and route validation"
)]
fn append_bar<'py, K: kind::Marker>(
    py: Python<'py>,
    config: &Config<K>,
    roots: &InputRoots,
    args: BarPointLayerArgs<'_, 'py>,
    append: fn(core::Plot<K>, core::elements::BarPointLayer) -> core::Plot<K>,
) -> PyResult<Prepared<K>> {
    families::required(&[("category", args.category), ("value", args.value)])?;
    let color = (!args.color.is_none())
        .then(|| {
            args.color
                .extract::<PyRef<'_, PyColor>>()
                .map(|color| color.native)
        })
        .transpose()?;
    let radius = (!args.radius.is_none())
        .then(|| radius(args.radius))
        .transpose()?;
    let route = point_route(
        args.facet,
        args.target,
        args.split,
        args.split_row,
        args.split_column,
        |selection| {
            config
                .native
                .select_panels(selection)
                .map_err(crate::native_error)
        },
    )?;
    let (source, mut local_roots) = families::context(args.data)?;
    let polars = columns::polars_route(
        source.as_ref(),
        &[
            args.category,
            args.value,
            args.series,
            args.split,
            args.split_row,
            args.split_column,
        ],
    )?;
    let mut aliases = Vec::new();
    let category = Scalar::prepare(
        source.as_ref(),
        args.category,
        Role::Category,
        "bar point layer category",
        &mut local_roots,
        &mut aliases,
    )?;
    let value = Scalar::prepare(
        source.as_ref(),
        args.value,
        Role::Numeric,
        "bar point layer value",
        &mut local_roots,
        &mut aliases,
    )?;
    let layer: core::elements::BarPointLayer = if polars {
        let category = category.category_on_route("bar point layer category", 1, true)?;
        let value = value.numeric_on_route("bar point layer value", 1, true)?;
        let mut layer =
            pl::elements::BarPointLayerAdapter::new(category, value).map_err(super::pl_error)?;
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius).map_err(super::pl_error)?;
        }
        if !args.series.is_none() {
            let series = Scalar::prepare(
                source.as_ref(),
                args.series,
                Role::Category,
                "bar point layer series",
                &mut local_roots,
                &mut aliases,
            )?
            .category_on_route("bar point layer series", 1, true)?;
            layer = layer.series(series).map_err(super::pl_error)?;
        }
        layer.into()
    } else {
        let category = category.category("bar point layer category")?;
        let value = value.numeric("bar point layer value")?;
        let mut layer =
            nd::elements::BarPointLayerAdapter::new(category, value).map_err(super::nd_error)?;
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius).map_err(super::nd_error)?;
        }
        if !args.series.is_none() {
            let series = Scalar::prepare(
                source.as_ref(),
                args.series,
                Role::Category,
                "bar point layer series",
                &mut local_roots,
                &mut aliases,
            )?
            .category("bar point layer series")?;
            layer = layer.series(series).map_err(super::nd_error)?;
        }
        layer.into()
    };
    let layer = apply_point_route(
        layer,
        route,
        source.as_ref(),
        &mut local_roots,
        &mut aliases,
        BAR_ROUTES,
    )?;
    if let Some(source) = &source {
        source.verify()?;
    }
    layer
        .validate_route(&config.native)
        .map_err(crate::native_error)?;
    Ok(Prepared {
        config: config.clone().map_native(|native| append(native, layer)),
        roots: roots.clone_ref(py),
    })
}
