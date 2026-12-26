//! Read-only scoped views. Native reads finish before constructing Python values.

use lichtung_plot as core;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::scope::ContextKey;
use crate::values::numeric::PyNumericLabels;

#[derive(Clone, Copy)]
pub(super) enum OwnerSource {
    Numeric,
    Tick,
}

#[derive(Clone, Copy)]
pub(super) enum DomainSource {
    Numeric,
    Tick,
}

#[derive(Clone, Copy)]
pub(super) enum OperandSource {
    Value(usize),
    Lower(DomainSource),
    Upper(DomainSource),
}

#[derive(Clone, Copy)]
pub(super) enum FactorSource {
    Value,
    Common,
}

#[derive(Clone, Copy)]
pub(super) enum Request {
    Index,
    ValueBuiltin,
    SetLength,
    SetRole,
    SetPurpose,
    SetBuiltin,
    Owner(OwnerSource),
    Domain(DomainSource),
    Operand(OperandSource),
    Identity(usize),
    Factors(FactorSource),
    Locale,
    TickAxis,
    TickSpan,
}

pub(super) struct OwnedOwner {
    plot_kind: Option<&'static str>,
    canvas: Option<(usize, usize)>,
    facet: Option<core::layout::FacetCell>,
    shared: bool,
    layer_slot: core::elements::LayerSlot,
    matrix_variable: Option<core::data::RawKey>,
}

pub(super) struct OwnedDomain {
    lower: OwnedOperand,
    upper: OwnedOperand,
    data: Option<(f64, f64)>,
    limits: (f64, f64),
    scale: &'static str,
    origin: &'static str,
}

#[derive(Clone)]
pub(super) enum OwnedOperand {
    Binary64(f64),
    Integer(core::data::ExactInteger),
    Decimal {
        coefficient: core::data::ExactInteger,
        scale: i32,
    },
    PowerOfTen(f64),
    Multiplicative {
        anchor: f64,
        ratio: f64,
        index: String,
    },
}

pub(super) struct OwnedIdentity {
    kind: &'static str,
    axis: Option<String>,
    source_index: Option<usize>,
    row: Option<core::data::RawKey>,
    column: Option<core::data::RawKey>,
    category: Option<String>,
    index: Option<usize>,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    column_key: Option<core::data::RawKey>,
    stage: Option<core::data::RawKey>,
    series: Option<core::data::RawKey>,
}

pub(super) struct OwnedFactors {
    multiplier: f64,
    decimal_scale: i16,
    rate: &'static str,
    divisor: core::formatting::NumericFactor,
    prefix: String,
    suffix: String,
    unit: Option<core::formatting::NumericUnit>,
}

/// Every field is owned, including explanation Text and arbitrary exponent text.
pub(super) enum OwnedReply {
    Index(usize),
    Name(&'static str),
    Number(f64),
    Text(String),
    Labels(core::formatting::NumericLabels),
    Owner(OwnedOwner),
    Domain(Option<OwnedDomain>),
    Operand(OwnedOperand),
    Identity(OwnedIdentity),
    Factors(Option<OwnedFactors>),
    Locale(core::formatting::NumericLocale),
}

fn axis(value: &core::coordinates::AxisRef) -> String {
    match value {
        core::coordinates::AxisRef::X => "x".to_owned(),
        core::coordinates::AxisRef::Y => "y".to_owned(),
        core::coordinates::AxisRef::Secondary { side, index } => {
            format!("{}:{index}", side.as_str())
        }
        core::coordinates::AxisRef::Floating(name) => format!("floating:{name}"),
        _ => "unknown".to_owned(),
    }
}

fn plot_kind(value: core::plots::PlotKind) -> core::Result<&'static str> {
    Ok(match value {
        core::plots::PlotKind::Scatter => "scatter",
        core::plots::PlotKind::Histogram => "histogram",
        core::plots::PlotKind::Density => "density",
        core::plots::PlotKind::Ecdf => "ecdf",
        core::plots::PlotKind::Rugplot => "rugplot",
        core::plots::PlotKind::Eventplot => "eventplot",
        core::plots::PlotKind::Waffle => "waffle",
        core::plots::PlotKind::Dotplot => "dotplot",
        core::plots::PlotKind::Timeline => "timeline",
        core::plots::PlotKind::Ohlc => "ohlc",
        core::plots::PlotKind::PartialDependence => "partial_dependence",
        core::plots::PlotKind::Stackplot => "stackplot",
        core::plots::PlotKind::Horizon => "horizon",
        core::plots::PlotKind::Area => "area",
        core::plots::PlotKind::Ribbon => "ribbon",
        core::plots::PlotKind::FillBetween => "fill_between",
        core::plots::PlotKind::Qq => "qq",
        core::plots::PlotKind::PointInterval => "point_interval",
        core::plots::PlotKind::Errorbar => "errorbar",
        core::plots::PlotKind::Line => "line",
        core::plots::PlotKind::Step => "step",
        core::plots::PlotKind::Stairs => "stairs",
        core::plots::PlotKind::SummaryLine => "summary_line",
        core::plots::PlotKind::Trajectory => "trajectory",
        core::plots::PlotKind::LinePath => "line_path",
        core::plots::PlotKind::Stem => "stem",
        core::plots::PlotKind::Strip => "strip",
        core::plots::PlotKind::Interaction => "interaction",
        core::plots::PlotKind::Coefficient => "coefficient",
        core::plots::PlotKind::Forest => "forest",
        core::plots::PlotKind::Dumbbell => "dumbbell",
        core::plots::PlotKind::ConfusionMatrix => "confusion_matrix",
        core::plots::PlotKind::Heatmap => "heatmap",
        core::plots::PlotKind::CalendarHeatmap => "calendar_heatmap",
        core::plots::PlotKind::Bar => "bar",
        core::plots::PlotKind::HorizontalBar => "horizontal_bar",
        core::plots::PlotKind::StackedBar => "stacked_bar",
        core::plots::PlotKind::StackedHorizontalBar => "stacked_horizontal_bar",
        core::plots::PlotKind::Boxplot => "boxplot",
        core::plots::PlotKind::Boxenplot => "boxenplot",
        core::plots::PlotKind::Violin => "violin",
        core::plots::PlotKind::Ridgeline => "ridgeline",
        core::plots::PlotKind::Raincloud => "raincloud",
        core::plots::PlotKind::DataEllipse => "data_ellipse",
        core::plots::PlotKind::CovarianceEllipse => "covariance_ellipse",
        core::plots::PlotKind::Regression => "regression",
        core::plots::PlotKind::Marginal => "marginal",
        core::plots::PlotKind::Matrix => "matrix",
        core::plots::PlotKind::Beeswarm => "beeswarm",
        core::plots::PlotKind::Indicator => "indicator",
        core::plots::PlotKind::Waterfall => "waterfall",
        core::plots::PlotKind::Euler => "euler",
        core::plots::PlotKind::Upset => "upset",
        core::plots::PlotKind::StageFunnel => "stage_funnel",
        core::plots::PlotKind::Drawing => "drawing",
        core::plots::PlotKind::Table => "table",
        _ => return Err(unsupported_view("plot kind")),
    })
}

