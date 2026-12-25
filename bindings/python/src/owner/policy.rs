//! Decode literal owner policies before borrowing any mutable Python owner.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyString;

macro_rules! choice {
    ($name:ident, $native:ty, {$($literal:literal => $variant:path),+ $(,)?}) => {
        pub(super) fn $name(value: &str) -> PyResult<$native> {
            match value {
                $($literal => Ok($variant),)+
                _ => Err(PyValueError::new_err(concat!(
                    stringify!($name), " must be one of: ", $($literal, " ",)+
                ))),
            }
        }
    };
}

choice!(alignment, core::text::TextAlignment, {
    "start" => core::text::TextAlignment::Start,
    "center" => core::text::TextAlignment::Center,
    "end" => core::text::TextAlignment::End,
});
choice!(guide_role, core::guides::GuideTextRole, {
    "title" => core::guides::GuideTextRole::Title,
    "entry" => core::guides::GuideTextRole::Entry,
    "number" => core::guides::GuideTextRole::Number,
});
choice!(composition, core::guides::LegendComposition, {
    "combined" => core::guides::LegendComposition::Combined,
    "separate" => core::guides::LegendComposition::Separate,
});
choice!(canvas_legend, core::guides::CanvasLegendPolicy, {
    "per_plot" => core::guides::CanvasLegendPolicy::PerPlot,
    "shared" => core::guides::CanvasLegendPolicy::Shared,
    "hidden" => core::guides::CanvasLegendPolicy::Hidden,
});
choice!(legend_position, core::guides::LegendPosition, {
    "auto" => core::guides::LegendPosition::Auto,
    "inside_top_left" => core::guides::LegendPosition::InsideTopLeft,
    "inside_top" => core::guides::LegendPosition::InsideTop,
    "inside_top_right" => core::guides::LegendPosition::InsideTopRight,
    "inside_right_top" => core::guides::LegendPosition::InsideRightTop,
    "inside_right" => core::guides::LegendPosition::InsideRight,
    "inside_right_bottom" => core::guides::LegendPosition::InsideRightBottom,
    "inside_bottom_left" => core::guides::LegendPosition::InsideBottomLeft,
    "inside_bottom" => core::guides::LegendPosition::InsideBottom,
    "inside_bottom_right" => core::guides::LegendPosition::InsideBottomRight,
    "inside_left_top" => core::guides::LegendPosition::InsideLeftTop,
    "inside_left" => core::guides::LegendPosition::InsideLeft,
    "inside_left_bottom" => core::guides::LegendPosition::InsideLeftBottom,
    "outside_right_top" => core::guides::LegendPosition::OutsideRightTop,
    "outside_right" => core::guides::LegendPosition::OutsideRight,
    "outside_right_bottom" => core::guides::LegendPosition::OutsideRightBottom,
    "outside_top_left" => core::guides::LegendPosition::OutsideTopLeft,
    "outside_top" => core::guides::LegendPosition::OutsideTop,
    "outside_top_right" => core::guides::LegendPosition::OutsideTopRight,
    "outside_bottom_left" => core::guides::LegendPosition::OutsideBottomLeft,
    "outside_bottom" => core::guides::LegendPosition::OutsideBottom,
    "outside_bottom_right" => core::guides::LegendPosition::OutsideBottomRight,
    "outside_left_top" => core::guides::LegendPosition::OutsideLeftTop,
    "outside_left" => core::guides::LegendPosition::OutsideLeft,
    "outside_left_bottom" => core::guides::LegendPosition::OutsideLeftBottom,
});
pub(super) use crate::values::policy::line_pattern;
choice!(raw_overlay, core::plots::RawOverlay, {
    "hidden" => core::plots::RawOverlay::Hidden,
    "points" => core::plots::RawOverlay::Points,
    "jittered" => core::plots::RawOverlay::Jittered,
});
choice!(spacing, core::plots::BarSpacing, {
    "comfort" => core::plots::BarSpacing::Comfort,
    "compact" => core::plots::BarSpacing::Compact,
});
choice!(histogram_stat, core::stats::HistogramStat, {
    "count" => core::stats::HistogramStat::Count,
    "frequency" => core::stats::HistogramStat::Frequency,
    "percent" => core::stats::HistogramStat::Percent,
    "probability" => core::stats::HistogramStat::Probability,
    "density" => core::stats::HistogramStat::Density,
});
choice!(qq_line, core::plots::QqLine, {
    "quartiles" => core::plots::QqLine::Quartiles,
    "identity" => core::plots::QqLine::Identity,
    "hidden" => core::plots::QqLine::Hidden,
});
choice!(regression_band, core::stats::RegressionBand, {
    "pointwise_mean_95" => core::stats::RegressionBand::PointwiseMean95,
    "hidden" => core::stats::RegressionBand::Hidden,
});
choice!(line_path_style, core::plots::LinePathStyle, {
    "neutral" => core::plots::LinePathStyle::Neutral,
    "hue" => core::plots::LinePathStyle::Hue,
});
choice!(gaps, core::plots::GapPolicy, {
    "family_default" => core::plots::GapPolicy::FamilyDefault,
    "break" => core::plots::GapPolicy::Break,
    "connect" => core::plots::GapPolicy::Connect,
});
choice!(step_where, core::plots::StepWhere, {
    "pre" => core::plots::StepWhere::Pre,
    "post" => core::plots::StepWhere::Post,
    "mid" => core::plots::StepWhere::Mid,
});
choice!(orientation, core::coordinates::Orientation, {
    "vertical" => core::coordinates::Orientation::Vertical,
    "horizontal" => core::coordinates::Orientation::Horizontal,
});
choice!(fill_interpolate, core::plots::FillInterpolate, {
    "linear" => core::plots::FillInterpolate::Linear,
    "step_pre" => core::plots::FillInterpolate::StepPre,
    "step_post" => core::plots::FillInterpolate::StepPost,
    "step_mid" => core::plots::FillInterpolate::StepMid,
});

