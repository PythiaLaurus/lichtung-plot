//! Supplied geometry with independent component domains and one retained source.

use lichtung_plot::{self as core, kind, Plot};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use super::array::Role;
use super::binding;
use super::columns::{self, Scalar};
use super::families::{self, HistogramArgs, RaincloudArgs};
use super::{Config, InputRoots, Origin, Prepared};

fn complete(values: &[(&str, &Bound<'_, PyAny>)], unset: &Bound<'_, PyAny>) -> PyResult<()> {
    for (name, value) in values {
        if value.is(unset) {
            return Err(PyTypeError::new_err(format!(
                "complete geometry requires {name}"
            )));
        }
    }
    families::required(values)
}

fn optional_component(
    name: &str,
    fields: &[(&str, &Bound<'_, PyAny>)],
    data: Option<&Bound<'_, PyAny>>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let supplied = fields
        .iter()
        .any(|(_, value)| families::present(value, unset));
    if supplied {
        complete(fields, unset)?;
    } else if data.is_some_and(|data| !data.is_none()) {
        return Err(PyTypeError::new_err(format!(
            "{name} source requires its component columns"
        )));
    }
    Ok(supplied)
}

#[expect(
    clippy::too_many_lines,
    reason = "sample and supplied-bin modes share one presence decision and component binding"
)]
pub(crate) fn histogram(
    data: Option<&Bound<'_, PyAny>>,
    args: HistogramArgs<'_, '_>,
) -> PyResult<Prepared<kind::Histogram>> {
    let bins = [
        ("bin_lower", args.bin_lower),
        ("bin_upper", args.bin_upper),
        ("bin_height", args.bin_height),
    ];
    let has_kde = optional_component(
        "KDE",
        &[("kde_x", args.kde_x), ("kde_y", args.kde_y)],
        args.kde_data,
        args.unset,
    )?;
    let has_rug = optional_component(
        "rug",
        &[
            ("rug_x", args.rug_x),
            ("rug_baseline", args.rug_baseline),
            ("rug_top", args.rug_top),
        ],
        args.rug_data,
        args.unset,
    )?;
    let geometry = bins
        .iter()
        .any(|(_, value)| families::present(value, args.unset))
        || families::present(args.decade_widths, args.unset)
        || has_kde
        || has_rug
        || args.bin_stat.is_some()
        || args.value_dimension.is_some()
        || args.height_dimension.is_some();
    let samples = families::present(args.samples, args.unset);
    if samples == geometry {
        return Err(PyTypeError::new_err(
            "supply samples or supplied histogram bins, exclusively",
        ));
    }
    if samples {
        families::required(&[("samples", args.samples)])?;
        let (source, mut roots) = families::context(data)?;
        let polars = columns::polars_route(source.as_ref(), &[args.samples])?;
        let mut aliases = Vec::new();
        let samples = Scalar::prepare(
            source.as_ref(),
            args.samples,
            Role::Numeric,
            "samples",
            &mut roots,
            &mut aliases,
        )?
        .numeric("samples")?;
        let config = if data.is_none_or(Bound::is_none) && binding::flat_native(args.samples)? {
            Config {
                native: Plot::histogram(core::plots::HistogramInput::samples(samples)),
                origin: Origin::Core,
            }
        } else if polars {
            families::from_pl(pl::Histogram::new(samples).map_err(super::pl_error)?)
        } else {
            families::from_nd(nd::Histogram::new(samples).map_err(super::nd_error)?)
        };
        if let Some(source) = &source {
            source.verify()?;
        }
        return Ok(families::finish(config, roots, aliases));
    }

    complete(&bins, args.unset)?;
    let stat = args
        .bin_stat
        .ok_or_else(|| PyTypeError::new_err("supplied bins require bin_stat"))?;
    let (source, mut roots) = families::context(data)?;
    let (kde_source, mut kde_roots) = families::context(args.kde_data)?;
    let (rug_source, mut rug_roots) = families::context(args.rug_data)?;
    let polars = columns::polars_route(
        source.as_ref(),
        &[
            args.bin_lower,
            args.bin_upper,
            args.bin_height,
            args.decade_widths,
        ],
    )?;
    let mut aliases = Vec::new();
    macro_rules! numeric {
        ($source:expr, $roots:expr, $field:ident, $role:expr) => {
            Scalar::prepare(
                $source,
                args.$field,
                Role::Numeric,
                $role,
                $roots,
                &mut aliases,
            )?
            .numeric(stringify!($field))?
        };
    }
    let bin_lower = numeric!(source.as_ref(), &mut roots, bin_lower, "bin_lower");
    let bin_upper = numeric!(source.as_ref(), &mut roots, bin_upper, "bin_upper");
    let bin_height = numeric!(source.as_ref(), &mut roots, bin_height, stat.name());
    let widths = if families::present(args.decade_widths, args.unset) {
        families::required(&[("decade_widths", args.decade_widths)])?;
        Some(numeric!(
            source.as_ref(),
            &mut roots,
            decade_widths,
            "decade_widths"
        ))
    } else {
        None
    };
    let kde = if has_kde {
        Some((
            numeric!(kde_source.as_ref(), &mut kde_roots, kde_x, "kde_x"),
            numeric!(kde_source.as_ref(), &mut kde_roots, kde_y, "kde_y"),
        ))
    } else {
        None
    };
    let rug = if has_rug {
        Some((
            numeric!(rug_source.as_ref(), &mut rug_roots, rug_x, "value"),
            numeric!(
                rug_source.as_ref(),
                &mut rug_roots,
                rug_baseline,
                "rug_baseline"
            ),
            numeric!(rug_source.as_ref(), &mut rug_roots, rug_top, "rug_top"),
        ))
    } else {
        None
    };
    macro_rules! bound_geometry {
        ($adapter:ident, $error:path, $finish:path) => {{
            let mut plot = $adapter::Histogram::geometry(bin_lower, bin_upper, bin_height, stat)
                .map_err($error)?;
            if let Some(widths) = widths {
                plot = plot.decade_widths(widths).map_err($error)?;
            }
            if let Some((x, y)) = kde {
                plot = plot.kde(x, y).map_err($error)?;
            }
            if let Some((x, baseline, top)) = rug {
                plot = plot.rug(x, baseline, top).map_err($error)?;
            }
            if let Some(name) = args.value_dimension {
                plot = plot.value_dimension(name).map_err($error)?;
            }
            if let Some(name) = args.height_dimension {
                plot = plot.height_dimension(name).map_err($error)?;
            }
            $finish(plot)
        }};
    }
    let config = if polars {
        bound_geometry!(pl, super::pl_error, families::from_pl)
    } else {
        bound_geometry!(nd, super::nd_error, families::from_nd)
    };
    for source in [&source, &kde_source, &rug_source].into_iter().flatten() {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

#[expect(
    clippy::too_many_lines,
    reason = "complete sample/hue geometry forms keep all domains explicit"
)]
pub(crate) fn raincloud(
    data: Option<&Bound<'_, PyAny>>,
    args: RaincloudArgs<'_, '_>,
) -> PyResult<Prepared<kind::Raincloud>> {
    let fields = [
        ("q1", args.q1),
        ("median", args.median),
        ("q3", args.q3),
        ("density_category", args.density_category),
        ("density_y", args.density_y),
        ("normalized_width", args.normalized_width),
        ("point_category", args.point_category),
        ("point_y", args.point_y),
        ("normalized_strip", args.normalized_strip),
    ];
    let geometry = fields
        .iter()
        .any(|(_, value)| families::present(value, args.unset));
    let hues = [args.hue, args.density_hue, args.point_hue]
        .map(|value| value.filter(|value| !value.is_none()));
    if !geometry {
        if hues.iter().any(Option::is_some)
            || args.density_data.is_some_and(|data| !data.is_none())
            || args.point_data.is_some_and(|data| !data.is_none())
        {
            return Err(PyTypeError::new_err(
                "geometry hue and auxiliary sources exclude sample forms",
            ));
        }
        return super::wide::raincloud_samples(data, &args);
    }
    if families::present(args.value, args.unset)
        || args.by_column_name
        || args.numeric_only
        || args.series.is_some_and(|value| !value.is_none())
    {
        return Err(PyTypeError::new_err(
            "complete raincloud geometry excludes sample inputs and modes",
        ));
    }
    complete(&fields, args.unset)?;
    complete(&[("category", args.category)], args.unset)?;
    let hue_count = hues.iter().filter(|value| value.is_some()).count();
    if hue_count != 0 && hue_count != 3 {
        return Err(PyTypeError::new_err(
            "geometry hue requires hue, density_hue and point_hue together",
        ));
    }
    let (source, mut roots) = families::context(data)?;
    let (density_source, mut density_roots) = families::context(args.density_data)?;
    let (point_source, mut point_roots) = families::context(args.point_data)?;
    let polars = columns::polars_route(
        source.as_ref(),
        &[args.category, args.q1, args.median, args.q3],
    )?;
    let mut aliases = Vec::new();
    macro_rules! column {
        ($source:expr, $roots:expr, $field:ident, $role:ident) => {
            Scalar::prepare(
                $source,
                args.$field,
                Role::$role,
                stringify!($field),
                $roots,
                &mut aliases,
            )?
        };
    }
    let category = columns::axis(
        source.as_ref(),
        args.category,
        "category",
        &mut roots,
        &mut aliases,
    )?;
    let hue = hues[0]
        .map(|value| {
            Scalar::prepare(
                source.as_ref(),
                value,
                Role::Category,
                "hue",
                &mut roots,
                &mut aliases,
            )
        })
        .transpose()?;
    let q1 = column!(source.as_ref(), &mut roots, q1, Numeric).numeric("q1")?;
    let median = column!(source.as_ref(), &mut roots, median, Numeric).numeric("median")?;
    let q3 = column!(source.as_ref(), &mut roots, q3, Numeric).numeric("q3")?;
    let density_category = columns::axis(
        density_source.as_ref(),
        args.density_category,
        "density_category",
        &mut density_roots,
        &mut aliases,
    )?;
    let density_hue = hues[1]
        .map(|value| {
            Scalar::prepare(
                density_source.as_ref(),
                value,
                Role::Category,
                "density_hue",
                &mut density_roots,
                &mut aliases,
            )?
            .category("density_hue")
        })
        .transpose()?;
    let density_y = column!(
        density_source.as_ref(),
        &mut density_roots,
        density_y,
        Numeric
    )
    .numeric("density_y")?;
    let normalized_width = column!(
        density_source.as_ref(),
        &mut density_roots,
        normalized_width,
        Numeric
    )
    .numeric("normalized_width")?;
    let point_category = columns::axis(
        point_source.as_ref(),
        args.point_category,
        "point_category",
        &mut point_roots,
        &mut aliases,
    )?;
    let point_hue = hues[2]
        .map(|value| {
            Scalar::prepare(
                point_source.as_ref(),
                value,
                Role::Category,
                "point_hue",
                &mut point_roots,
                &mut aliases,
            )?
            .category("point_hue")
        })
        .transpose()?;
    let point_y = column!(point_source.as_ref(), &mut point_roots, point_y, Numeric);
    let normalized_strip = column!(
        point_source.as_ref(),
        &mut point_roots,
        normalized_strip,
        Numeric
    )
    .numeric("normalized_strip")?;
    let category_dimension = if category.name().trim().is_empty() {
        "category"
    } else {
        category.name()
    }
    .to_owned();
    let value_dimension = point_y.dimension("value");
    let hue_dimension = hue.as_ref().map(|hue| hue.dimension("hue"));
    let hue = hue.map(|hue| hue.category("hue")).transpose()?;
    let point_y = point_y.numeric("point_y")?;
    let config = match (hue, density_hue, point_hue, hue_dimension) {
        (Some(hue), Some(density_hue), Some(point_hue), Some(hue_dimension)) => {
            if polars {
                families::from_pl(
                    pl::Raincloud::geometry_with_hue(
                        category,
                        hue,
                        q1,
                        median,
                        q3,
                        density_category,
                        density_hue,
                        density_y,
                        normalized_width,
                        point_category,
                        point_hue,
                        point_y,
                        normalized_strip,
                        category_dimension,
                        value_dimension,
                        hue_dimension,
                    )
                    .map_err(super::pl_error)?,
                )
            } else {
                families::from_nd(
                    nd::Raincloud::geometry_with_hue(
                        category,
                        hue,
                        q1,
                        median,
                        q3,
                        density_category,
                        density_hue,
                        density_y,
                        normalized_width,
                        point_category,
                        point_hue,
                        point_y,
                        normalized_strip,
                        category_dimension,
                        value_dimension,
                        hue_dimension,
                    )
                    .map_err(super::nd_error)?,
                )
            }
        }
        (None, None, None, None) => {
            if polars {
                families::from_pl(
                    pl::Raincloud::geometry(
                        category,
                        q1,
                        median,
                        q3,
                        density_category,
                        density_y,
                        normalized_width,
                        point_category,
                        point_y,
                        normalized_strip,
                        category_dimension,
                        value_dimension,
                    )
                    .map_err(super::pl_error)?,
                )
            } else {
                families::from_nd(
                    nd::Raincloud::geometry(
                        category,
                        q1,
                        median,
                        q3,
                        density_category,
                        density_y,
                        normalized_width,
                        point_category,
                        point_y,
                        normalized_strip,
                        category_dimension,
                        value_dimension,
                    )
                    .map_err(super::nd_error)?,
                )
            }
        }
        _ => unreachable!("complete hue combination was checked before lookup"),
    };
    for source in [&source, &density_source, &point_source]
        .into_iter()
        .flatten()
    {
        source.verify()?;
    }
    Ok(families::finish(config, roots, aliases))
}

pub(super) fn raincloud_roots(
    py: Python<'_>,
    geometry: &core::plots::RaincloudGeometry,
) -> PyResult<InputRoots> {
    let mut roots = InputRoots::default();
    for column in geometry.label_columns() {
        if let Some(field) = column.field_key() {
            roots.field_keys.insert(
                column.name().to_owned(),
                std::sync::Arc::new((field.clone(), column.original_name().to_owned())),
            );
        }
        if let core::data::KeyValues::Raw(keys) = column.key_values() {
            for (slot, (token, key)) in column.iter().zip(keys.iter()).enumerate() {
                if let (Some(token), Some(key)) = (token, key) {
                    if !roots.field_keys.contains_key(token) {
                        let display = crate::values::data::key_display(py, &keys, slot, key)?;
                        roots.field_keys.insert(
                            token.to_owned(),
                            std::sync::Arc::new((key.clone(), display)),
                        );
                    }
                }
            }
        }
    }
    Ok(roots)
}

pub(crate) fn owned_raincloud(
    py: Python<'_>,
    geometry: &core::plots::RaincloudGeometry,
) -> PyResult<Prepared<kind::Raincloud>> {
    Ok(families::finish(
        Config {
            native: Plot::raincloud(core::plots::RaincloudInput::geometry(geometry.clone())),
            origin: Origin::Core,
        },
        raincloud_roots(py, geometry)?,
        Vec::new(),
    ))
}

pub(crate) fn owned_boxplot_summary(summary: &core::plots::BoxSummary) -> Prepared<kind::Boxplot> {
    families::finish(
        Config {
            native: Plot::boxplot_summary(summary.clone()),
            origin: Origin::Core,
        },
        InputRoots::default(),
        Vec::new(),
    )
}

pub(crate) fn owned_boxenplot_summary(
    summary: &core::plots::LetterValues,
) -> Prepared<kind::Boxenplot> {
    families::finish(
        Config {
            native: Plot::boxenplot_summary(summary.clone()),
            origin: Origin::Core,
        },
        InputRoots::default(),
        Vec::new(),
    )
}

pub(crate) fn owned_violin_curves(
    profiles: &core::plots::DensityProfiles,
) -> Prepared<kind::Violin> {
    families::finish(
        Config {
            native: Plot::violin_curves(profiles.clone()),
            origin: Origin::Core,
        },
        InputRoots::default(),
        Vec::new(),
    )
}

pub(crate) fn owned_ridgeline_curves(
    profiles: &core::plots::DensityProfiles,
) -> Prepared<kind::Ridgeline> {
    families::finish(
        Config {
            native: Plot::ridgeline_curves(profiles.clone()),
            origin: Origin::Core,
        },
        InputRoots::default(),
        Vec::new(),
    )
}

pub(crate) fn composite_precomputed_kde(
    config: &Config<kind::Histogram>,
    roots: &InputRoots,
    data: Option<&Bound<'_, PyAny>>,
    x: &Bound<'_, PyAny>,
    y: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Histogram>> {
    families::required(&[("KDE x", x), ("KDE y", y)])?;
    let roots = roots.stage(x.py())?;
    let (source, mut auxiliary_roots) = families::context(data)?;
    let mut aliases = Vec::new();
    let x = Scalar::prepare(
        source.as_ref(),
        x,
        Role::Numeric,
        "KDE x",
        &mut auxiliary_roots,
        &mut aliases,
    )?
    .numeric("KDE x")?;
    let y = Scalar::prepare(
        source.as_ref(),
        y,
        Role::Numeric,
        "KDE y",
        &mut auxiliary_roots,
        &mut aliases,
    )?
    .numeric("KDE y")?;
    if let Some(source) = &source {
        source.verify()?;
    }
    let config = match &config.origin {
        Origin::Core => config.clone().map_native(|native| {
            native.composite(core::plots::HistogramComposite::KdeAndRug(
                core::plots::HistogramKde::Precomputed { x, y },
            ))
        }),
        Origin::Nd(metadata) => families::from_nd(
            nd::Histogram::from_parts(config.native.clone(), metadata.clone())
                .composite_precomputed_kde(x, y)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => families::from_pl(
            pl::Histogram::from_parts(config.native.clone(), metadata.clone())
                .composite_precomputed_kde(x, y)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(families::finish(config, roots, aliases))
}