fn owner(value: &core::formatting::NumericOwner<'_>) -> core::Result<OwnedOwner> {
    Ok(OwnedOwner {
        plot_kind: value.plot_kind().map(plot_kind).transpose()?,
        canvas: value.canvas_cell(),
        facet: value.facet_cell().cloned(),
        shared: value.is_shared(),
        layer_slot: value.layer_slot(),
        matrix_variable: value.matrix_variable().cloned(),
    })
}

fn operand(value: core::formatting::NumericOperand<'_>) -> core::Result<OwnedOperand> {
    Ok(match value {
        core::formatting::NumericOperand::Binary64(value) => OwnedOperand::Binary64(value),
        core::formatting::NumericOperand::Integer(value) => OwnedOperand::Integer(value.clone()),
        core::formatting::NumericOperand::Decimal { coefficient, scale } => OwnedOperand::Decimal {
            coefficient: coefficient.clone(),
            scale,
        },
        core::formatting::NumericOperand::PowerOfTen { exponent } => {
            OwnedOperand::PowerOfTen(exponent)
        }
        core::formatting::NumericOperand::Multiplicative {
            anchor,
            ratio,
            index,
        } => OwnedOperand::Multiplicative {
            anchor,
            ratio,
            index: index.to_owned(),
        },
        _ => return Err(unsupported_view("numeric operand")),
    })
}

fn domain(value: &core::formatting::NumericDomain<'_>) -> core::Result<OwnedDomain> {
    Ok(OwnedDomain {
        lower: operand(value.lower())?,
        upper: operand(value.upper())?,
        data: value.data_limits(),
        limits: value.scale_limits(),
        scale: match value.scale() {
            core::coordinates::AxisScale::Linear => "linear",
            core::coordinates::AxisScale::Log10 => "log10",
            core::coordinates::AxisScale::Log { .. } => "log",
            core::coordinates::AxisScale::SymLog { .. } => "symlog",
            core::coordinates::AxisScale::Asinh { .. } => "asinh",
            core::coordinates::AxisScale::Logit => "logit",
            core::coordinates::AxisScale::Function(_) => "function",
            _ => return Err(unsupported_view("axis scale")),
        },
        origin: match value.origin() {
            core::formatting::NumericRangeOrigin::Automatic => "automatic",
            core::formatting::NumericRangeOrigin::Explicit => "explicit",
            core::formatting::NumericRangeOrigin::ParentResolved => "parent_resolved",
        },
    })
}