pub(super) fn fill_condition(value: &str) -> PyResult<core::plots::FillCondition> {
    match value {
        "above" => Ok(core::plots::FillCondition::Above),
        "below" => Ok(core::plots::FillCondition::Below),
        _ => Err(PyValueError::new_err(format!(
            "fill_between condition must be 'above' or 'below', got {value:?}"
        ))),
    }
}
choice!(endpoints, core::plots::LabelEndpoints, {
    "none" => core::plots::LabelEndpoints::None,
    "first" => core::plots::LabelEndpoints::First,
    "last" => core::plots::LabelEndpoints::Last,
    "both" => core::plots::LabelEndpoints::Both,
});
choice!(canvas_categories, core::layout::CanvasCategoryLabels, {
    "every_plot" => core::layout::CanvasCategoryLabels::EveryPlot,
    "first_column_per_row" => core::layout::CanvasCategoryLabels::FirstColumnPerRow,
});

pub(super) fn legend(
    policy: &str,
    position: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<core::guides::LegendPolicy> {
    if policy != "visible" && !position.is(unset) {
        return Err(PyTypeError::new_err(
            "only a visible legend accepts position",
        ));
    }
    match policy {
        "automatic" => Ok(core::guides::LegendPolicy::Automatic),
        "hidden" => Ok(core::guides::LegendPolicy::Hidden),
        "visible" => Ok(core::guides::LegendPolicy::Visible(if position.is(unset) {
            core::guides::LegendPosition::Auto
        } else {
            legend_position(position.extract()?)?
        })),
        _ => Err(PyValueError::new_err(
            "legend policy must be 'automatic', 'hidden', or 'visible'",
        )),
    }
}

pub(super) fn category_order(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::coordinates::CategoryOrder> {
    if value.is_instance_of::<PyString>() {
        match value.extract::<&str>()? {
            "observed" => Ok(core::coordinates::CategoryOrder::Observed),
            "value_ascending" => Ok(core::coordinates::CategoryOrder::Value(
                core::coordinates::ValueSort::Ascending,
            )),
            "value_descending" => Ok(core::coordinates::CategoryOrder::Value(
                core::coordinates::ValueSort::Descending,
            )),
            _ => Err(PyValueError::new_err("invalid category ordering policy")),
        }
    } else {
        Ok(core::coordinates::CategoryOrder::Explicit(value.extract()?))
    }
}

pub(crate) fn category_labels(
    every: usize,
    offset: usize,
    endpoints: &str,
) -> PyResult<core::coordinates::CategoryLabelSelection> {
    Ok(core::coordinates::CategoryLabelSelection::every(every)
        .and_then(|value| value.offset(offset))
        .map_err(crate::native_error)?
        .endpoints(self::endpoints(endpoints)?))
}

pub(super) fn size_unit(value: &str) -> PyResult<core::layout::SizeUnit> {
    use core::layout::SizeUnit;
    match value {
        "in" => Ok(SizeUnit::Inch),
        "cm" => Ok(SizeUnit::Centimeter),
        "mm" => Ok(SizeUnit::Millimeter),
        "pt" => Ok(SizeUnit::Point),
        _ => Err(pyo3::exceptions::PyValueError::new_err(
            "physical size unit must be 'in', 'cm', 'mm' or 'pt'",
        )),
    }
}

pub(super) fn size_request(
    py: Python<'_>,
    request: Option<core::layout::SizeRequest>,
) -> PyResult<Option<Py<pyo3::types::PyDict>>> {
    use core::layout::SizeRequest;
    use pyo3::types::{PyDict, PyDictMethods};
    let Some(request) = request else {
        return Ok(None);
    };
    let fields = PyDict::new(py);
    match request {
        SizeRequest::Width(w) => fields.set_item("width", w)?,
        SizeRequest::Height(h) => fields.set_item("height", h)?,
        SizeRequest::MaxWidth(w) => fields.set_item("max_width", w)?,
        SizeRequest::Size(w, h) => {
            fields.set_item("width", w)?;
            fields.set_item("height", h)?;
        }
        SizeRequest::Physical(page) => {
            fields.set_item("width", page.width())?;
            fields.set_item("height", page.height())?;
            fields.set_item("unit", crate::output::size_unit_name(page.unit()))?;
        }
    }
    Ok(Some(fields.unbind()))
}

choice!(stack_alignment, core::plots::StackAlignment, {
    "exact" => core::plots::StackAlignment::Exact,
    "interpolate" => core::plots::StackAlignment::Interpolate,
    "union_support" => core::plots::StackAlignment::UnionSupport,
});
choice!(stack_baseline, core::plots::StackBaseline, {
    "zero" => core::plots::StackBaseline::Zero,
    "sym" => core::plots::StackBaseline::Sym,
    "wiggle" => core::plots::StackBaseline::Wiggle,
    "weighted_wiggle" => core::plots::StackBaseline::WeightedWiggle,
});
choice!(stack_normalization, core::plots::StackNorm, {
    "none" => core::plots::StackNorm::None,
    "total" => core::plots::StackNorm::Total,
    "sign" => core::plots::StackNorm::Sign,
});