fn identity(value: &core::formatting::NumericIdentity<'_>) -> core::Result<OwnedIdentity> {
    let mut owned = OwnedIdentity {
        kind: "",
        axis: None,
        source_index: None,
        row: None,
        column: None,
        category: None,
        index: None,
        row_slot: None,
        row_id: None,
        column_key: None,
        stage: None,
        series: None,
    };
    match value {
        core::formatting::NumericIdentity::Tick {
            axis: coordinate,
            source_index,
        } => {
            owned.kind = "tick";
            owned.axis = Some(axis(coordinate));
            owned.source_index = Some(*source_index);
        }
        core::formatting::NumericIdentity::GuideTick { source_index } => {
            owned.kind = "guide_tick";
            owned.source_index = Some(*source_index);
        }
        core::formatting::NumericIdentity::HeatmapCell { row, column } => {
            owned.kind = "heatmap_cell";
            owned.row = Some((*row).clone());
            owned.column = Some((*column).clone());
        }
        core::formatting::NumericIdentity::TableCell {
            row_slot,
            row_id,
            column_key,
        } => {
            owned.kind = "table_cell";
            owned.row_slot = Some(*row_slot);
            owned.row_id = *row_id;
            owned.column_key = Some((*column_key).clone());
        }
        core::formatting::NumericIdentity::EstimateRow { category } => {
            owned.kind = "estimate_row";
            owned.category = Some((*category).to_owned());
        }
        core::formatting::NumericIdentity::BarEntity { category, series } => {
            owned.kind = "bar_entity";
            owned.category = Some((*category).to_owned());
            owned.series = series.map(core::data::RawKey::from);
        }
        core::formatting::NumericIdentity::IndicatorNumber => owned.kind = "indicator_number",
        core::formatting::NumericIdentity::IndicatorDelta => owned.kind = "indicator_delta",
        core::formatting::NumericIdentity::WaterfallBase => owned.kind = "waterfall_base",
        core::formatting::NumericIdentity::WaterfallTerminal => owned.kind = "waterfall_terminal",
        core::formatting::NumericIdentity::StageFunnelStage { stage, series } => {
            owned.kind = "stage_funnel_stage";
            owned.stage = Some((*stage).clone());
            owned.series = series.cloned();
        }
        core::formatting::NumericIdentity::Probe { index } => {
            owned.kind = "probe";
            owned.index = Some(*index);
        }
        _ => return Err(unsupported_view("numeric identity")),
    }
    Ok(owned)
}

fn factors(value: &core::formatting::NumericFactors<'_>) -> OwnedFactors {
    OwnedFactors {
        multiplier: value.multiplier(),
        decimal_scale: value.decimal_scale(),
        rate: match value.rate() {
            core::formatting::NumericRate::Value => "value",
            core::formatting::NumericRate::Percent => "percent",
            core::formatting::NumericRate::PerMille => "per_mille",
        },
        divisor: value.divisor().clone(),
        prefix: value.prefix().to_owned(),
        suffix: value.suffix().to_owned(),
        unit: value.unit().cloned(),
    }
}

fn unsupported_view(name: &str) -> core::Error {
    core::Error::Render(format!("unsupported native {name} in Python callback context").into())
}

fn invalid_selection() -> core::Error {
    core::Error::Render("callback context selection does not match its active native view".into())
}

pub(super) fn read_value(
    context: &core::formatting::NumericValueContext<'_>,
    request: Request,
) -> core::Result<OwnedReply> {
    match request {
        Request::Index => Ok(OwnedReply::Index(context.index())),
        Request::ValueBuiltin => context.format_builtin().map(OwnedReply::Text),
        Request::Factors(FactorSource::Value) => {
            Ok(OwnedReply::Factors(Some(factors(&context.factors()))))
        }
        request => read_set(context.set(), request),
    }
}

pub(super) fn read_set(
    context: &core::formatting::NumericSetContext<'_>,
    request: Request,
) -> core::Result<OwnedReply> {
    match request {
        Request::SetLength => Ok(OwnedReply::Index(context.values().len())),
        Request::SetRole => Ok(OwnedReply::Name(match context.role() {
            core::formatting::NumericRole::XAxis => "x_axis",
            core::formatting::NumericRole::YAxis => "y_axis",
            core::formatting::NumericRole::ContinuousColor => "continuous_color",
            core::formatting::NumericRole::HeatmapValues => "heatmap_values",
            core::formatting::NumericRole::TableValues => "table_values",
            core::formatting::NumericRole::CoefficientLabels => "coefficient_labels",
            core::formatting::NumericRole::BarLabels => "bar_labels",
            core::formatting::NumericRole::IndicatorNumber => "indicator_number",
            core::formatting::NumericRole::IndicatorDelta => "indicator_delta",
            core::formatting::NumericRole::WaterfallTotals => "waterfall_totals",
            core::formatting::NumericRole::StageFunnelValues => "stage_funnel_values",
            core::formatting::NumericRole::StageFunnelPercents => "stage_funnel_percents",
            core::formatting::NumericRole::PointAlphaLabels => "point_alpha_labels",
            core::formatting::NumericRole::LineAlphaLabels => "line_alpha_labels",
            core::formatting::NumericRole::FillAlphaLabels => "fill_alpha_labels",
            core::formatting::NumericRole::XMinorAxis => "x_minor_axis",
            core::formatting::NumericRole::YMinorAxis => "y_minor_axis",
            core::formatting::NumericRole::SecondaryAxis => "secondary_axis",
            core::formatting::NumericRole::SecondaryMinorAxis => "secondary_minor_axis",
            core::formatting::NumericRole::FloatingAxis => "floating_axis",
            core::formatting::NumericRole::FloatingMinorAxis => "floating_minor_axis",
            core::formatting::NumericRole::PointSizeLabels => "point_size_labels",
            core::formatting::NumericRole::LineWidthLabels => "line_width_labels",
            _ => return Err(unsupported_view("numeric role")),
        })),
        Request::SetPurpose => Ok(OwnedReply::Name(match context.purpose() {
            core::formatting::NumericPurpose::IntrinsicProbe => "intrinsic_probe",
            core::formatting::NumericPurpose::ActualSet => "actual_set",
        })),
        Request::SetBuiltin => context.format_builtin().map(OwnedReply::Labels),
        Request::Owner(OwnerSource::Numeric) => Ok(OwnedReply::Owner(owner(&context.owner())?)),
        Request::Domain(DomainSource::Numeric) => Ok(OwnedReply::Domain(
            context.domain().as_ref().map(domain).transpose()?,
        )),
        Request::Operand(OperandSource::Value(index)) => {
            let value = context.values().get(index).ok_or_else(invalid_selection)?;
            Ok(OwnedReply::Operand(operand(value.operand())?))
        }
        Request::Operand(OperandSource::Lower(DomainSource::Numeric)) => {
            let value = context.domain().ok_or_else(invalid_selection)?;
            Ok(OwnedReply::Operand(operand(value.lower())?))
        }
        Request::Operand(OperandSource::Upper(DomainSource::Numeric)) => {
            let value = context.domain().ok_or_else(invalid_selection)?;
            Ok(OwnedReply::Operand(operand(value.upper())?))
        }
        Request::Identity(index) => {
            let value = context.values().get(index).ok_or_else(invalid_selection)?;
            Ok(OwnedReply::Identity(identity(&value.identity())?))
        }
        Request::Factors(FactorSource::Common) => Ok(OwnedReply::Factors(
            context.common_factors().as_ref().map(factors),
        )),
        Request::Locale => Ok(OwnedReply::Locale(context.locale().clone())),
        _ => Err(invalid_selection()),
    }
}

pub(super) fn read_tick(
    context: &core::coordinates::TickContext<'_>,
    request: Request,
) -> core::Result<OwnedReply> {
    match request {
        Request::TickAxis => Ok(OwnedReply::Text(axis(&context.axis()))),
        Request::TickSpan => Ok(OwnedReply::Number(context.span())),
        Request::Owner(OwnerSource::Tick) => Ok(OwnedReply::Owner(owner(&context.owner())?)),
        Request::Domain(DomainSource::Tick) => {
            Ok(OwnedReply::Domain(Some(domain(&context.domain())?)))
        }
        Request::Operand(OperandSource::Lower(DomainSource::Tick)) => {
            Ok(OwnedReply::Operand(operand(context.domain().lower())?))
        }
        Request::Operand(OperandSource::Upper(DomainSource::Tick)) => {
            Ok(OwnedReply::Operand(operand(context.domain().upper())?))
        }
        _ => Err(invalid_selection()),
    }
}

fn invalid_reply() -> PyErr {
    PyRuntimeError::new_err("native callback context returned an incompatible owned reply")
}

macro_rules! reply {
    ($key:expr, $py:expr, $request:expr, $variant:ident) => {{
        let OwnedReply::$variant(value) = $key.read($py, $request)? else {
            return Err(invalid_reply());
        };
        value
    }};
}

#[pyclass(
    name = "NumericValueContext",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericValueContext {
    key: ContextKey,
}

impl PyNumericValueContext {
    pub(super) fn new(key: ContextKey) -> Self {
        Self { key }
    }
}

#[pymethods]
impl PyNumericValueContext {
    #[getter]
    fn set(&self, py: Python<'_>) -> PyResult<PyNumericSetContext> {
        self.key.check(py)?;
        Ok(PyNumericSetContext::new(self.key.clone()))
    }

    #[getter]
    fn index(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(reply!(self.key, py, Request::Index, Index))
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<PyNumericValue> {
        let index = reply!(self.key, py, Request::Index, Index);
        Ok(PyNumericValue {
            key: self.key.clone(),
            index,
        })
    }

    #[getter]
    fn factors(&self, py: Python<'_>) -> PyResult<PyNumericFactors> {
        self.key.check(py)?;
        Ok(PyNumericFactors {
            key: self.key.clone(),
            source: FactorSource::Value,
        })
    }

    fn format_builtin(&self, py: Python<'_>) -> PyResult<String> {
        Ok(reply!(self.key, py, Request::ValueBuiltin, Text))
    }
}

#[pyclass(
    name = "NumericSetContext",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericSetContext {
    key: ContextKey,
}

impl PyNumericSetContext {
    pub(super) fn new(key: ContextKey) -> Self {
        Self { key }
    }
}

#[pymethods]
impl PyNumericSetContext {
    #[getter]
    fn owner(&self, py: Python<'_>) -> PyResult<PyNumericOwner> {
        self.key.check(py)?;
        Ok(PyNumericOwner {
            key: self.key.clone(),
            source: OwnerSource::Numeric,
        })
    }

    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(reply!(self.key, py, Request::SetRole, Name))
    }

    #[getter]
    fn purpose(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(reply!(self.key, py, Request::SetPurpose, Name))
    }

    #[getter]
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let count = reply!(self.key, py, Request::SetLength, Index);
        PyTuple::new(
            py,
            (0..count).map(|index| PyNumericValue {
                key: self.key.clone(),
                index,
            }),
        )
    }

    #[getter]
    fn domain(&self, py: Python<'_>) -> PyResult<Option<PyNumericDomain>> {
        let domain = reply!(self.key, py, Request::Domain(DomainSource::Numeric), Domain);
        Ok(domain.map(|_| PyNumericDomain {
            key: self.key.clone(),
            source: DomainSource::Numeric,
        }))
    }

    #[getter]
    fn locale(&self, py: Python<'_>) -> PyResult<PyNumericLocaleView> {
        self.key.check(py)?;
        Ok(PyNumericLocaleView {
            key: self.key.clone(),
        })
    }

    #[getter]
    fn common_factors(&self, py: Python<'_>) -> PyResult<Option<PyNumericFactors>> {
        let factors = reply!(
            self.key,
            py,
            Request::Factors(FactorSource::Common),
            Factors
        );
        Ok(factors.map(|_| PyNumericFactors {
            key: self.key.clone(),
            source: FactorSource::Common,
        }))
    }

    fn format_builtin(&self, py: Python<'_>) -> PyResult<PyNumericLabels> {
        Ok(PyNumericLabels {
            native: reply!(self.key, py, Request::SetBuiltin, Labels),
        })
    }
}

#[pyclass(name = "TickContext", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyTickContext {
    key: ContextKey,
}

impl PyTickContext {
    pub(super) fn new(key: ContextKey) -> Self {
        Self { key }
    }
}

#[pymethods]
impl PyTickContext {
    #[getter]
    fn axis(&self, py: Python<'_>) -> PyResult<String> {
        Ok(reply!(self.key, py, Request::TickAxis, Text))
    }

    #[getter]
    fn span(&self, py: Python<'_>) -> PyResult<f64> {
        Ok(reply!(self.key, py, Request::TickSpan, Number))
    }

    #[getter]
    fn owner(&self, py: Python<'_>) -> PyResult<PyNumericOwner> {
        self.key.check(py)?;
        Ok(PyNumericOwner {
            key: self.key.clone(),
            source: OwnerSource::Tick,
        })
    }

    #[getter]
    fn domain(&self, py: Python<'_>) -> PyResult<PyNumericDomain> {
        self.key.check(py)?;
        Ok(PyNumericDomain {
            key: self.key.clone(),
            source: DomainSource::Tick,
        })
    }
}

#[pyclass(name = "NumericOwner", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericOwner {
    key: ContextKey,
    source: OwnerSource,
}

impl PyNumericOwner {
    fn snapshot(&self, py: Python<'_>) -> PyResult<OwnedOwner> {
        Ok(reply!(self.key, py, Request::Owner(self.source), Owner))
    }
}

#[pymethods]
impl PyNumericOwner {
    #[getter]
    fn plot_kind(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self.snapshot(py)?.plot_kind)
    }

    #[getter]
    fn canvas_cell(&self, py: Python<'_>) -> PyResult<Option<(usize, usize)>> {
        Ok(self.snapshot(py)?.canvas)
    }

    #[getter]
    fn is_shared(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.snapshot(py)?.shared)
    }

    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::values::data::access::layer_slot_object(py, self.snapshot(py)?.layer_slot)
    }

    #[getter]
    fn matrix_variable(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .matrix_variable
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn facet_cell(&self, py: Python<'_>) -> PyResult<Option<PyFacetCellView>> {
        Ok(self.snapshot(py)?.facet.map(|_| PyFacetCellView {
            key: self.key.clone(),
            source: self.source,
        }))
    }
}

#[pyclass(name = "FacetCellView", module = "lichtung_plot.layout", frozen)]
pub(crate) struct PyFacetCellView {
    key: ContextKey,
    source: OwnerSource,
}

impl PyFacetCellView {
    fn snapshot(&self, py: Python<'_>) -> PyResult<core::layout::FacetCell> {
        let owner = reply!(self.key, py, Request::Owner(self.source), Owner);
        owner.facet.ok_or_else(invalid_reply)
    }
}

#[pymethods]
impl PyFacetCellView {
    #[getter]
    fn single_level(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<crate::values::data::access::PyFacetKey>> {
        let cell = self.snapshot(py)?;
        Ok(cell
            .single_level()
            .cloned()
            .map(|native| crate::values::data::access::PyFacetKey { native }))
    }

    #[getter]
    fn grid_levels(
        &self,
        py: Python<'_>,
    ) -> PyResult<
        Option<(
            crate::values::data::access::PyFacetKey,
            crate::values::data::access::PyFacetKey,
        )>,
    > {
        let cell = self.snapshot(py)?;
        Ok(cell.grid_levels().map(|(row, column)| {
            (
                crate::values::data::access::PyFacetKey {
                    native: row.clone(),
                },
                crate::values::data::access::PyFacetKey {
                    native: column.clone(),
                },
            )
        }))
    }
}

#[pyclass(name = "NumericValue", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericValue {
    key: ContextKey,
    index: usize,
}

#[pymethods]
impl PyNumericValue {
    #[getter]
    fn operand(&self, py: Python<'_>) -> PyResult<PyNumericOperand> {
        self.key.check(py)?;
        Ok(PyNumericOperand::scoped(
            self.key.clone(),
            OperandSource::Value(self.index),
        ))
    }

    #[getter]
    fn identity(&self, py: Python<'_>) -> PyResult<PyNumericIdentity> {
        self.key.check(py)?;
        Ok(PyNumericIdentity {
            key: self.key.clone(),
            index: self.index,
        })
    }
}

enum NumericOperandBacking {
    Scoped {
        key: ContextKey,
        source: OperandSource,
    },
    Owned(OwnedOperand),
}

#[pyclass(name = "NumericOperand", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericOperand {
    backing: NumericOperandBacking,
}

impl PyNumericOperand {
    fn scoped(key: ContextKey, source: OperandSource) -> Self {
        Self {
            backing: NumericOperandBacking::Scoped { key, source },
        }
    }

    pub(crate) fn from_native(value: core::formatting::NumericOperand<'_>) -> PyResult<Self> {
        let owned = operand(value).map_err(crate::native_error)?;
        Ok(Self {
            backing: NumericOperandBacking::Owned(owned),
        })
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<OwnedOperand> {
        match &self.backing {
            NumericOperandBacking::Scoped { key, source } => {
                Ok(reply!(key, py, Request::Operand(*source), Operand))
            }
            NumericOperandBacking::Owned(owned) => Ok(owned.clone()),
        }
    }
}

#[pymethods]
impl PyNumericOperand {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::Binary64(_) => "binary64",
            OwnedOperand::Integer(_) => "integer",
            OwnedOperand::Decimal { .. } => "decimal",
            OwnedOperand::PowerOfTen(_) => "power_of_ten",
            OwnedOperand::Multiplicative { .. } => "multiplicative",
        })
    }

    #[getter]
    fn binary64(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::Binary64(value) => Some(value),
            _ => None,
        })
    }

    #[getter]
    fn integer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.snapshot(py)? {
            OwnedOperand::Integer(value) => {
                crate::values::data::integer_object(py, &value).map(Some)
            }
            _ => Ok(None),
        }
    }

    #[getter]
    fn decimal(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let OwnedOperand::Decimal { coefficient, scale } = self.snapshot(py)? else {
            return Ok(None);
        };
        // Both constructors are exact even under a narrow decimal context.
        // Avoid str(int) digit limits and context-rounded arithmetic (scaleb).
        let decimal = py.import("decimal")?.getattr("Decimal")?;
        let integer = crate::values::data::integer_object(py, &coefficient)?;
        let parts = decimal.call1((integer,))?.call_method0("as_tuple")?;
        let tuple = (
            parts.getattr("sign")?,
            parts.getattr("digits")?,
            -i64::from(scale),
        );
        Ok(Some(decimal.call1((tuple,))?.unbind()))
    }

    #[getter]
    fn exponent(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::PowerOfTen(value) => Some(value),
            _ => None,
        })
    }

    #[getter]
    fn anchor(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::Multiplicative { anchor, .. } => Some(anchor),
            _ => None,
        })
    }

    #[getter]
    fn ratio(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::Multiplicative { ratio, .. } => Some(ratio),
            _ => None,
        })
    }

    #[getter]
    fn index(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(match self.snapshot(py)? {
            OwnedOperand::Multiplicative { index, .. } => Some(index),
            _ => None,
        })
    }
}

#[pyclass(name = "NumericIdentity", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericIdentity {
    key: ContextKey,
    index: usize,
}

impl PyNumericIdentity {
    fn snapshot(&self, py: Python<'_>) -> PyResult<OwnedIdentity> {
        Ok(reply!(
            self.key,
            py,
            Request::Identity(self.index),
            Identity
        ))
    }
}

#[pymethods]
impl PyNumericIdentity {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.snapshot(py)?.kind)
    }

    #[getter]
    fn axis(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.axis)
    }

    #[getter]
    fn source_index(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        Ok(self.snapshot(py)?.source_index)
    }

    #[getter]
    fn row(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .row
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn column(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .column
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn category(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.category)
    }

    #[getter]
    fn index(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        Ok(self.snapshot(py)?.index)
    }

    #[getter]
    fn row_slot(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        Ok(self.snapshot(py)?.row_slot)
    }

    #[getter]
    fn row_id(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        Ok(self.snapshot(py)?.row_id)
    }

    #[getter]
    fn column_key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .column_key
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn stage(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .stage
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }

    #[getter]
    fn series(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .series
            .as_ref()
            .map(|key| crate::values::data::key_object(py, key))
            .transpose()
    }
}

#[pyclass(name = "NumericDomain", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericDomain {
    key: ContextKey,
    source: DomainSource,
}

impl PyNumericDomain {
    fn snapshot(&self, py: Python<'_>) -> PyResult<OwnedDomain> {
        let domain = reply!(self.key, py, Request::Domain(self.source), Domain);
        domain.ok_or_else(invalid_reply)
    }
}

#[pymethods]
impl PyNumericDomain {
    #[getter]
    fn lower(&self, py: Python<'_>) -> PyResult<PyNumericOperand> {
        // Reading this snapshot also verifies that the optional domain exists.
        drop(self.snapshot(py)?.lower);
        Ok(PyNumericOperand::scoped(
            self.key.clone(),
            OperandSource::Lower(self.source),
        ))
    }

    #[getter]
    fn upper(&self, py: Python<'_>) -> PyResult<PyNumericOperand> {
        drop(self.snapshot(py)?.upper);
        Ok(PyNumericOperand::scoped(
            self.key.clone(),
            OperandSource::Upper(self.source),
        ))
    }

    #[getter]
    fn data_limits(&self, py: Python<'_>) -> PyResult<Option<(f64, f64)>> {
        Ok(self.snapshot(py)?.data)
    }

    #[getter]
    fn scale_limits(&self, py: Python<'_>) -> PyResult<(f64, f64)> {
        Ok(self.snapshot(py)?.limits)
    }

    #[getter]
    fn scale(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.snapshot(py)?.scale)
    }

    #[getter]
    fn origin(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.snapshot(py)?.origin)
    }
}

#[pyclass(name = "NumericFactors", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericFactors {
    key: ContextKey,
    source: FactorSource,
}

impl PyNumericFactors {
    fn snapshot(&self, py: Python<'_>) -> PyResult<OwnedFactors> {
        let factors = reply!(self.key, py, Request::Factors(self.source), Factors);
        factors.ok_or_else(invalid_reply)
    }
}

#[pymethods]
impl PyNumericFactors {
    #[getter]
    fn multiplier(&self, py: Python<'_>) -> PyResult<f64> {
        Ok(self.snapshot(py)?.multiplier)
    }

    #[getter]
    fn decimal_scale(&self, py: Python<'_>) -> PyResult<i16> {
        Ok(self.snapshot(py)?.decimal_scale)
    }

    #[getter]
    fn rate(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.snapshot(py)?.rate)
    }

    #[getter]
    fn divisor(&self, py: Python<'_>) -> PyResult<PyNumericFactorView> {
        self.key.check(py)?;
        Ok(PyNumericFactorView {
            key: self.key.clone(),
            source: self.source,
        })
    }

    #[getter]
    fn prefix(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.prefix)
    }

    #[getter]
    fn suffix(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.suffix)
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Option<PyNumericUnitView>> {
        Ok(self.snapshot(py)?.unit.map(|_| PyNumericUnitView {
            key: self.key.clone(),
            source: self.source,
        }))
    }
}

#[pyclass(
    name = "NumericFactorView",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericFactorView {
    key: ContextKey,
    source: FactorSource,
}

impl PyNumericFactorView {
    fn snapshot(&self, py: Python<'_>) -> PyResult<core::formatting::NumericFactor> {
        let factors = reply!(self.key, py, Request::Factors(self.source), Factors);
        Ok(factors.ok_or_else(invalid_reply)?.divisor)
    }
}

#[pymethods]
impl PyNumericFactorView {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.snapshot(py)? {
            core::formatting::NumericFactor::AutomaticDecimal => "automatic_decimal",
            core::formatting::NumericFactor::Value(_) => "value",
            core::formatting::NumericFactor::PowerOfTen(_) => "power_of_ten",
        })
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.snapshot(py)? {
            core::formatting::NumericFactor::Value(value) => Some(value),
            _ => None,
        })
    }

    #[getter]
    fn exponent(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(match self.snapshot(py)? {
            core::formatting::NumericFactor::PowerOfTen(value) => Some(value),
            _ => None,
        })
    }
}

#[pyclass(name = "NumericUnitView", module = "lichtung_plot.formatting", frozen)]
pub(crate) struct PyNumericUnitView {
    key: ContextKey,
    source: FactorSource,
}

impl PyNumericUnitView {
    fn snapshot(&self, py: Python<'_>) -> PyResult<core::formatting::NumericUnit> {
        let factors = reply!(self.key, py, Request::Factors(self.source), Factors);
        factors
            .ok_or_else(invalid_reply)?
            .unit
            .ok_or_else(invalid_reply)
    }
}

#[pymethods]
impl PyNumericUnitView {
    #[getter]
    fn text(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.text().to_owned())
    }

    #[getter]
    fn separator(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.get_separator().to_owned())
    }

    #[getter]
    fn placement(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.snapshot(py)?.placement() {
            core::formatting::NumericUnitPlacement::PerLabel => "per_label",
            core::formatting::NumericUnitPlacement::Shared => "shared",
        })
    }
}

#[pyclass(
    name = "NumericLocaleView",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericLocaleView {
    key: ContextKey,
}

impl PyNumericLocaleView {
    fn snapshot(&self, py: Python<'_>) -> PyResult<core::formatting::NumericLocale> {
        Ok(reply!(self.key, py, Request::Locale, Locale))
    }
}

#[pymethods]
impl PyNumericLocaleView {
    #[getter]
    fn decimal(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.decimal().to_owned())
    }

    #[getter]
    fn digits<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.snapshot(py)?.digits())
    }

    #[getter]
    fn grouping(&self, py: Python<'_>) -> PyResult<Option<PyNumericGroupingView>> {
        Ok(self
            .snapshot(py)?
            .grouping()
            .map(|_| PyNumericGroupingView {
                key: self.key.clone(),
            }))
    }

    #[getter]
    fn symbols(&self, py: Python<'_>) -> PyResult<PyNumericSymbolsView> {
        self.key.check(py)?;
        Ok(PyNumericSymbolsView {
            key: self.key.clone(),
        })
    }

    #[getter]
    fn currency(&self, py: Python<'_>) -> PyResult<PyNumericCurrencyView> {
        self.key.check(py)?;
        Ok(PyNumericCurrencyView {
            key: self.key.clone(),
        })
    }
}

#[pyclass(
    name = "NumericGroupingView",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericGroupingView {
    key: ContextKey,
}

impl PyNumericGroupingView {
    fn snapshot(&self, py: Python<'_>) -> PyResult<core::formatting::NumericGrouping> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        locale.grouping().cloned().ok_or_else(invalid_reply)
    }
}

#[pymethods]
impl PyNumericGroupingView {
    #[getter]
    fn separator(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.snapshot(py)?.separator().to_owned())
    }

    #[getter]
    fn sizes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.snapshot(py)?.sizes())
    }

    #[getter]
    fn repeat(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.snapshot(py)?.repeat() {
            core::formatting::NumericGroupRepeat::Cycle => "cycle",
            core::formatting::NumericGroupRepeat::Last => "last",
            core::formatting::NumericGroupRepeat::Stop => "stop",
        })
    }
}

#[pyclass(
    name = "NumericSymbolsView",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericSymbolsView {
    key: ContextKey,
}

#[pymethods]
impl PyNumericSymbolsView {
    #[getter]
    fn positive(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.symbols().positive().to_owned())
    }

    #[getter]
    fn negative(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.symbols().negative().to_owned())
    }

    #[getter]
    fn percent(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.symbols().percent().to_owned())
    }

    #[getter]
    fn per_mille(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.symbols().per_mille().to_owned())
    }
}

#[pyclass(
    name = "NumericCurrencyView",
    module = "lichtung_plot.formatting",
    frozen
)]
pub(crate) struct PyNumericCurrencyView {
    key: ContextKey,
}

#[pymethods]
impl PyNumericCurrencyView {
    #[getter]
    fn prefix(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.currency().prefix().to_owned())
    }

    #[getter]
    fn suffix(&self, py: Python<'_>) -> PyResult<String> {
        let locale = reply!(self.key, py, Request::Locale, Locale);
        Ok(locale.currency().suffix().to_owned())
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyNumericValueContext>()?;
    module.add_class::<PyNumericSetContext>()?;
    module.add_class::<PyTickContext>()?;
    module.add_class::<PyNumericOwner>()?;
    module.add_class::<PyFacetCellView>()?;
    module.add_class::<PyNumericValue>()?;
    module.add_class::<PyNumericOperand>()?;
    module.add_class::<PyNumericIdentity>()?;
    module.add_class::<PyNumericDomain>()?;
    module.add_class::<PyNumericFactors>()?;
    module.add_class::<PyNumericFactorView>()?;
    module.add_class::<PyNumericUnitView>()?;
    module.add_class::<PyNumericLocaleView>()?;
    module.add_class::<PyNumericGroupingView>()?;
    module.add_class::<PyNumericSymbolsView>()?;
    module.add_class::<PyNumericCurrencyView>()
}

#[test]
fn integer_operand_exposes_a_python_int_beyond_i128() {
    Python::initialize();
    Python::attach(|py| -> PyResult<()> {
        let integer = core::data::ExactInteger::from_parts(true, &[0xff; 17]).unwrap();
        let operand =
            PyNumericOperand::from_native(core::formatting::NumericOperand::Integer(&integer))?;
        let view = Bound::new(py, operand)?;
        assert!(view.getattr("kind")?.eq("integer")?);
        assert!(view.getattr("decimal")?.is_none());
        assert!(view.getattr("binary64")?.is_none());
        let value = view.getattr("integer")?;
        assert!(value.is_exact_instance_of::<pyo3::types::PyInt>());
        assert!(value.eq(py.eval(c"1 - 2**136", None, None)?)?);
        Ok(())
    })
    .unwrap();
}

#[test]
fn decimal_operand_retains_the_coefficient_and_original_exponent() {
    Python::initialize();
    Python::attach(|py| -> PyResult<()> {
        let coefficient =
            core::data::ExactInteger::from(-12_345_678_901_234_567_890_123_456_789_000_i128);
        let operand = PyNumericOperand::from_native(core::formatting::NumericOperand::Decimal {
            coefficient: &coefficient,
            scale: i32::MIN,
        })?;
        let view = Bound::new(py, operand)?;
        assert!(view.getattr("kind")?.eq("decimal")?);
        assert!(view.getattr("integer")?.is_none());
        assert!(view.getattr("binary64")?.is_none());
        let value = view.getattr("decimal")?;
        let decimal = py.import("decimal")?.getattr("Decimal")?;
        assert!(value.is_instance(&decimal)?);
        let expected = decimal.call1(("-12345678901234567890123456789000E+2147483648",))?;
        assert!(value
            .call_method0("as_tuple")?
            .eq(expected.call_method0("as_tuple")?)?);
        Ok(())
    })
    .unwrap();
}
