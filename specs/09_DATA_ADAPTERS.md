# Data Adapter Contracts

## Native Identity And Package Boundary

`lichtung-plot-ndarray` and `lichtung-plot-polars` are independent consumers of
the public standalone renderer. The core never depends on either adapter,
including through development dependencies. Neither adapter depends on the other.
They own lookup, conversion, origin metadata and configuration forwarding, not
another renderer, statistical model, runtime, network or asset provisioner.

A measured binding delegates to the [scientific measurement contract](10_SCIENTIFIC_UNITS.md).
Keep the original unit on its field when projecting or gathering rows. Rebinding
checks actual unit metadata and keeps the physical references of authored
settings. The target is independent of the replacement source.

Both adapters re-export native roots and functional modules at their canonical
relative paths, including descendants of `kind` and `stats`. Every native value
retains its original definition, methods, bounds, errors and usage after only a
crate-prefix substitution. Plot, Canvas, Theme, Output, Error and Result remain
root values; Bounds and AxisValues are in `data`, and supplied plot inputs and
native layers are in `plots` and `elements`. Adapter-specific bindings and inputs
are in `binding`; adapter layer and significance producers extend `elements`.
The construction-default and explicit theme slots belong to the native Plot; adapter
constructors capture the same Rust scope and source restoration retains both.
Adapter theme setters and getters forward the same native values. The
native API is re-exported by functional responsibility; future name collisions
require a coordinated API decision, never silently shadowing the native item.

A caller needs only its chosen adapter as a direct renderer dependency. With one
compatible resolved core package, both adapter paths name identical native types;
their PlotAdapter and AdapterError types remain distinct. Different core versions
or sources can instead produce distinct types. Compatible versioned local core
dependencies and the root lockfile preserve the shared package here. Adapter
archives contain their own source/dependency declarations, not embedded core
sources. Joint Cargo archive verification does not merge packages or authorize
publication.

## Family Frontends And Ownership

Each adapter exports root aliases for all scientific families, `Table`,
`MappedMarginal` and `MappedMatrix`. Each alias names its actual
`PlotAdapter<'source, kind::Family>`. `Family::new(...)` and
`Family::from_data(source, ...)` return the same exact-family frontend as standard
`Result<Self, AdapterError>`. `new` snapshots direct inputs without installing an
implicit table; `from_data` additionally retains a read-only source for subsequent
name/index lookup and may mix selectors and direct inputs. Direct input lifetimes
do not unnecessarily become the completed frontend's lifetime.
LinePath's ordinary `new(x,y)` and `from_data(source,x,y)` bind only coordinates.
Its `grouped` and `grouped_from_data` modes additionally bind the actual path
key. Both modes retain the same source order and exact-family frontend.
Beeswarm's `new(category,value)` and `from_data(source,category,value)`
use the theme point appearance. Its `colored` and `colored_from_data`
accept either a complete native Color or a numeric variable, with selectors
resolved only for the latter.

Each binding resolves and snapshots its own inputs at that call. It does not
materialize unused columns, render, defer the first error, clone a complete table,
join indexes or fall back from a missing field to a literal. Clone preserves
native configuration and safely shares the read-only context. Conversion
`From<PlotAdapter<K>> for Plot<K>` moves the already-owned native plot, preserves
its family and ends lookup without rendering or scientific preparation. Direct
inputs may expire after binding; retained sources may be edited/dropped after
handoff, subject to other live borrows. Frozen Output never reopens a source.

Each adapter exports the core `InsetOptions` at its root and forwards
`PlotAdapter::inset(child, rect) -> Result<Self>` and
`PlotAdapter::inset_with(child, rect, InsetOptions) -> Result<Self>` to the
same native `Plot::inset`/`Plot::inset_with` snapshots, preserving the parent
adapter's family, source lookup and binding metadata. For every exact adapter family, owned
`From<PlotAdapter<K>> for Plot<kind::Any>` erases and moves the native plot,
ending lookup and discarding metadata like the existing exact conversion or
`erase()`, while borrowed `From<&PlotAdapter<K>> for Plot<kind::Any>` clones the
native configuration without consuming the adapter or ending its lookup. Native
`Plot::inset(child, rect)`, `Plot::inset_with(child, rect, options)` and
parent adapter `inset`/`inset_with` therefore accept owned or borrowed exact-family
adapter children directly, alongside native plots, without manual `erase()` or
`into_parts()` calls. Core inset validation, snapshots, source-window and connector
options, original row identities, element editing and prefixed paths remain unchanged.

Each adapter also exports its own opaque `BindingMetadata<K>`.
`into_parts()` moves out the exact-family `(Plot<K>, BindingMetadata<K>)` pair
and releases lookup while preserving existing alignment, expansion/grid origins
and label/facet policy caches. Metadata has no source, Plot, schema or foreign
borrow; actual family values naturally support Clone + Send + Sync + 'static.
This does not make an ndarray adapter containing an Rc context Send.

`PlotAdapter::from_parts(plot, metadata)` restores a source-free adapter.
`from_parts_with_data(plot, metadata, source)` installs that adapter's ordinary
lookup source without refreshing old bindings: ndarray retains its existing
fallible source-structure validation; Polars restoration is infallible. Neither
restoration preflights scientific data, requires the new source height to equal
old plot slots, or validates same-family version identity. Later bindings retain
their existing alignment/domain/shape checks. The family marker rejects
cross-family pairing; callers must keep matching Plot/metadata versions together.
Complete labels/facet replacement still uses the ordinary adapter methods.
Existing `.into()` and `erase()` intentionally discard metadata as well as lookup.

There is no public conversion-function catalog, general source framework, data-role
wrapper, selector DSL, `data(source)` factory, `build`, `into_native`, Deref escape
or adapter Canvas. The two borrowed `ColumnProjection` descriptors below are narrow
exceptions for importing selected columns with their original coordinate/name
authority; they do not introduce another scientific representation.
Sealed input protocols exist only for well-formed public signatures; callers pass
ordinary supported views, tuples, selections and native policies without importing
or implementing those traits. Production modules remain private.

Canvas and concrete application consumers still take native Plot values. Explicit
`.into()` works, including inferred `panel(row, column, adapted.into())` with the
current native signature; an annotated native intermediate is also valid. This is
not automatic argument coercion. Already-native values cross adapter paths without
conversion. No new core acceptance protocol or extension-trait import is required.
`erase` releases lookup and returns native `Plot<kind::Any>`, which remains
ineligible for exact-family Canvas insertion.

### Fixed Constructor And Scientific Modes

The following arguments apply to `new`; `from_data` adds the source first. Each
additional semantic mode also has an `_from_data` form and returns the same family.
No sample/estimate, axis, grid/record or omitted-coordinate meaning is inferred
from lengths or a similar upstream plotting signature.

| Family | Arguments | Additional meaning/modes |
| --- | --- | --- |
| Scatter | x, y-or-ys | Actual numeric coordinates; explicit indexed modes. |
| Histogram | samples | Native samples with optional numeric mass weights; geometry binds supplied bins and optional KDE/rug columns. |
| Density | value (samples) or x, density (curve) | Native sample density with built-in kernel, bandwidth and adjustment readback, or supplied `(x, density)` curves without re-estimation. |
| Ecdf | samples | Native empirical CDF with optional mass weights; `normalization`, `complementary`, `tail` and `stat` configure the denominator, endpoint convention and vertical statistic, with `get_tail`, `get_complementary`, `get_stat` and `get_normalization` readback. |
| Qq | value | Native sample/reference policies. |
| PointInterval | category, estimate, lower, upper (or `levels` / `levels_columns` / `levels_long_from_data`) | Required supplied single bounds (`Bounds`) or multi-level `IntervalBands`; explicit status is separate. |
| Errorbar | x, y, arms (`new`/`from_data`, `horizontal`/`horizontal_from_data`, `vertical`/`vertical_from_data`, `both`/`both_from_data`) | Standalone 2D Cartesian errorbar family with reusable `ErrorArms`/`RangeErrors` (and adapter `ErrorArmsSpec`/`RangeErrorsSpec` for source columns, scalars, and Boolean limit flags), single composite `DataRole::ErrorArms` readback, `center`/`caps`/`arm_order`/`arm_*`/`cap_width`, and shared or per-axis `interval_selection_on`/`interval_selection_mask_on`. |
| Line | x, y-or-ys | Native sorted numeric lines; `band(lower, upper)`, multi-level `band_levels` / `band_levels_columns` / `band_levels_from_data` / `band_levels_long` / ndarray `band_levels_arrays`, independent PointLayer, and optional shared connection template between adjacent retained endpoints. |
| Area | x, value | Filled curve-to-baseline region (`ElementRole::Area`) with shared `Baseline` (default constant `0.0` or bound values column), `FillInterpolate` (`Linear`, `StepPre`, `StepPost`, `StepMid`), and `Orientation`. |
| Ribbon | x, lower, upper | Ordered filled envelope (`lower <= upper`, no center, `ElementRole::Band`) with optional aligned boolean `where_true(mask)`, `FillInterpolate`, and `Orientation`. |
| FillBetween | x, first, second | Filled region between two crossing curves (`ElementRole::Area`) with optional `FillCondition::{Above, Below, Mask}`, `FillInterpolate`, and `Orientation`. |
| Step | x, y | Ordered observation step series (`StepWhere::{Pre, Post, Mid}`, default `Post`) over numeric, temporal, or categorical x (`Mid` requires an interpolable x axis); markers default hidden. |
| PartialDependence | grid, individual and individual_ids or average | `individual(grid, ice, ids)` accepts a matrix. `individual_from_data(source, ids, columns, grid)` binds ordered ICE columns. `average_from_data(source, grid, mean)` uses a supplied population alone. Attach independent tables with `with_average_from_data` and `rug_values_from_data`. See the [rendering contract](02_RENDERING_CONTRACT.md) for units and reduction rules. |
| SummaryLine | x, value | Native grouped repeated-observation summary series reusing `Stat::summary` with `statistic`, single- or multi-level `interval`, case or exact frequency `weights`, `sampling_units`, `omit_null`, `output_unit`, and `stat_result`/`stat_result_group` readback. |
| Trajectory | x, y, group | Constructor-owned group; explicit numeric-x/categorical-x constructors resolve ambiguous inputs. |
| LinePath | x, y, group | Numeric x and original source-order paths; optional shared connection template between adjacent retained endpoints. |
| Stairs | edges, values (or `indexed(values)`) | `n + 1` strictly monotonic numeric or exact temporal edges paired with `n` supplied heights, optional shared `Baseline`, `fill`, `close_chord`, and `Orientation`. |
| Stem | position, value | Two-dimensional stem/lollipop plot accepting categorical, key, numeric, or temporal positions; `baseline` (`constant` or bound `values`, default true zero), `head` (`circle` or `none`), and `orientation` (`vertical` or `horizontal`) with readback. |
| Rugplot | value | Standalone one-dimensional marginal rugplot accepting numeric, temporal, categorical, or raw-key observations; `side` (`bottom`, `top`, `left`, `right`), `length` (theme `sampled_rug_height` or `RelativeSpacing` in `[0, 1]`), and `baseline` (`Edge` or finite `Coordinate`) with readback. |
| Strip | category, value | Individual-observation strip plot accepting categorical, key, numeric, or temporal positions; default `identity` placement with shared `Position` (`jitter`, `dodge`, `jitter_dodge`, `nudge`, `swarm`), `native_scale`, `orientation` (`vertical` or `horizontal`), and shared observation point channels. |
| Eventplot | time (or `sets`) | Flat single- or multi-lane (`lane`) event raster or independent ragged keyed `sets` (preserving empty lanes, original keys, and duplicate timestamps); independent per-lane `line_offsets` and `line_lengths` (`DataRole::LineOffsets`, `DataRole::LineLengths`), `orientation` (`horizontal` default or `vertical`), and style `length` with readback. |
| Indicator | scalar value with optional reference, or supplied delta | Both adapters expose `Indicator::value(v)?.delta(r, Delta::Relative)`, `delta_value(d, kind)?`, `from_values` / `from_data` and exact `from_integers` / `from_integer_data`. Column constructors require an `IndicatorReduction`. |
| Dotplot | value (or `bins(centers, counts)`, `bin_edges(edges, counts)`, `quantile_dots(probabilities, values)`) | Standalone binned dotplot (`dotdensity` / `histodot`, `bin_scope`, exact integer frequency weights/counts) and equal-probability quantile dotplot (`.quantiles(k)?` or supplied midpoints, `QuantileDotLayout::{Stack, Weave, Swarm}`), with `stack_direction`, `dot_size`, `stack_ratio`, `orientation`, and `position`. |
| Timeline | start, end (or `durations(start, duration)`) | Horizontal interval spans (`DataRole::Start`, mutually exclusive `DataRole::End` or `DataRole::Duration`) with optional categorical `lane` (`DataRole::Lane`) and `overlap` (`overlay` default or per-lane isolated `pack`), or mutually exclusive paired per-entity `lane_extent(lane_lower, lane_height)` (`DataRole::LaneLower`, `DataRole::LaneHeight`). |
| Euler | `SetMembership` (`indicators`, `counts`, or `mass`) and optional keyed `Geometry2D` | `Euler::indicators`, `indicators_from_data`, `counts`, and `mass` share the UpSet inputs. `.boundaries(g)?` binds an independent `DataRole::Geometry` domain of one slot per boundary key, even for `[n,2]` centers and semi-axes. `EulerResult` retains original keys, exclusive quantities and members, actual areas, diagnostics and reusable boundaries. |
| Upset | `SetMembership` (`indicators`, `counts`, or `mass`) | Exact set-membership UpSet plot (`DataRole::SetMembership`) supporting indicator matrices/columns (optional nonnegative `weights`), supplied exact integer `counts`, or supplied nonnegative `mass` with `exclusive`/`inclusive` modes, ordered typed `RawKey` set keys, exact `UpsetResult`, and `PanelDraw` attribute sub-panels. |
| DataEllipse | x, y, optional group and weights, explicit EllipseSpec | Weighted t, norm, or Euclidean data radius with optional Center[2] |
| CovarianceEllipse | x, y, optional group and weights; or center and covariance | Paired scatter or a supplied matrix with positive n_std |
| Ohlc | time, open, high, low, close | Open-high-low-close candlesticks (`OhlcStyle::Candle`) or tick bars (`OhlcStyle::Ticks`) on continuous numeric or exact temporal `time`, with raw-unit price validation and scalar or column `bar_width` (`px`, `data`, or `duration`). |
| Interaction | condition, estimate, group, lower, upper | Constructor-owned group and supplied bounds. |
| Coefficient | term, estimate | Point-only; with_intervals chooses supplied bounds. |
| Forest | term, estimate, lower, upper, reference | Required bounds and literal scientific reference. |
| Dumbbell | category, left, right, endpoints | Native DumbbellEndpoints policy. |
| Heatmap | grid / selected columns | Rectangle; records(x, y, fill) explicitly binds categorical cell records. |
| CalendarHeatmap | dates, values | Exact proleptic Gregorian year-by-week calendar heatmap (`DataRole::Time` as `DateValues`/`TimeValues`, `DataRole::Value`), with `week_start` (`monday`/`sunday`), `month_borders`, `aggregate` (`sum`/`mean`/`min`/`max`/`count`), `timezone`, `locale`, and `show_values`. |
| Bar | category, samples | Native raw-sample summary statistic/default error-bar policy; explicit modes below, including `heights`, `spans`, matrix and extent controls. |
| HorizontalBar | category, samples | Same sample/estimate distinctions, sample statistics and native sign/reference capabilities. |
| StackedBar | category, value, series | Required positioned-series values and native sums. |
| StackedHorizontalBar | category, value, series | Same stack semantics and exact native family. |
| Boxplot | category, value-or-values, or supplied `BoxSummary` | Native samples (configurable quartile methods, IQR/theoretical-fence/percentile whiskers, `auto_range`, asymptotic/seeded-bootstrap notches, independent means, outlier classification), positioned-series expansion, explicit columns modes, and supplied `BoxSummary` (`summary`/`summary_from_data` with optional `means`, `notches`, `fences`, `outliers_from_data`). |
| Boxenplot | category, value-or-values, or supplied `LetterValues` | Native samples (configurable `k_depth` rules `tukey`/`full`/`count`/`proportion`/`trustworthy`, `width_method` `exponential`/`linear`/`area`, `show_fliers`), positioned-series expansion, explicit columns modes, and supplied `LetterValues` (`summary`, `summary_layers` / `summary_layers_from_data`, and `outliers_from_data`). |
| Violin | category, value-or-values, or supplied `DensityProfiles` | Sampled KDE or supplied curves; sides (`both`/`left`/`right`/`split`), inner marks, `width`/`area`/`count` normalization, orientation, `Positioned` slots, and independent auxiliary domains. |
| Ridgeline | category, value, or supplied `DensityProfiles` (`curves` / `curves_from_data` / `curves_with_series_from_data`) | Horizontal x density profiles stacked along vertical category or `native_scale` baselines; exposes supplied curves as `DataRole::Curves`, shares `DensityProfiles`, `grid_scope`, `profile_scope`, and exact normalization with `Violin`, defaulting to `normalization = area` and `overlap = 0.5`. |
| Raincloud | category, value-or-values | Samples/columns; geometry binds complete flat summary/density/point columns. |
| Regression | x, y | Existing native OLS and RegressionBand policy. |
| Marginal | x, y | Native composed views and restrictions. |
| Matrix | variables / selected x and y columns | Ordered square columns or rectangular `pairs_from_data(source, x_columns, y_columns)`; explicit numeric discovery for the square; `corner(bool)`; no generic facets. |
| Beeswarm | category, value, color | Constructor-owned numeric color. |
| Waterfall | category, delta, base | Literal base and original ordered deltas. |
| StageFunnel | stage, value | Standalone ordered stage retention/volume funnel (`StageFunnelEncoding::{Width, Area}`, discrete raw keys on `stage` and optional `.series(...)`, opt-in `.connectors(...)`, `.show_values(...)`, `.percent_labels(...)`, independent `value_format` / `percent_format`, and `StageFunnelResult`). |

For `Line` and `PointInterval`, the order of the lower and upper column lists
matches the supplied probability vector. `Line::band_levels_from_data` binds
columns from a separate source in original observation order. `Line::band_levels_long`
joins an independent table on predictor, group, hue, facet row, facet column, facet
wrap (in order, omitting absent roles) and probability. `PointInterval::levels_long_from_data`
uses the raw category and probability. Each key must identify one center. Records
may be shuffled or sparse; member addresses refer to the actual source records.
`Line::band_levels_arrays` reads even non-contiguous ndarray views in logical
`[level, observation]` order.

Both Rust adapters generate `heights`, `spans` and matching `_with_error_bars`/
`_with_offsets` constructors (with `_from_data`), plus `heights_matrix`/
`estimates_matrix` on `Bar` (`*_from_data` on Polars). Relative error columns
remain available together as `DataRole::ErrorArms` on the measurement axis.
Keep both original column selections, their difference units and row addresses
in the result membership, even when the displayed interval changes direction.
Adapters forward
`.bar_width(BarWidthInput)`, `.baseline(BaselineInput)`, `.bar_align(BarAlign)`,
`.spacing_gap(GapInput)` and the `clear_*`/`get_*` readers on ordinary and
stacked bar families. Binding forms take native `MarkWidth`/`Baseline`/
`BarSpacing` values or an explicit `(WidthUnit, binding)`/`(GapUnit, binding)`
pair resolved against the retained source; logical indices remain indices and do
not masquerade as scalar widths. Matrix constructors retain `[category, series]`
orientation and bind ordered series keys/columns. On either matrix mode,
core and adapter builders accept `.matrix_bounds(lower, upper)` or
`.matrix_offsets(minus, plus)`. Supply two rank-two arrays (ndarray views)
or two ordered Polars column selections in the original series order.
Python `bar` accepts either `lower` and `upper` or `minus` and `plus` alongside
`heights` or `estimates`. Each matrix must match both axes. Both axes
preserve exact original keys and types (including exact integers, temporal values and
explicit raw keys) through source capture, rebinding, recipes, results, legend,
positioning and picking; series keys remain grouping keys rather than being
unconditionally numericized. Each matrix axis rejects duplicate keys by exact
raw-key equality with the axis and key in the diagnostic. Python `spacing`
accepts comfort/compact, a native `BarSpacing`, or exactly one of `gap` (ratio),
`data`, `duration` or `px`; it has no overlapping fraction/unit aliases.

Ordinary Bar and HorizontalBar forward `position` and `get_position` through
both adapters. Their dodge dimension is the actual Series role or its bound
field name. A numeric dodge span is a source difference, a slot span is a
relative width, and an elapsed span preserves the original temporal precision.
Positioning does not change the original series key or observation membership.

Bar/HorizontalBar `with_error_bar(category, samples, policy)` takes native
`impl Into<ErrorBar>`. Native samples and both vertical/horizontal `Plot`
families accept `.statistic(Summary::{Mean,Median,Quantile(q),Sum})`
(default Mean) and `.error_bar(ErrorBar)`; the `Plot` setters replace only
their respective policy independently after construction.
`get_statistic() -> Option<&Summary>` and
`get_error_bar() -> Option<&ErrorBar>` read the configured policies without
computing or invoking callbacks. ndarray/Polars adapters forward all four
methods; Python `bar`/`horizontal_bar` samples mode accepts
`statistic="mean"`, `"median"`, `"sum"`, or `("quantile", q)` with
`0<=q<=1`, plus a built-in `ErrorBar` or callable, and exposes the same
post-construction replacements and readback. Supplied estimates and intervals
reject `statistic` and `error_bar` as sample-only and read both back as `None`.
Recipe `input.samples` stores optional built-in `statistic`
(`"mean"|"median"|"sum"` or `{quantile=...}`; omission defaults to mean) and
built-in `error_bar` (omission defaults to the default confidence interval),
including bootstrap units, resamples and seed. Process-local
`Summary::function` and `ErrorBar::function` callbacks can be used and read
back in-process but cannot be saved to a portable recipe; export fails at
`input.samples.statistic` or `input.samples.error_bar`.
`estimates(category, estimate)` uses supplied values without generating
intervals; `estimates_with_error_bars(category, estimate, lower, upper)`
requires endpoints that enclose the estimate. For independent supplied positions
use `estimates_with_intervals(category, estimate, lower, upper)` or
`estimates_with_intervals_from_data(source, category, estimate, lower, upper)`.
The endpoints must be ordered and can both lie on the same side of the estimate.
Python selects this mode with `estimate=..., interval=(lower, upper)`. The
`lower=..., upper=...` pair selects enclosing error bars and cannot be mixed with
`interval`. Custom sample summary and interval callbacks read original facet
keys through `SampleView::dimension`, including during bootstrap. Row facets use
`FacetRow`; column and wrapped facets use `FacetColumn` (Python
`GroupDimension.FACET_ROW` / `GroupDimension.FACET_COLUMN`).
Histogram/Raincloud geometry constructors preserve native geometry order and
preflight restrictions, including unsupported faceting and supplied Raincloud
series/significance combinations.

Histogram also forwards `kde_overlay`: Python `histogram(...,
kde_overlay="match_area")` or `"expected_bin_mass"`, `.kde_overlay(mode)`
and `.get_kde_overlay()`; both Rust adapters expose
`.kde_overlay(KdeOverlay)`, `.clear_kde_overlay()` and `.get_kde_overlay()`.
Sample histograms fit their internal KDE for an implicit overlay; supplied
geometry supplies its KDE and is never re-estimated. Read the scientific
result's `kde_overlay`, `kde_scale` and `kde_raw` (Python properties; Rust
methods). With an overlay, result geometry contains the displayed curve and is
rejected as a direct supplied geometry; rebuild a raw supplied geometry from its
bins and `kde_raw` columns before applying a rule again. Full recipes retain
`histogram_kde_overlay`.

`Histogram` also forwards `element`: Python `histogram(..., element="bars")`
(or `"step"`, `"frequency_polygon"`), `.element(value)` and `.get_element()`;
both Rust adapters expose `.element(HistogramElement)` and `.get_element()`.
Both full and style recipes retain `histogram_element` without changing
statistical bindings or bin membership.

`interval_selection` and `get_interval_selection` retain the native rule.
Both Rust adapters expose `interval_selection_mask` on eligible families, and
`Errorbar` additionally exposes per-axis `interval_selection_on`,
`interval_selection_mask_on`, `clear_interval_selection_on`, and
`get_interval_selection_on` (`AxisRef::X` or `AxisRef::Y`). It
binds one Boolean column from the retained source or a direct vector, including
the original validity. Python uses `interval_selection(mask=...)` (plus optional
`axis="x" | "y"` on `Errorbar`) and reads the
same binding through `get_interval_selection().mask`. Full recipes capture
`plot.interval_selection` (and per-axis `plot.interval_selections.{x,y}` on `Errorbar`) with one of `every` (optional `start`), `slice`
(start, exclusive stop, stride), `indices`, `source_rows`, `cells`, `mask`,
`center` or `intersects`. `mask` uses a Boolean data reference in the original
row domain and follows replacement data. Cell keys are ordered component
arrays. For `center` and `intersects`, `reference_unit` preserves the original
physical range across a change of the measured source unit. Convert that range
into the current input unit before applying the estimate transformation.
`by="series"` is positional only. `domain` is `full` or `drawn`.
Style application leaves the selection and data binding in place.

Native closed inputs remain directly available through root Plot. Adapter Line
binds `.band(lower, upper)?`; native Line still takes `.band(Bounds)`. There is no
`band_bounds` compatibility method. Regression's same-name setter remains its
different native RegressionBand policy.

### Grouping at measured positions

`Bar`, `HorizontalBar`, both stacked bars, `Boxplot`, `Violin`, `Raincloud`,
`Beeswarm`, `PointInterval` and `Dumbbell` accept `impl Into<AxisValues>` for
`category`. The adapters use `AxisInput`. The data role retains the bound
type and source. A wide selector repeats its positions by source row,
while a captured record vector is already aligned to the expanded records.
Column-name grouping generates categories.

`native_scale(bool)` controls placement. The default is false. Python's
constructor keyword and setter change the same declaration; `get_native_scale()`
reads it even for string data. With the flag off, the ordinary category order
applies. With it on, numeric values, dates, instants and durations train a
continuous axis. String and raw category keys keep their categorical semantics.
Use axis reversal for a continuous axis; reject explicit category reordering.
Groups compare original positions before display conversion, with signed zeros
equal and instants compared in UTC. Retain the first representative and the
original observation values. Group and series keys remain discrete for paint,
comparisons and supplemental points.

For supplied distributions, `*_with_series_from_data` binds the series as
a discrete key axis. Primitive integer and Boolean series retain their exact
types through the summary or curve, independent observations and recipe
rebinding. A numeric first dimension can still supply physical positions.
Explicitly typed axis inputs retain their declared representation.

Relative widths use the smallest positive spacing of distinct anchors across
the declaration's facets, independent of the visible window. On a log axis
take spacing and relative offsets in transformed coordinates. A singleton
uses one scale unit, one calendar day, 24 hours for an instant, or one declared
duration unit (one second when unspecified). Subtract integer timestamps
before projecting. A fractional day or nanosecond at the edge of a mark is
geometry; only in-window integer temporal coordinates are eligible as ticks.
The mark offset applies only to the owning family. Independent coordinates,
axis ticks and inverse projection use the actual axis. Each mark's two
edges refer to its own group even at or beyond a full slot width.
Picking an individual point, endpoint or supplied bar retains its typed
position before any dodge or jitter. Use the point columns of supplied
raincloud geometry for strip points. An aggregate does not stand in for
an individual observation.

Recipes persist `native_scale`. A position column uses `category_type`
(`category` when omitted, `numeric`, `date`, `instant` or `duration`), with
`category_cf_time` and `category_duration_unit` following the corresponding
axis binding rules. This also applies to each supplied raincloud domain and
the category of a supplemental bar point layer. An entire raincloud result
binding records the summary position type for measured and temporal axes;
the replacement result must match that type.

### Scatter positions

Core, ndarray and Polars scatter declarations accept `position(Position)`
or an ordered `Positions` sequence. Python uses `plots.Position`. An
absent declaration leaves observations at their measured coordinates.
`position(None)` restores that default; `get_position()` reads the
declaration. `identity()` is an explicit step with no displacement.

`jitter()` uses the original source ID, falling back to the original
aligned input slot. The two logical axes use separate deterministic
streams. For a zero seed on x, take the high 53 bits of SplitMix64 of
the identity and divide by 2^53, as for jittered raw observations. A
half-amplitude `a` produces `(2u - 1) * a` with `0 <= u < 1`. The default
seed is zero. With neither axis specified the x half-amplitude is 0.2
slots; specifying an axis leaves an omitted axis unchanged. `width`
sets a slot fraction along x. `nudge()` adds signed offsets and requires
at least one axis. All magnitudes are finite; jitter widths are nonnegative.

A numeric offset is a difference in the observation's source unit.
`PositionOffset` distinguishes data, elapsed duration, relative slot
and CSS px offsets. A temporal axis accepts elapsed differences, slots
or CSS px. Use the closest distinct spacing among complete coordinate
pairs across the declaration, before clipping, with the same scale and
singleton rules as measured groups. Apply scientific steps in `then`
order, in scale space for slots and in physical space for differences.
Adjust the projected point in CSS px (right and down positive). Point
and attached label share the displayed anchor. When screen offsets can
move labels across a window edge, determine label eligibility and admit
the visible text at projection. The unadjusted typed
position and original members remain available to picking. Axis ticks,
independent layers and public forward and inverse projections retain
the axis coordinate frame.

`dodge()` partitions one full span by observed `(group, hue)` keys.
Scatter accepts `group` independently of color; `group` and `hue`
bound to the same original variable must agree and count once.
Use `by` to select an ordered nonempty subset of actual grouping roles
or original variable names. Reject unavailable, ambiguous or repeated
dimensions. `PickedElement::group_key()` (Python `group_key`) and edits
retain the full group key regardless of `by`. An observation's reference
keeps its original row selection. A group does not turn an individual
observation into a statistical aggregate.
Assign slots in order of first occurrence among retained, complete
input pairs across the declaration. Preserve missing slots by default.
With `compact=true`, retain only keys present at the original coordinate
on that axis in the actual panel, preserving relative order. Repeated
observations share their group center. Data and time equality use the
original values before conversion, any displacement, or projection.

The default dodge span is 0.8 of an x slot. Supply `width` for the
relative span on x, or give one positive `x` or `y` span using the offset
spaces above. With `n` groups and full span `s`, group `i` (zero-based)
moves by `s * ((i + 0.5) / n - 0.5)`. `jitter_dodge` adds
`(2u - 1) * jitter_fraction * s / n` in that space using the same draw
as `jitter`; `jitter_fraction` defaults to 0.2 and must lie in [0, 0.5].
Neither grouping nor the axis chosen for placement changes drawing order.

`swarm()` displaces colliding observations after projection in each
panel. `axis` selects the logical x or y displacement (default `"x"`);
the other measured coordinate is preserved exactly and nearby continuous
anchors are not merged. Actual per-observation glyph ink, radius, stroke,
manual size, shape or outline overrides and visible path effects determine
each collision extent. Automatic sizing evaluates every swarm stop through
the configured panel window and projection, including logarithmic, reversed
and transposed axes, using the same effective radii and mapped size channel;
observations whose current stop anchor lies outside the panel do not
participate. Two coincident centers with collision radius 3 CSS px finish at
least 6 CSS px apart. Placement uses deterministic stable-identity ordered
tangent offsets in spatial quanta, sharing the Beeswarm tangent packer.
Initially isolated observations stay fixed at their projected centers;
colliding groups translate as a whole when needed, arrange around fixed
observations and pack inward at a panel edge when their full glyph span fits.
Each swarm stop decides window participation from its actual projected
anchor, including earlier displacements, so observations outside that stop's
panel stay untouched at that step. Original measurements, stable IDs,
sources and group keys remain unchanged; labels, manual placement offsets and
picking use the same final placement. If a fixed panel cannot contain the
required packed span, report that panel and the required and available CSS
pixels instead of dropping or clamping observations.

Scatter `Position::function(PositionSpace, callback)` and Python
`Position.function(callback, space=...)` operate on a nonempty panel at a
single step. `PositionContext` supplies the panel, original units, current
anchor ranges, and items in original input order even when painting by hue.
Each `PositionItem` supplies its original input slot, explicit source rows
(empty for a slot-only observation), full group key, exact original logical
coordinates and current anchor. Changes to a position never rewrite these
identities or the measurements returned by a hit.

* `Data` (`"data"`) runs during scientific preparation. A numeric anchor is
  in its original unit. On temporal axes the anchor is elapsed nanoseconds
  relative to its exact original value. A nonzero displacement along such
  an axis requires a typed duration. Final data anchors train the axes.
* `CssPx` (`"css_px"`) runs on the current projection. Anchors and offsets
  use CSS pixels, positive right and down, with anchors relative to the
  panel's upper left corner. Items include a conservative ink radius.
  `panel_size` and `project(x, y)` use that same frame on Python’s context
  and Rust’s `PositionProjection`. Projection takes physical axis
  coordinates in display units. Each screen
  step observes preceding adjustments at that step's data coordinates.
  A screen displacement follows the mark through subsequent data moves.

Return one finite displacement pair per item in input order or one typed
`item.shift(x, y)` per retained slot in any order. Reject mixed forms,
missing, duplicate or foreign keys, incompatible spaces, nonfinite offsets
and invalid resulting coordinates. A callback cannot add or delete marks.
The context and item views expire on return. Another layout trial may
invoke a projected callback again. Reissuing a frozen output does not
invoke a callback. Full Recipe export rejects executable position steps.

A Full Recipe stores `position` as an ordered array of steps with `kind`
(`identity`, `jitter`, `nudge`, `dodge`, `jitter_dodge`, `swarm`, `stack` or `fill`).
Histograms accept `identity`, one optional `stack` or `fill` and one optional
subsequent `dodge`. Standalone Density accepts `identity` and at most one
`stack` or `fill`. Scatter requires point positions. Dodged steps
can include `by` and `compact`, and `jitter_dodge` can also set
`jitter_fraction`. A `swarm` can set `axis` to `"x"` or `"y"`.
Each optional `x` or `y` has one of
`data`, `slot`, `duration_ns` or `px`. Durations and jitter seeds use
decimal strings to preserve the full integer range. Recompute placements
after rebinding. Style application preserves the receiver's positions.

### Supplied Columnar Distribution Geometry

Histogram `geometry(lower, upper, height, stat)` binds only supplied bins.
Its `geometry_from_data(source, lower, upper, height, stat)` retains the bins
source for later lookup. Optional `kde(x, density)` and `rug(x, baseline, top)`
bind direct columns only; `kde_from_data(source, x, density)` and
`rug_from_data(source, x, baseline, top)` take each component's own source,
even when the same table supplies several components. A second call for one
component replaces only that component. The statistic is a native HistogramStat,
not a field selector. `value_dimension` and `height_dimension` independently
override inferred scientific names. `get_geometry()` reads the native
HistogramGeometry with actual optional components and declared statistic.

Raincloud `geometry` takes category/q1/median/q3,
density_category/density_y/normalized_width and
point_category/point_y/normalized_strip, followed by category_dimension/value_dimension.
`geometry_with_hue` adds hue immediately after category in each of the three
domains and a final hue_dimension. The Raincloud `geometry_from_data` /
`geometry_with_hue_from_data` signatures prefix the summary source and two
optional independent auxiliary sources. None means direct columns in that domain.
Each domain binds its own position through `AxisInput`, hue through
`CategoryInput` and remaining columns through `NumericInput`. The native
`category()`, `density_category()` and `point_category()` accessors return
`&AxisValues`. Match dependent positions to the summary in its source
representation, converting compatible units for the join only.

Polars retains `&'source DataFrame` for the main source; ndarray retains
`impl ArraySource + 'source`. Histogram auxiliary sources are call-local
`&DataFrame` or `impl ArraySource`; Raincloud auxiliary parameters are
`Option<&DataFrame>` or `Option<&dyn ArraySource>`. Their borrows end at the call.
No selector falls back to another domain's source. Direct values and selectors
may be mixed. Each domain is equal-length independently; domains may have
different lengths. Binding snapshots only used columns and performs structural
length checks. The core owns scientific completeness, finite/null/support
validation, original-key membership and group order. It never joins indexes,
fills missing components, sorts child records or compares independently encoded
dictionary codes. Scientific dimension strings stay distinct from authored
display titles and raw field identities.

Only the main source remains for subsequent selectors, including alpha; setters
never switch to a component source by target. Supplied Raincloud observation alpha
aligns with the original points-domain rows, not summary length/display order.
Summary-keyed alpha, Histogram bin alpha and Single have their own native units
and are not constrained to points or one global geometry-row count.

An owned numeric or categorical variable can retain its original source
capture and field identity independently of its renderer's matching name.
The original selection and its resolved field positions/keys are separate:
an authored negative positional index is retained as such, and a named key
is not replaced by a display alias. A capture of one table has one logical
source identity and a specific capture batch; a later binding can observe
the same logical source without modifying the earlier snapshot. Selecting or
repeating already captured numeric values preserves the source-row relation,
including duplicate selections. Source metadata owns no external table.
Adapter constructors capture selected fields in a single batch, including
the separately aligned fields of each supplied geometry component. Later
field bindings in the same lookup context have a distinct capture identity.
Restoring a new lookup context does not change previously captured inputs.
Wide bindings retain the actual ordered collection and its original shape,
while row and generated-column projections retain their own member relation.
Separate auxiliary tables and direct variables have independent captures.
The Python binding carries its actual authored selection and captured field
keys through temporary native projections. Expansion, including generated
categories, never replaces those keys with projected field names. Captured
native values can enter the existing adapter alignment checks without reading
or repeating the foreign source again. Independent alpha selector tables have
their own capture, while row/cell expansion and generated-key resolution use
the original adapter's alignment and identity rules. For direct channel inputs,
`point_color(categories=..., name="K")` and direct numeric color vectors use
the supplied name only for unnamed sequences or arrays; named `CategoryValues`,
`NumericValues`, Series and selected table fields retain their original names.
Unnamed Python color channels and `NumericValues.measured` default to an empty
name. No placeholder like `Color` or `component_0` is synthesized from the role.
A supplied name, including `Color` or `Value`, remains meaningful.
The selector's target key remains separate from its actual supplying field name
and capture. Captured numeric and categorical alpha sources retain their real
field names, including empty or untrimmed names; explicit authoring of an
AlphaValues name retains its own constructor validation.

`Plot::table_columns` binds an ordered, nonempty sequence of equal-length
`plots::TableColumn`s. `new(key, values)` captures an independent vector;
`unnamed(original_index, values)` retains the actual selected index without
generating a header. Original keys are unique by `RawKey` equality. Only
the original name supplies a default header, never the converse. Adapters
can attach a captured vector with `with_source`, or a shared rectangle
with `with_source_field(source, ordinal)` using the ordinal in the selection.
The latter preserves the original selector, shape and projection, including
noncontiguous columns. Cell `source_slot()` indexes the selected shape in
row-major order; `row_slot()` addresses the receiving body row. A scalar
supplied directly has no vector slot. `table_field(slot)` reads the column
declaration even if a cell now has an independent value source.

Nulls occupy cells. A separate validity vector must match its column exactly.
An empty string, zero and a present NaN are valid. In addition to the basic
scalar types, table values retain raw categorical keys, dates, time of day,
local timestamps, instants with zone metadata, durations and exact decimal
coefficients and scales. Original field dtype and unit may be attached even
for a wholly null column. Reject unsupported conversions with the original
column and dtype. Do not infer them from formatted text.

Table `source_rows` aligns unique IDs to body rows, excluding headers.
`get_source_rows()` validates and reads that same map. `row_slot(id)` and
`cell_by_key(id, key)` require actual IDs. Hand-authored columns have
zero-based integer keys. Replacing headers does not affect either axis.

Python `table(data, columns=...)` selects logical columns from a NumPy
matrix, pandas or eager Polars DataFrame, Astropy Table or QTable, or
PyArrow Table or RecordBatch. Omitting `columns`
selects all original fields. The separate `table(rows=...)` accepts a
rectangular sequence of rows. `TableField` and `Cell.source_field` expose
the actual input metadata. Python recipe bindings use the same exact
column readers for these rectangles and for independent Series or vectors.
A scalar `Cell` bound to a value edit supplies its value only.

A later `source_rows` selection on the same logical table can share the
rectangle binding when the shape and selected fields are compatible.
Compare overlapping ID observations as exact integers. A conflicting
capture needs its own binding; a replaced cell cannot establish agreement
with the original source. An explicitly supplied ID vector stays independent.

Heatmap masks and independent cell annotations accept a single vector
in original input order or a rectangle matching the selected grid shape.
Check both dimensions before flattening in logical row-major order.
Each rectangle uses its own column order; field names do not join the
rectangles. A false validity bit represents a missing measurement. A true
display mask hides a cell without changing its validity. Reject numeric
surrogates for Booleans and null mask entries. Capture text as text,
including leading zeros; numeric annotations keep their own nullable values.
The two channels have independent `DataRole` identities and recipe bindings.
Readback includes hidden entries. Clearing either channel preserves the other.

An independent `CellValues` table matches the ordered pair of original
(row, column) keys before category ordering or display aliases. Require one
complete, unique pair per actual record, including records with null fill.
Reject surplus keys and missing fields within the auxiliary source. Matrix
coordinates are zero-based integer keys. The data role and table getter retain
the auxiliary domain, order, source components and validity; the channel
getter projects values into original heatmap order. Full recipes retain the
key and value selectors in the independent domain and match them again on
replacement. Style recipes leave all data bindings on the destination.

Both adapters expose their exact `Table<'source> = PlotAdapter<'source, kind::Table>`
with `new` and `from_data` constructors and forward native table reads,
edits, headers, tracks and `table_value_format`. Constructors return the
standard `AdapterError`; binding failures retain the original logical column
and dtype, and no table conversion routes integers through `f64` or values
through `str`. Both preserve column order, original keys, per-column
metadata and either shared rectangle or independent vector capture.

ndarray `Table::from_data(source, columns)` selects ordered logical columns
by zero-based indices, slices or `..` and retains the source for later
selectors and `source_rows`. Reversed, transposed, Fortran, noncontiguous and
negative-stride views keep logical row and column order. A `(values, present)`
pair requires equal rank and shape in every dimension before any column is
read; false validity and absent `Option` values become real missing cells,
while present NaN, signed zero, empty strings and zero remain valid. Plain
matrices create unnamed columns with original integer indices as keys and no
headers; `ColumnProjection` identities supply exact raw string keys and names
without generating headers for missing identities. Direct `Table::new(source)`
snapshots every logical column (or every projected column) as a shared direct
rectangle. Original element dtype is retained for signed/unsigned integers
through 128 bits, floats, Bool and text; failure reports the original logical
column.

Polars `Table::from_data(source, columns)` selects ordered fields by exact
name, name slice, `..` or `ColumnProjection`, preserving original keys, order,
schema positions, chunks and one shared `DataSourceInfo` capture with the
authored selector, source shape and selection shape. `Table::new(columns)`
accepts ordered independent `Series`/`Column` collections (or a frame or
projection): direct vectors keep their own names as keys and independent direct
captures, while a projected selection retains its shared rectangle origin.
Column lengths must agree; mismatches report the actual column name.
Unsupported dtypes report `AdapterError::UnsupportedDtype` with the original
column name and exact `DataType`, and unselected fields are never read. Mapping
is exact: signed/unsigned integers 8/16/32/64/128 to `ExactInteger`; Float16/32/64
to `Float` with NaN, infinities and signed zero preserved; Boolean to
`Boolean`; String to literal `Text`; Categorical/Enum decoded actual strings to
`Category(RawKey::String)`; Null to all `Missing` with the original dtype; Date
to `Date`; naive Datetime to `LocalTimestamp`; timezone-aware Datetime to
`Instant` with zone, offset and fold; Duration to exact nanosecond `Duration`.
`TableField::dtype` retains Polars' debug dtype spelling and temporal
`TimeUnit` is attached as the original unit (`ns`/`us`/`ms`) for Datetime and
Duration, including all-null columns. Within the adapter's locked feature set,
Polars Decimal and Time are not enabled and are rejected like other unsupported
dtypes instead of being coerced.

Native original values also include immutable `data::NdArray<T, D>`
arrays and exact date, instant and elapsed-duration columns. Arrays retain
their rank, row-major logical order and null slots, and require a complete
logical index. The Python `data.NdArray` constructor takes an explicit shape,
flat values and an `ArrayElementType`; its `array_type` reports the actual
native element type and rank. Numeric arrays distinguish null from present
NaN, infinity and signed zero. Temporal columns retain exact calendar days,
Unix nanoseconds and timezone metadata, or signed nanoseconds and the
declared elapsed unit. These owning values do not depend on a borrowed host
array or a machine-local timezone.

`data::Duration::from_unit` and `from_ratio` accept fixed rational time
units. `Quantity::to_duration` uses the exact represented binary64 input.
Rounding to nanoseconds happens once, to nearest with ties to even. A
nonzero interval rounding to zero, overflow, calendar units and incompatible
quantity kinds fail. `whole_units` requires an integral result; `to_quantity`
rounds only the final value. All directions require a linear time unit
with a rational scale and zero origin. Convert logarithmic levels explicitly
to linear units first, even when their reference is a duration. An elapsed
day is 86,400 seconds. The fixed Julian year (`yr`, `julian_year`) is
31,557,600 seconds. Calendar `month` and ambiguous `year` fail.

`data::CfTimeReference` admits a fixed-day subset of CF 1.12 §4.4.
`TimeValues::from_cf` decodes nullable integer or binary64 offsets with
their original row numbers. The reference retains `units`, `calendar` and
`time_scale` and validates them on deserialization. `cf_reference()` reads
it on the column, its source component or a single-column role. The epoch
and decoded instants retain the fixed offset. A display timezone change
does not affect these instants.

- Accept `since` with nanoseconds, microseconds, milliseconds, seconds,
  minutes, hours or days. Reference dates use `year-month-day`, optionally
  followed by a space or `T`, `hour:minute[:second[.fraction]]` and an
  optional fixed offset (`Z`, `UTC`, `±h`, `±hh`, `±hmm`, `±hhmm` or
  `±h:mm`/`±hh:mm`). At most nine fractional digits are accepted.
  An omitted clock or zone means midnight or zero offset respectively.
  Whitespace between fields may include runs of Unicode whitespace. Preserve
  `units` verbatim through replay; storage depends on the actual input size.
- `standard` (default) and `gregorian` admit epochs and results from
  1582-10-15 in both the reference zone and UTC. `proleptic_gregorian`
  admits earlier Gregorian dates. Other calendars fail at the instant boundary.
  A producer can retain raw offsets, units, calendar and scale as source
  metadata for `360_day`, `365_day`/`noleap`, `366_day`/`all_leap`, `julian`
  or `none`. Custom calendars also need their month lengths and leap rules.
  These remain calendar coordinates outside `CfTimeReference` and `TimeValues`;
  no Unix epoch or Gregorian `Date` is inferred for them.
- Absent time-scale metadata uses Unix civil coordinates. This convention
  makes no assertion about leap seconds in the producer's observations.
  Explicit `unix`, `posix` and `leap_seconds: none` use fixed seconds.
  `Z` and `UTC` in the zone position denote a zero offset only.
  Explicit UTC/TAI scales, other leap-second policies and second 60 fail.
  Conversion requires a known source scale and epoch, an authoritative
  UTC–TAI offset history covering the epoch and observations (including
  leap transitions), and a policy for instants unrepresentable on the Unix
  timeline. Never extrapolate a current offset or guess future leap seconds.
- `decode_integer` and `encode_integer` keep integral offsets exact.
  `decode` and `decode_ratio` round the final instant once to the nearest
  Unix nanosecond, ties to even. A nonzero offset rounding back to the epoch
  fails. `encode` subtracts exact instants before rounding to binary64.
  Use integer encoding to retain large exact counts.

Full recipes record the observed reference under `<role>_cf_time` for
an instant input (including `values_cf_time` for a standalone axis) or
`cf_time` on an instant panel field.
The declaration contains the three strings `units`, `calendar` and
`time_scale`. `BindingRequirement::cf_reference()` exposes this requirement.
`BindingRequirement::temporal_type()` identifies a date, instant or
duration role from the declaration, including for empty key vectors.
Rebinding supplies a decoded CF instant column. Its own validated reference
follows the new data, including a changed epoch. Missing CF metadata fails;
the saved reference never reinterprets raw numbers or shifts decoded instants.

Explicit estimate availability retains the actual statuses and, when mapped,
the original Boolean or category values and the complete ordered mapping.
`get_estimate_status` reads this native declaration without looking up the
source again. The Python binding also exposes the captured source reference,
selector, actual selected keys and positions, and original shapes.

The native scientific declarations are also directly readable. All three
Rust entry points use the same `data::DataRole`, `DataValue`, and
`elements::ElementRef` types. Python's `data.DataRole` is a fixed enum.
For example, `plot.data(DataRole.Y)` reads the primary layer, and
`plot.read_element(plot.element_ref(LayerSlot.PRIMARY))` reads an owning
layer snapshot. Discovery enumerates only original declarations that
actually exist; generated statistics and fixed opacity do not create
original roles.

In Python, reading a primary `Layer` from a Plot or a Canvas retains the
callbacks for the selected declaration's color mappings, mark labels and
primary projection. Axis presentation, legends, layout components and other
layers do not extend their lifetimes through that snapshot. A direct Canvas
panel and its readback retain the layer's cell, estimate or total formatter
after the donor is released. A frozen output retains the effective projections
of all its panels but no live mark formatters.
See the primary snapshot contract in `05_LAYOUT_SYSTEM.md`.

Role references identify a native binding at its actual panel and layer.
An ordinary row facet shares its parent declaration, while independently
placed plots and supplemental point layers have distinct member domains.
A replacement invalidates its old binding reference without changing
previously obtained values. `DataValue.members` resolves an actual logical
slot or declared member identity to its captured original source
relations. Wide expansion preserves the original column identities and
row slots; supplied histogram and raincloud components retain independent
domains rather than acquiring a common domain from equal lengths.

Sample Histogram `.weights(values)` binds `DataRole::Weights` in the sample
domain, including source slots and optional IDs. The ndarray and Polars
adapters accept the same numeric sources as the sample. Full recipes bind
`samples.weights` separately from `samples.values`. A supplied geometry
already owns bin heights and rejects sample weights.

Sample Histogram `composite_precomputed_kde(x, y)` snapshots direct KDE columns;
`composite_precomputed_kde_from_data(kde_source, x, y)` binds an independent source
without retaining it. Neither changes samples, bins, stat or main lookup context.
The caller still selects Density explicitly. Ordinary `.composite(...)` retains
native Internal/HistogramOnly policies, with only one native precomputed x/y form.

Both Rust adapters and Python forward `.kernel(Kernel)`,
`.bandwidth(Bandwidth)` and `.adjust(f64)`, with `get_kernel()`,
`get_bandwidth()` and `get_adjust()` configuration readback. Python also accepts
`kernel`, `bandwidth` and `adjust` on the `density` constructor; `bandwidth`
accepts `"scott"`, `"silverman"`, a positive absolute width, or `Bandwidth`.

The same methods and Python keywords configure sample Violin and Raincloud,
the internal Histogram KDE, and the native Matrix and Marginal densities.
A replacement region uses its own plot's policies. In a categorical
profile the sample view exposes `category` and optional `series`; a
regional view carries the source unit of the particular variable and
the group's original keys.

Rust and both adapters accept `.kernel(Kernel::function(k).support((a,b)))`.
The optional `integral`, `cdf`, `tolerance(atol, rtol)` and `max_evals`
methods describe the law and quadrature. Python accepts
`Kernel.function(k, support=(a,b), integral=..., cdf=..., atol=..., rtol=..., max_evals=...)`.
Only the shape is required. Python `get_kernel()` returns the configured
enum or a `KernelFunction` with the original `shape` and `cdf` callables.
`DensityResult.kernel` identifies a custom law as `Kernel.FUNCTION` without
keeping its Python functions alive, and returns `None` for supplied curves.
Rust `get_kernel()` borrows the declaration and `DensityResult::kernel()`
returns `Option<&Kernel>`. Full recipes reject callable kernels at
`density_kernel`; style recipes leave kernel selection alone.

Both Rust adapters forward `support(lower,upper)`, `clear_support()`,
`boundary(DensityBoundary)`, `support_norm(SupportNorm)` and `cumulative(bool)`.
Python accepts the corresponding `support=(lower,upper)`, `boundary`,
`support_norm` and `cumulative` keywords and chainable methods. `support(None)`
restores the automatic interval. All four interfaces provide `get_support`,
`get_boundary`, `get_support_norm` and `get_cumulative`. Configured limits and
the evaluated `DensityResult.support` are distinct when the grid is automatic
or the output measurement changes.

Density `samples.weights` is an optional numeric binding in the original
observation domain. Rust `weights(values)?`, Python `weights=values` and
`.weights(values)` bind `DataRole::Weights`. Rust `clear_weights()` and Python
`.weights(None)` restore equal mass; `get_weights()` returns the original
column. Full recipes rebind it along with the samples. A style carries no
weights. Density results expose the actual denominator as
`DistributionMass::Count(ExactInteger)` for unweighted observations or
`DistributionMass::Weight(f64)` for explicit masses (Python `int` or `float`).
Each evaluation node retains the member relations of both bound columns.

`Density.grid(points)` binds a single numeric `EvaluationGrid` in a separate
domain, exposed as `DataRole::EvaluationGrid` and `DataPayload::EvaluationGrid`.
The input grid retains its original points and measurement. `get_grid()` is
empty for automatic placement. `clear_grid()` in Rust or `.grid(None)` in
Python restores that policy. Full recipes bind `samples.grid.points` in a
separate group. Neither row projections nor sample IDs apply to those nodes.
Rust adapters accept a direct vector, native grid or `grid_from_data` with
a separate source. Python accepts direct coordinates or `EvaluationGrid.points`
via a keyword or the chained method. Rectangular and paired coordinates are
distinct two-axis inputs and are invalid for a one-dimensional density.

`DistributionScope::{Group,Panel,Plot}` chooses which curves share a grid.
`DistributionNormalization::{WithinGroup,WithinPanel,Pooled}` independently
chooses the denominator. Plot and pooled refer to one input declaration
across its row facets. Both policies also accept `by` with a nonempty
sequence of distinct variable names or `GroupDimension` roles. Matching
uses the tuple of original keys on those dimensions. Wrap uses the column
role. A name must identify exactly one active variable. An aligned group
and hue referring to the same field count once, including when selected by
either role. Full recipes distinguish literal names from role selectors:
`density_grid_scope = { by = ["site"] }` and
`density_normalization = { by = ["site", { role = "hue" }] }`. Style recipes
leave these scientific choices alone.

Supplied density curves use Rust `Plot::density_curve(x, density)`, adapter
constructors `Density::curve(x, density)` and `Density::curve_from_data(source, x, density)`,
and Python `density_curve(data=None, *, x, density, hue=None, group=None, position=None)`.
Full recipes encode supplied curves under `input.curve = { x = ..., density = ... }`
and reject sample-only estimation fields on `input.curve`.

A density bandwidth function sees aligned input values, optional case
masses, original slots and explicit row IDs, the source measurement unit
and original grouping keys via `SampleView::dimension`. Categorical cells
expose a category; density groups have no category or center estimate.
`get_bandwidth()` borrows the rule in Rust. Python returns a reusable
configuration with `kind`, `h` and `callback`. Reading a rule never calls
it. Full recipe capture rejects `density_bandwidth` with a live function.
A style recipe leaves the target bandwidth intact.

Both Rust adapters forward `HistogramBins::width_function` and
`HistogramBins::edges_function` through `.bins(...)` and `get_bins()`.
Their callbacks receive the same aligned `SampleView` with source values,
optional masses, original slots and row IDs, source unit and selected
`bin_scope` partition keys. Python accepts callables for `.bins(width=...)`
and `.bins(edges=...)`; `get_bins()` returns the original callable for a
function rule without evaluating it, and replacing the rule replaces or
clears that callback root. Callback exceptions retain their original Python
identity and traceback behavior. Full recipe capture rejects live bin
functions at `histogram_bins`; a style recipe leaves the rule alone. Static
rules, supplied geometry, readback and repeated frozen publication never
invoke a bin callback.

## Foreign Input Grammar

| Role | Polars | ndarray |
| --- | --- | --- |
| Source | Borrowed eager DataFrame | Read-only ArrayView2 or (values, present) views; rows are observations |
| One selected variable | Exact literal name | Zero-based usize logical column index |
| One direct variable | Borrowed Series or Column, no IntoColumn ceremony | ArrayView1, including supported Option elements |
| Ordered selected variables | Name array or borrowed name slice | Index array or borrowed index slice |
| Direct many-y | Ordered borrowed Series/Column collection | ArrayView2 or matching validity pair |
| All columns | Explicit `..` in column-selection modes | Explicit `..` in column-selection modes |
| Rectangle | Numeric DataFrame/ordered columns | Numeric two-dimensional view/validity pair |
| Bound-only projection | Borrowed `&ColumnProjection`, for ordered columns, numeric series, Boolean grids and source IDs | `ColumnProjection` as a borrowed original-coordinate `ArraySource` |

Selections are ordered, nonempty and unique; missing/out-of-range selectors fail
at binding. A one-element collection still expands a column dimension. A name
slice is not string observations, and an index slice is not numeric observations.
A selector without a source is an unresolved binding, not a literal or broadcast.
Other roles remain single-variable unless explicitly admitted above.

Native NumericValues, CategoryValues, BooleanValues, SourceRows, AxisValues and
AlphaEncoding can pass through their corresponding ordinary value-attachment
roles without re-expansion. Foreign status/result/selector metadata is resolved
from foreign variables; native typed statuses/annotations/encodings have their
unchanged direct attachment operations. No composite compatibility-only method
replaces the native closed-input API.

### Python quantities and measured fields

Recognize supported producer classes before NumPy storage coercion. Pint
and Astropy quantities bind as one-dimensional variables. Check Astropy
unit identity, or Pint converter, scale, offset and the actual definition
dependencies. Custom positive scale definitions may share a parent; reject
cycles and redefinitions of verified units. A name or a formatted unit
string cannot establish equivalence. Use Pint-Pandas logical validity with
the underlying numeric storage. Preserve a masked slot independently from
a present NaN when the producer distinguishes them.

Snapshot selected PyArrow fields through C Data or C Stream. The imported
schema must agree with the projection including metadata. The producer
library owns release callbacks. Retain no borrowed data after capture.
Selected quantities participate in row expansion before their values become
native output slots. Arrow and Astropy integer columns retain exact keys and
table cells. For a numeric plot role, direct capture, inferred axes and recipe
rebinding all reject integer magnitudes that binary64 cannot represent exactly.
A field used on both Matrix axes keeps one payload and
a separate selection rule for each axis. Rebinding uses the same unit
and CF declarations as the native Parquet reader.

### Bound-Only Column Projections

Each adapter exports its own `ColumnProjection<'columns>` from a private
production module. Both borrow call-local descriptors, not observations owned by
a new table model. Their structural checks do not replace native dtype,
scientific, display or render validation. These APIs alone are not Python/Arrow
importers.

ndarray `ColumnProjection::new((rows, logical_columns), columns)` associates
original indices with borrowed one-column `ArraySource` values. Entries may have
different admitted element types, strides and present masks. Entries form a
nonempty collection with unique, in-bounds indices; each source has the original
row count, one column and valid existing validity shape. The descriptor reports
the original complete shape. Missing value entries fail explicitly; `..` still
requests all original columns. Role extraction delegates once and remaps
physical-column-zero dtype and source-row diagnostics to the original index.

Optional `.with_identities(&[(index, raw_identity)])` borrows unique indices and
unique exact raw strings, covering all value entries. Extra in-bounds
identity-only entries support generated-column integer targets without reading
those target columns' values; they do not permit value lookup. Explicit missing
identities never fall back to positional names. Without this opt-in, ordinary
views and projections keep their original `Column N` naming. Scalar, axis, alpha,
wide and Matrix field names use the same identity transport. Generated fields
avoid the entire supplied identity table; direct-local ordinals, grid positional
keys and exact SourceRows values remain unchanged. Current-source indices are
not frozen constructor positions or a codec address space.

`ColumnProjection::from_identities((rows, logical_columns), identities)` borrows
an explicit namespace with no value entries, using that same descriptor and
identity validator. This supports named column-alpha identity resolution after
all required values have been snapshotted separately; it does not import an
unrelated column or turn direct vectors into source columns. The shape remains
the actual current source shape, not an inferred selector-table shape.
Independent alpha selectors supply their own observations and coefficients;
they cannot replace the plot's column namespace. A retained named plot
namespace resolves current logical positions where one is provided; otherwise
the captured column identities remain available.
`new(..., &[])` still rejects. An explicit empty identity table never falls back
to positional names, and every value/axis/ID lookup of an unprojected column
still fails. No descriptor or borrowed namespace enters Plot/BindingMetadata.

Polars `ColumnProjection::new(rows, source_names, columns)` borrows the complete
ordered raw namespace separately from the selected Columns. It checks nonempty,
unique selections, unique namespace names, membership and original row counts;
empty raw names are legal. Unselected unsupported fields need contribute only
names, not values, placeholder dtypes or a complete Rust schema. The four existing
wide producers avoid the union of that namespace, any main DataFrame namespace
and the other bound field. Scratch names do not enter Plot/BindingMetadata or
become a retained lookup source.

Polars `ColumnProjection::from_direct(source_names, columns)` supplies the same
namespace without changing direct-local identities. It checks only nonempty
columns and namespace uniqueness; duplicate/empty direct names and zero rows
remain legal. It does not require membership or scan dtypes/row lengths at
construction. At consumption, numeric extraction retains its original per-column
length-then-dtype order, and grid roles use the original per-dimension shape
checks. Main-source row counts do not constrain independent direct values.
Independent named DataFrames instead use `new` with their actual rows and the
ordered unique union of main-source and direct-frame names. Neither form installs
a lookup context; both remain ordinary non-native-slot inputs.
The Python bridge preserves the complete original keys of an independently
supplied named pandas or Polars table, including when its values are transported
through the other adapter. Direct unnamed rectangles retain local ordinals.
Member relations describe the captured source field's shape, name and original
validity, including after expansion or selection. Interleaved fields do not
share a combined null flag. A fully captured named field axis retains its
original ordered keys. Distinct gathered source rows can carry known explicit
IDs; repeated cell-to-row relations do not acquire per-cell IDs at the source.
A single-column projection of a selected rectangle follows that rectangle's
actual column width back to its original row. A one-to-one projection over the
complete original row order retains the bound `SourceRows` on its row domain;
reordered or subset projections keep each selected member's actual bound
`row_id` without inventing unselected original rows. Keyed rectangles keep
their real field keys and row slots, while anonymous two-dimensional arrays
keep their full-rank index addresses; an anonymous single-column projection may
still carry its explicitly bound row ID on each member. Repeated rows, expanded
wide cells, generated or grid sources, and unbound inputs retain no row ID, and
member lookup uses the projection metadata rather than rescanning the source.

`ColumnProjection::numeric_names(&DataFrame)` shares existing discovery through
`DataType::is_primitive_numeric()`, preserving source order and typed empty/all-null
numeric fields. Explicit selections do not invoke discovery. Selected projections
retain raw identities; both forms remain non-native-slot inputs, including
one-column collections. Boolean and ID grids retain row-major order,
per-dimension shape checks and no row-ID
repetition. Empty selected names keep their raw identities; only direct-local
empty names receive the existing `Column N` display fallback.

The native label policy is readable through borrowed `Plot<K>::get_labels()`;
`Labels::is_humanized()` and `Labels::get_aliases()` expose mode and stored aliases
without validating display text. Native label configuration retains binding-time
projections of original names independently of authored aliases. Replacing an
authored policy clears its old aliases while retaining captured field and
generated-position names; exact aliases of original string keys apply to their
local renderer projections. A Canvas applies its authored policy to each actual
captured panel independently. No foreign key registry or table is needed at
render time. Label/facet edits on a split Plot/metadata pair restore the matching
adapter before splitting again so its policy caches stay synchronized.

### Common Value Semantics

- Ordinary primitive integers/floats normalize to f64 with ordinary rounding,
  without a losslessness gate or general strictness switch. Null remains distinct
  from present NaN, infinity and signed zero.
- In supplied distribution summaries and profiles the first dimension can
  be a numeric or temporal position. Use `RawKeyValues` for explicit ordinal
  keys. Series and facet labels are discrete: retain exact integer keys,
  including through recipe replacement. Never infer an axis from these
  labels. An explicitly typed `AxisValues` keeps its declared type.
- Binding does not compact, sort, impute, aggregate, infer tests, parse strings or
  invent temporal units. Native families retain their own statistics, validation
  and applicability. In particular, Line, Trajectory and LinePath keep their
  different native ordering meanings; sample bars apply the selected native summary.
- For Line, Trajectory and LinePath, the core and both Rust adapters expose
  `gaps(GapPolicy)` and `get_gaps()`. Python accepts the `gaps=` keyword and
  the corresponding methods with `"family_default"`, `"break"` or `"connect"`.
  Preserve the input slots, including null and NaN, for native preparation.
  The optional full recipe field `gaps` defaults to `"family_default"`;
  reapply it to the replacement data. Style transfer leaves the receiving
  observation policy intact.

- For explicit `WeightKind::Frequency`, bind the integer column before any
  numeric conversion. Keep nullable source information and original field keys;
  sample bars reject null, negative or noninteger counts. Use `FitWeights::Frequency`
  and an integer `DataRole::Weights` throughout selection, readback, capture and
  replacement. Duplicate counts are valid. Case weights use `FitWeights::Numeric`
  and require finite nonnegative relative masses. A full sample recipe keeps
  `weights` and `weight_kind` together. Omission of the kind means case weights.
  Style application leaves weights on the destination.
- Explicit authored-layer frequency weights use the same protocol. The core
  `Layer::weights` accepts numeric masses or native `IntegerValues`
  (`FitWeights::Frequency`); the ndarray and Polars `LayerAdapter` keep numeric
  `.weights(...)` selectors and add `.frequency_weights(WeightInput)` which
  chooses and reads exact integer columns before any f64 conversion, plus
  `.sampling_units(CategoryInput)`. Python `Layer` and `Drawing.add` accept
  `weights=`, `weight_kind="case"|"frequency"` and `sampling_units=`; the
  default `case` never guesses frequency from integer appearance. Native
  `DataRole::Weights` readback is `DataPayload::Integer`/`IntegerValues` for
  frequency and `DataPayload::Numeric`/`NumericValues` for case mass;
  `DataRole::SamplingUnits` retains category/raw keys. `Layer::values`,
  `Layer::integer`, `DataRoleInfo.source` and statistics callbacks all see the
  same original source, slots, row IDs and validity. The layer checks alignment;
  invalid frequency rows and missing or unavailable sampling keys identify the
  role and original row. Full recipes retain the `weight_kind`
  choice, exact integer `weights` request and `sampling_units` keys with their
  original selectors; built-in `Stat::summary` recipes round-trip and rebind
  replacement sources with exact frequencies, original sampling keys, slots,
  IDs and membership. Missing `weight_kind` still reads as case weights, old
  numeric recipes remain compatible, and style application leaves receiver
  data bindings untouched. Process-local function recipes still fail export,
  while explicitly unsupported point reductions report their role and do not
  advertise frequency outputs. Reading layer roles exposes all actual bound
  values, including frequency weights and sampling units.
- String keys remain exact. Native categories use first-observed non-null levels;
  explicit Labels/CategoryOrder remain native presentation policies. Ordinary
  `CategoryInput` text-category roles keep rejecting numeric and Boolean inputs;
  no implicit numeric-to-category formatting or continuous hue is introduced.
- Scatter (`nd::Scatter`, `pl::Scatter`, Python `scatter`) admits numeric, exact
  temporal, or categorical / explicit `RawKeyValues` coordinates independently
  on `x` and `y` (via `AxisInput` and `AxisSeriesInput` in Rust adapters;
  preserving wide multi-column numeric `y` expansion and keeping `scatter_cells`
  numeric). Ordinary Line (`nd::Line`, `pl::Line`, Python `line`) admits
  numeric, exact temporal, or categorical / explicit `RawKeyValues` `x` while
  keeping `y` quantitative (`LinePath`, matrix, and cell-paired inputs remain
  unchanged). Numeric columns still default to numeric axes; explicit
  categorical large integers (such as `2^53` and `2^53 + 1`) stay exact
  `RawKeyValues` without passing through `f64`.
- Discrete `group` and `hue` roles (`PlotAdapter::{group, hue, group_cells,
  hue_cells}`, `LayerAdapter::{group, hue}`, Python optional `group`/`hue` plot
  channels, and Python `Layer` `group`/`hue`) use `binding::DiscreteKeyInput`.
  String/Categorical/Enum inputs continue on the plain `CategoryValues` string
  path. Exact integers (never converted through `f64`, keeping `2^53` and
  `2^53 + 1` distinct), unitless finite floats, and Booleans bind as exact
  `RawKeyValues` attached to `CategoryValues` via `with_raw_key_values`,
  preserving partial nulls, chunks, reversed/strided views, source slots,
  same-column/same-source deduplication, display labels, picking `GroupKey` and
  `MemberKey`, and recipe rebinding. Measured numeric inputs carrying a physical
  unit and present non-finite floats are rejected.
- SourceRows uses exact present nonnegative integer IDs fitting usize, followed by
  native uniqueness. IDs never pass through f64. Source slots, explicit IDs,
  category codes and generated positional identities remain distinct.
- Empty vectors/zero-row matrices retain their structural meaning. Native consumers
  decide whether a useful plot exists; an explicitly empty variable selection
  still fails. Checked products and fallible adapter buffers do not promise
  recovery from all allocations in native constructors or foreign libraries.

### ndarray Views And Validity

`crates/lichtung-plot-ndarray/src/source.rs` retains safe borrowed descriptors
behind a sealed ArraySource context, never unsafe pointers or an eagerly copied
project-owned table. `input.rs` and `snapshot.rs` bind selected roles in logical
index order. Support transposes, reversed/strided axes, Fortran storage and
caller-created broadcast views without requiring contiguous storage. Scalar,
dynamic-rank and higher-rank inputs are not implicitly flattened.

Sealed primitive elements admit f32/f64, signed/unsigned integer widths through
128 bits, isize/usize, String/&str and bool with their supported Option forms.
Role support remains distinct; a homogeneous numeric table does not become a
categorical table. Complex/custom/semantic elements require upstream projection.

An ordinary `(values.view(), present.view())` pair accompanies its values at the
same binding operation. Exact rank/shape must match in every dimension, not just
flattened length; strides may differ. True means present, unlike NumPy's
true-means-hidden mask convention. Option absence and false validity both retain
null slots. Composite roles nest each masked variable intact, for example a
category/series target `((category, present), series)`; masks are never guessed as
a second categorical variable. IDs and alpha coefficients still require present values.

The workspace pins ndarray 0.17.2 with defaults disabled and only std; no BLAS,
Rayon, serde or matrixmultiply threading feature is requested.

### Polars Logical Dtypes

`crates/lichtung-plot-polars/src/input.rs` resolves fields/direct variables;
private numeric/category/Boolean/provenance modules normalize only admitted logical
dtypes, including empty inputs, before materialization or physical interpretation.

| Role / dtype | Meaning |
| --- | --- |
| Numeric Int8/16/32/64/128, UInt8/16/32/64/128, Float16/32/64 | Ordinary f64 normalization; preserve null/nonfinite identity. |
| Category String, Categorical, Enum | Exact actual strings, never dictionary codes. Unobserved levels are not rows; Enum schema order is not an implicit CategoryOrder. |
| Boolean | True/false/null, not numeric 0/1. |
| Numeric/category/Boolean Null | Explicit role chooses an all-null snapshot with the original logical length. Ambiguous trajectory x requires new_numeric_x/new_categorical_x or source-bound counterparts. |
| IDs | Exact checked integer values, rejecting absent, negative, oversized and noninteger values by logical slot. |
| Alpha | Present numeric coefficient in [0,1]; any admitted numeric dtype, never Boolean. |
| Temporal, Decimal, binary, nested, object, extension or unknown dtype | Unsupported implicit interpretation, including empty columns; project/choose units upstream. |

Typed iterators span chunks and sliced validity without rechunking or editing
caller data. Repeated ScalarColumns use their full logical length, including null
and zero length; materialization may allocate/populate an upstream cache. Numeric
casts are ordinary typed primitive casts, not NonStrict fallible-cast-to-null.
Categorical decoding retains original strict-cast error sources.

Only eager inputs are admitted; no LazyFrame, expression evaluation, IO or joins
are executed. polars-core 0.55.2 is pinned directly with defaults disabled and
dtype-i8/i16/u8/u16/i128/u128/f16/categorical features. A matching facade re-exports
these same types. No facade IO/lazy/cloud/dtype-full/ndarray bridge is requested;
upstream core still includes Tokio/async/Rayon dependencies.

## Wide, Grid And Alignment Units

Scatter/Line actual-x many-y constructors repeat x and use column identity as
default hue; Line also installs native group. Boxplot/Violin/sample Raincloud
repeat category and use column identity as positioned series. Numeric x such as
`[0, 5, 20]` remains those actual coordinates, never row positions. Multi-y Line
bounds require matching row/column shapes and ordered variable collections; one
foreign pair is never reused for every series. Prepared native bounds retain
their original expanded slot semantics.

`indexed`/`indexed_from_data` on Scatter/Line explicitly choose zero-based row x.

For a single numeric vector, `Plot::line_indexed(y)`, both adapters'
`Line::indexed(y)` and Python `line(y=y, by_row_position=True)` generate a
`RowPosition` x for each input slot. A scalar field selection in
`Line::indexed_from_data` has the same meaning. Preserve source order,
including slots with an invalid response. Projecting groups or panels
keeps these positions. Keep y as a vector with its original provenance
and validity. There is no generated group or hue. A one-column collection
still follows rectangular expansion and retains its column identity.
Full recipes use `line` input mode `indexed_vector` with the y binding
alone and regenerate positions from the replacement length. Rectangles
retain `indexed` and their variable collection. Supplying x and selecting
row positions together is invalid.

`Plot::line_path_columns(x, y)` and `Plot::scatter_cells(x, y)` accept numeric
matrices of equal shape with at least one column. Use `NdArray<f64, 2>` for native
arrays. Both adapters expose `LinePath::columns`, `Scatter::cells` and the
corresponding `_from_data` selectors. Python takes `x_columns` with `y_columns`
or `x_cells` with `y_cells`. These pairs exclude ordinary coordinate inputs.
A path may share one numeric vector across all columns of the opposite
matrix. Its length must match the row count. A single-column matrix is
still a matrix. Scatter requires two matrices.

Pair cells in logical row and column order. Path markers at `(r, c)` and
`(r + 1, c)` belong to the same route, subject to gaps. Identify each
route by the original selected Y field, or X field when Y is shared.
Anonymous matrices use zero-based column positions. Scatter does not
infer groups or hue. Both modes align per-cell channels and explicit IDs
in row-major order. A point's `MemberKey::index` uses `(row, column)` in
the selected rectangle. The underlying `members(slot)` preserve the
original array indices or source fields and rows, including a shared axis's
row projection. Full recipes use `columns` or `cells` with separate `x`
and `y` references; `scope = "rows"` denotes a shared vector. Recheck
the shapes and regenerate column keys after replacement.

In projected panel draws, `x_collection` selects the X rectangle and
`collection` the Y rectangle. A common vector uses a row field instead.
Apply the same row selection to both axes before pairing. Keep the original
cell indices when a facet skips rows. A parent row ID survives a one-column
projection; it cannot identify multiple cells.

`Plot::line_path_series`, both adapters' `LinePath::series` and Python
`line_path(series=...)` take ordered `(key, x, y)` entries. In a source-bound
entry, put the local table after the key (`LinePath::series_from_data`).
Each key is unique. Each pair has matching positive lengths and preserves
row order; lengths may differ between pairs. Preserve exact temporal axes.
Numeric units within each axis must agree up to affine conversion. Apply
`gaps` independently. A declaration has one X and one Y per original key.
Those two references share a domain; different keys have distinct domains
even with equal lengths. Use `DataRoleRef::group_key()` or
`reference.group_key` to choose one. Role-only lookup fails on ambiguity.
Global source IDs and aligned channels follow declaration order, then local
row order. A group's original member addresses remain local. Picked paths
retain ordered segment keys under the default connection too. For independent
paths, a marker or connector refers to the original coordinates of its own
group. A field used for both axes counts once per observation. Distinct fields
keep separate entries, and skipped observations are excluded.
Recipe mode
`line_path.input.series` stores an ordered array of `level`, `x` and `y`
records, each with its own alignment domain. Each replacement pair can
change length independently.

`HistogramInput::sample_sets`, `Plot::boxplot_sample_sets` and
`Plot::violin_sample_sets` take an ordered sequence of `(key, values)`
entries. Supply at least one entry. Each vector must be numeric and
nonempty, and each raw key must be unique. Lengths may differ.
Both adapters offer `sample_sets` and `sample_sets_from_data` on the
corresponding family. Python takes
`sample_sets=` with `(key, values)` or `(key, table, column)` entries.
Each sample set defines a histogram group or a box or violin category.
Use the original key to select each `Samples` (histogram) or `Value`
(box or violin) reference. Its observation domain is local to that key.
Additional observation channels and explicit IDs follow set order and
then local row order. Preserve original units on readback; measured sets
use affine conversions into the first vector's unit for joint analysis.

In sample-based box and violin plots, the aggregate member key is the
category or, with a series channel, the observed `(category, series)`
pair in that order. A series group selector still selects that series
across categories. Observation marks keep their original sample address.

Histogram mass vectors use `sample_weights` on the input, plot or adapter,
`sample_weights_from_data` on an adapter, or `weights=` in Python. Match
by original key, requiring one aligned vector per set. Do not broadcast or
silently assign unit weights to a missing group. Each `Weights` reference
shares its set's domain. The active bin scope determines which sets train
edges together. The default trains once per panel. A recipe's `sample_sets`
array stores `level`, `values` and optional histogram `weights` for each
set. Resolve and validate each entry independently on replacement.

`columns`/`columns_from_data` on Boxplot/Violin/Raincloud explicitly choose column
categories with cell samples. `indexed_numeric_from_data`,
`numeric_columns_from_data` and Matrix `numeric_from_data` explicitly discover
supported numeric columns in schema order; Polars excludes untyped Null from
discovery. Ordinary selection/`..` includes unsupported fields and fails rather
than silently discarding metadata. Explicit numeric selection can resolve Null.

Source names/indices remain raw selected identities. Direct collections/matrices
use stable local ordinals with supplied names or positional display defaults.
Duplicate nonempty display names retain native collision validation, not merging
or silent renaming. Generated field identities avoid source-name collisions and
do not introduce reserved selector strings. Later setters replace native roles;
the adapter never restores a replaced group/hue/series implicitly.

Matrix `from_data(source, columns)` and `numeric_from_data(source)` keep the
ordered square contract: at least two variables, plus explicit numeric discovery
in source order. Both adapters also provide
`Matrix::pairs_from_data(source, x_columns, y_columns)` for the ordered
rectangular Matrix. Each axis is an ordered nonempty selection unique by
original key; a 1×1 rectangle is valid while the square still requires at least
two variables. A key shared across axes is one variable: it is captured once and
the same native `NumericValues` (values, validity, field key, source capture and
slots) is reused on both axes; a selected column is materialized only at its
first occurrence, and direct axes keep their existing direct bindings.
Inconsistent bindings with the same key report a native binding conflict rather
than becoming a diagonal by name. The Variables
directory lists X variables followed by previously unseen Y variables. Both
axes retain their actual ordered selection sources, including independent
selectors and original keys even when a key is shared, with slot mapping
`row * selected_width + column`; display aliases and labels never replace those
keys. Original slots, present/null validity, reversed/strided ndarray views,
unselected fields, direct inputs and source-bound lifetimes follow the other
wide bindings. Explicit selections and numeric-only discovery retain their
`BindingSelector`; unused columns are not materialized, while `..` includes
unsupported fields and fails as above. Empty or duplicate axis selections,
conflicting shared keys, missing/out-of-range selectors and unsupported selected
dtypes fail at binding. Full recipe capture and re-export retain both axis rules:
`..` re-expands on a replacement with a new column width, explicit key/index
order stays fixed, and shared fields reuse one capture without duplicate
bindings. `corner(bool)` forwards the native positional topology without
changing either axis order or key. `column_labels` addresses the unique
variables in X-then-new-Y order, and `matrix_tick_format` /
`NumericTarget::matrix_tick` address an original key on either axis (including a
shared key). `into_parts`/`from_parts` retain those keys and authored labels;
`data(DataRole::Variables)` exposes the native `VariableValues` directory, both
axis lists and corner state.

Ordinary hue/group/series/facet and observation-alpha bindings are row-scoped and
repeat by origin after expansion. Python uses `data.Wide.cells(values)` for
already-expanded slots and `data.Wide.columns()` for the actual generated column
identity. The two arguments of `facet_grid` choose their scopes independently.
Neither scope is inferred from lengths. For two rows and columns A and B, the
expanded slots are (0,A), (0,B), (1,A), (1,B); the ordinary row binding repeats
each row, cell binding consumes four values in that order, and column binding
uses A, B, A, B. Rust adapters' typed `_cells` operations bind expanded slots.
Their generated dimension operations are
`hue_columns`, `group_columns`, `series_columns`, `facet_columns_row`,
`facet_columns_column`, `facet_columns_wrap` and crossed
`facet_grid_columns_row`/`facet_grid_columns_column` with their `_cells` variants.
Cell facets include `facet_row_cells`, `facet_column_cells`, `facet_wrap_cells`,
`facet_grid_row_cells`, `facet_grid_column_cells` and `facet_grid_cells`.

Rectangular Heatmap cell `(r,c)` occupies slot `r*ncols+c`, x column c and y row r;
row zero displays at the top. Missing fill retains coordinates. `highlight_cells`
accepts same-shape Boolean rectangles/views, ordered source-column selections,
or explicit flattened cell variables; true adds a border independently of
validity. Grid IDs are exact
same-shape integer cells or explicit cell variables (Python
`source_rows(Wide.cells(ids))`, Rust adapters `source_rows_cells`), one unique ID per
expanded record. Row IDs are never repeated across columns. Shapes check every
dimension, including equal-product mismatches. Private metadata retains logical
rows and selected source-column origins independently of labels. Record heatmaps
retain native categorical-coordinate and duplicate-cell rules.

Grid `x_labels`, `y_labels` and Rust field/view-bound `row_labels` change display
only, without merging positions or becoming provenance. Python uses one
`y_labels` setter for both literal and bound row metadata. `column_labels` assigns labels
to selected/generated wide or Matrix variables without changing identity. Counts
must match. Adapter label edits share the current native Labels policy; successive
calls preserve each other. `.labels(...)` replaces the authored aliases and
fallback mode, with original captured position and variable names retained as
the defaults. Subsequent adapter calls do not resurrect replaced authored
aliases. Native collision behavior remains.

## Facets, Status And Independent Layers

Both adapter `LayerAdapter` values forward `stat_result()` and
`stat_result_with_operation(...)`, returning one `StatResult` for the layer's
unique observed group, plus `stat_result_group(&GroupKey)` and
`stat_result_group_with_operation(...)` for an explicitly selected original
group. `Stat::compute(layer)` remains the batch query returning every
observed group. Python `Layer.stat_result(group=..., cancel=...)` returns one
`StatResult` and reuses the shared GroupKey parser: `GroupKey.single(...)`
selects one complete original key (including a tuple-valued key), a non-tuple
raw key selects that single key, and a tuple or `GroupKey.tuple(...)` selects
the ordered group-then-hue combination. Ambiguous, unknown and empty selections
fail before any custom callback runs; an explicitly selected group invokes only
that group. A group result can own multiple actual scientific domains;
selection uses the original group key, never the domain count, and never mixes
domains or defaults to a group. `count_points` and `unique_rows` remain one
whole scientific table and reject explicit group selection.

`facet_row`, `facet_column`, `facet_grid`, `facet_wrap` and the Rust adapters' explicit scope variants
snapshot categorical bindings and construct native FacetSpec. `facet(native)`
forwards and caches the complete supplied spec. `facet_scales(policy)` requires an
existing facet and replaces its scales via the native method. Each new facet
replaces the whole previous selection with native Fixed defaults. Capabilities
and data-dependent native restrictions remain unchanged; Matrix/Marginal have no
generic faceting.

### Python Marginal Drawings

`marginal(data, x="t", y="v", joint=line_path, top=histogram, right=histogram)`
binds three drawings to the same paired rows. The constructor captures all
selected fields and independent Plot snapshots before invoking the first
panel function. A missing field on Right therefore fails before Joint can
run. Functions run in Joint, Top, Right order. Each of `joint`, `top` and
`right` also accepts a drawing as a later edit, with `draw_options` for a
native constructor. The central drawing receives X and Y. The two distributions
receive Value from X and Y respectively; a native histogram uses this as
its samples. Declare other fields on the draw. An existing Plot retains its
own observations. Changing parent IDs, hue or group rebinds the dependent
drawings as one edit and preserves independently supplied drawings.

Use `theme_in(theme, target=path)` and `get_theme_in(path)` on Matrix and
Marginal for the selected region's explicit theme. Clearing it with `None`
restores inheritance; rebinding a mounted drawing replays the parent edit.
Use `get_panel(PanelPath.root().marginal(MarginalRegion.RIGHT))` for a
detached snapshot after an explicit binding. Its physical X axis is the
statistic. Axis callbacks and live overlay callbacks follow the child, even
when regeneration changes its own layer count. The snapshot does not keep
the parent factory or its source table alive.

### Panel Draw Attached Fields

For an existing wide or rectangular Heatmap row split, Python
`plot.map_facets(draw)` and later draws on the resulting `Faceted`
repeat ordinary selected or direct fields
by source row in the original expansion order. `Wide.cells(vector)` supplies
one value per expanded slot, as do already captured native vectors.
`Wide.columns()` provides the original column identities only on a wide
split. Heatmap grid axes have positional keys, not column identities.
To change the unique observation IDs, supply `source_rows(Wide.cells(ids))`
using a flat cell vector or the exact selected rectangle; equal products
with different dimensions are not interchangeable.

Python `facet_map(data, *, row=..., column=..., draw=...)` resolves one
variable per side or explicit `layout.FacetVars.nested(first, second, ...)`.
`data.PanelDraw.function(f, numeric=..., category=..., boolean=..., id=...,
text_values=..., estimate_status=...)` takes mappings from local names to
independently selected fields. A bare
callable needs no fields. The callable receives a frozen `data.PanelData`
and returns one Plot. The read-only `data` mapping omits undeclared fields,
including grouping and identity columns. `slots` are parent observation
positions and `source_rows` are optional observation IDs. Native columns
keep their own source slots separately. Only the editable root needs the
original source for new selections; generated snapshots and frozen output
do not retain that table. A selected draw batch stages the receiver before
selection, invokes the callable on each actual member once in display
order, and commits only if every result succeeds and the receiver is still
current. A Python failure propagates the original exception object.

`text_values` accepts a native `TextValues` or an ordered list/tuple of
`Text`, literal `str` and `None`; string columns and category selectors are
never accepted as structured text. `estimate_status` accepts an
`EstimateStatusBinding`, direct canonical status names, a Boolean selector or
values, or an explicit category mapping declaration such as
`{"kind": "category", "values": "state", "mapping": ...}`; null Boolean or
category values, unmapped categories and absent declarations fail rather
than inventing statuses. Declaration dictionaries accept only `kind`, `values`
and, for category declarations only, `mapping`. Projected `PanelData` reads text
through its `data` mapping, `values(DataRole.LABELS)` or
`text_values(selector)`, and statuses through
`values(DataRole.ESTIMATE_STATUS)` or `estimate_status(selector)`.
`TextValues` and `EstimateStatusBinding` expose their aligned `row_slot` and
original `source_slot`. Python `Plot.with_estimate_status(binding)` attaches
the projected declaration on PointInterval, Coefficient and Forest while
preserving its original Boolean or category input and complete ordered
mapping; `labels_at` accepts the projected `TextValues` directly. Python
recipe bindings accept a native `EstimateStatusBinding` both directly and as
a value in an ordinary nested binding dictionary, forwarding the native
declaration without flattening it to canonical status strings or category
data.

On an existing row-faceted plot, Python `plot.map_facets(draw, draw_options=...)`
constructs an independent root. A constructor can take its required roles,
coordinates or primary sample input from the plot's captured observations.
Explicit arguments take precedence. For `PanelRole.DATA`, an exact selector
with the same source and interpretation uses its existing captured role;
additional selections read the table at attachment. A collection is one
selection: never assemble a new collection from earlier scalar captures
or individual members of another collection. An alias is never an
implicit positional role. No grouping field is added to the projection
merely because it selects a panel.

Without an explicit `grid`, a Heatmap constructor inherits missing `x`, `y`
and `fill` roles as cell records. A subset of a grid keeps its original
position keys, including at missing fills. Unobserved intersections of
the two axes have no observation slot or ID.

For a direct native constructor, `draw_options` binds its actual keyword
arguments. A second primary `data` is invalid. Constructor positions that
admit temporal axes (scatter and line x/y, line_path x/y, trajectory x)
accept exact date, instant and duration selections with the same semantics as
direct constructors; numeric-only positions reject temporal values. Resolve
table selectors and direct observation vectors once, including the sampling
units of an explicit bootstrap policy. For `scatter(points=..., unpack=...)`,
unpack the domain objects once at attachment into two numeric vectors.
The projected drawings and later subtotals use those vectors without keeping
the objects or unpack function alive. Capture the constructor as a Full Plot
with positional references to these attached fields. The panel and any
subtotal run that declaration on their own members. The same protocol applies
to `map_facets` and `facet_margins`; take the receiver snapshot before
reading options. Function and recipe declarations take no extra options.

For a univariate region, Histogram and ECDF take `samples` from Value.
Dotplot and Rugplot take `value` from that same measurement. On paired
regions, `summary_line`, `area` and `horizon` receive X and Y as `x` and
`value`; `stem` receives `position` and `value`. Both ellipse constructors
take the actual X and Y pairs. Explicit constructor arguments and exact
roles take precedence. Keep a constant baseline on the drawing and project
a bound baseline with the observation slots. Supplied covariance matrices
and supplied dotplot summaries own their independent input domains.

For columnar Histogram and Raincloud geometry, project only the bins or
summary (including summary hue). Resolve KDE, rug, density and point
arguments once through the ordinary constructor. Selectors use only
`kde_data`, `rug_data`, `density_data` or `point_data`, respectively;
without a component source supply direct vectors. Retain the selected
native columns, not the auxiliary tables. The ordinary completeness,
sample/geometry exclusion and within-component length rules apply.
Selecting geometry excludes implicit sample roles from an existing split.

For a projected Matrix supply `variables` or both `x_vars` and `y_vars`
as explicit ordered column selections. A square Matrix also accepts a direct
two-dimensional `variables` input or explicit numeric discovery. Marginal
takes `x` and `y` or inherits the available positional roles. Regional
recipe inputs are projected again on each host's actual members, retaining
native `TextValues` and `EstimateStatus` declarations for regional functions
and recipes. A regional factory makes the draw process-local even if
currently masked.

Line and Scatter draws accept an ordered `y` collection with an explicit
`x` or `by_row_position=True`. Boxplot, Violin and Raincloud samples accept
a `value` collection with `category` or `by_column_name=True`. In generated
mode, omit the collection and set `numeric_only=True` to discover it.
A square Matrix accepts the same discovery flag instead of `variables`.
Discovery uses the logical source axis at attachment, including columns
outside the parent's roles. Existing draws and later subtotals reuse the
capture. Column order and typed identities follow the ordinary constructor.

A draw that expands a collection projects the selected parent rows first.
Generated row positions use the original zero-based row positions. Cells
follow row-major order; row-scoped coordinates and channels repeat their
original source slots. One column preserves the parent's observation IDs.
Multiple columns create a new cell domain without inherited IDs.

For a Heatmap facet draw, `grid=cols["b", "a"]` selects ordered numeric
columns. Gather the panel or subtotal's actual parent rows before expanding
the cells. Grid positions are local; even missing cells retain their original
row slots, field identities and validity. On a previously expanded parent,
one column keeps the observation IDs, not IDs for repeated source rows.
A directly supplied two-dimensional grid has its own row domain even when
its length matches the parent. Grid and record coordinates are exclusive.

Python `facet_map`, `plot.map_facets`, `Faceted.map_facets` (replace and
overlay) and `facet_margins` also accept an existing `Plot` instance as
`draw`. Snapshot its native configuration, independent source bindings,
observation identities and callback roots once per declaration; each target
mounts its own editable occurrence. It consumes no projected parent fields or
IDs, so parent `source_rows` rebinding leaves its rows unchanged, and later
edits to the original `Plot` do not alter mounted snapshots. `draw_options`
with a `Plot` is rejected like for `PanelDraw`. Deleting a live overlay layer
or replacing a subtotal releases only the callback roots no longer referenced.
Full capture records `draw.plot` and rebuilt maps retain later edits.
The Python constructor `draw=lp.Drawing` takes only its optional `axes`
through `draw_options`. It consumes no observations and inherits the parent
theme. Use free scales for an axisless drawing. An explicitly supplied
`lp.Drawing()` instance retains its own construction defaults.
Supplying a complete Histogram or Raincloud `geometry` to a constructor
also produces an independent drawing. Its bins, density and points retain
their own membership rather than being indexed by the parent row slots.
Like other constructor draws it inherits the actual parent theme.

A Raincloud supplied with the complete `RaincloudGeometry` returned by
`stat_result()` captures one native input, also in an independent `draw.plot`:

```toml
[plot.input.geometry]
result = { binding = "geometry" }
```

`result` is exclusive with all component and dimension fields. Its role is
`plot.input.geometry.result` (Python value type `raincloud_geometry`), with
no shared row dimension. Like a complete `FormulaBox`, it can select one
named member by `key` or one ordered member by signed `index`. Reading and
editing need no input. Check and build require a native `RaincloudGeometry`
in memory, not a table or file. Use its summary, density and points together,
including current result domains, original member slots, optional profiles
and point IDs. Do not refit or serialize samples, geometry values or images.
Re-extraction retains the whole binding and selector even when the replacement
is a directly supplied geometry without result domains. Ordinary columnar
geometry still captures its separate fields and dimensions.

Python `data.PanelDraw.recipe(recipe, bind={"data": data.PanelRole.DATA})`
snapshots a Full Plot. Resolve the effective binding chain against the
supplied table, capturing only the selected vectors. Rebase positional
addresses on the projected columns while preserving the original external
selectors. The child cannot fall back to a file. `X` and `Y` require actual
parent axis roles, numeric or temporal; `VALUE` requires a numeric parent
role. Temporal `X`/`Y` roles and `DATA` selections preserve exact dates,
instants and durations, timezone/offset/fold, declared elapsed unit, original
field keys, source slots and observation IDs without numeric or string
conversion. Structured Scatter `TextValues` labels and PointInterval,
Coefficient and Forest `EstimateStatus` declarations retain their native
trees, missing versus empty labels, original Boolean or category source and
complete ordered mapping across `DATA` projection, margins and Full recipe
rebuild; no status role is created without an explicit declaration. Function
draws read temporal roles through
`s.values(DataRole.X).axis()` or its Y counterpart; `s.x` and `s.y` remain
numeric-only. On a restored root, use only declared inputs and explicit new
vectors. Mapped dimensions and explicit category fields retain typed raw
keys, including integer and Boolean levels, on rebuild.

`data::PanelDraw::function(f)` retains the direct function declaration when no
extra input is required. A draw declaration may also attach independent named
fields with chained `numeric(alias, NumericValues)`, `category(alias,
CategoryValues)`, `boolean(alias, BooleanValues)` and `id(alias,
IntegerValues)`; each returns the declaration and exposes the field through the
ordinary named lookup (`s.numeric(alias)`, `s.category(alias)`,
`s.boolean(alias)`, `s.id(alias)`). Adapter selectors resolve against their
actual source before these core values are attached. Attached fields accept
named aliases only: a string is always an independent alias rather than a
fixed `DataRole`, and role selectors, blank aliases, duplicate aliases and
wrong actual lengths are rejected by the existing panel input protocol before
projection. The adapter or caller binds the declaration onto the base
`PanelInputs` once per draw batch; binding uses a copy, preserves the base
alignment and `SourceRows`, and never lets attached columns' internal
observation IDs replace the base identities. Projection applies the base slots
to all bound fields together, retaining each column's original source slots,
aligned `row_slot`s, raw categorical keys, exact integer IDs and nullable
Booleans. The projected `PanelData` then goes to the unchanged generation
callback, which consumes only that projection and does not merge fields again.
Binding shares the attached value handles rather than cloning observation
buffers; projection selects the requested members.

Core and adapter plots can reapply an ordered clone of `get_facet()` via
`facet(spec)`. Full `plot.facet` declarations store explicit `row_order` and
`column_order` as nonempty arrays of original raw keys, including e.g.
`column_order = [1, "all", {key=["N","all"]}, true]`. `row_order` requires
a row binding; `column_order` requires a column or wrap binding. Each rebuild
checks completeness and uniqueness against the rebound dictionary, never
the prior physical slots or rendered labels. `plot.facet.space` selects `"equal"`
(default), `"by_x_span"`, `"by_y_span"` or `"by_both"`. The declaration
retains the policy only. Rebinding trains the new windows and recomputes
their physical track weights, independently of `scales` and display order.

Full native Plot recipes store an explicitly declared `plot.facet_shrink`
as a boolean, including `false`, with or without `plot.facet`. Omission keeps
the family default. Rebuild trains on the rebound observations according to
`02_RENDERING_CONTRACT.md`; the setting is not a style or saved numeric range.

For independent plots, each Rust adapter implements `layout::FacetPlotSource`
on `PlotAdapter` and re-exports `Faceted`. `Plot::facet_series` and
`Faceted::replace_panel` take the already-bound native plot by move or
snapshot. A borrowed adapter keeps its lookup context; the acquired plot
keeps its role identities and selections without borrowing the context.
A single iterator of `&dyn FacetPlotSource` may mix native and adapted
families. The composite follows the [layout contract](05_LAYOUT_SYSTEM.md).

Both adapters keep the core `Faceted` type and add
`Faceted::map_grid(source, row, column, draw)` through the hidden core
`data::FacetGridDraw` extension point. A side accepts one categorical selector
directly or `layout::FacetVars::nested` of two or more. ndarray selects with
logical column indices or direct one-dimensional views/validity pairs; Polars
selects with exact field names or borrowed direct Series/Column. Fields remain
distinct by original identity across both sides. The draw is the adapter's own
`PanelDraw::function` (which may declare no attached fields) or
`PanelDraw::recipe(&recipe).bind(name, role)?`. Use the same explicit column
declarations for either draw. A `PanelRole::Data` substitution selects keys
from that projection; an alias is not a new source key.

`PanelDraw::numeric`, `category`, `boolean`, `id` and `source_rows` declare
only the inputs a callback may read. They accept an adapter source selector, a
direct variable or an already native value; IDs remain exact nullable integers
and never pass through f64. One `map_grid` call binds all selected source
columns in one capture batch, reads only those fields, and snapshots them into
the core `PanelInputs`/`PanelDraw` contract. The parent table's actual row count
establishes the observation domain, so an empty declaration still projects and
draws real panel membership and supplied source rows. Every facet field,
declared column, direct variable and source-row map must match that parent
length; duplicate `source_rows` declarations fail instead of overwriting.
Aliases never replace original keys or selectors: all source-bound roles
including exact `id` retain their capture batch, selector, original name/key,
validity and original slots, and direct variables keep independent direct
captures. The resulting immutable `PanelData` projection exposes only declared
draw columns and never reopens a source. Structural wrong-column, wrong-length,
missing-field and conversion failures reject before the first factory call.
Facets remain occupied combinations with the core mapping, margins, orders and
parent `source_rows` rebinding behavior.

`PlotAdapter::map_facets(&self, draw)` reuses the plot's existing split and
returns a native `Faceted`. A function may be passed directly. An adapter
`PanelDraw` may also bind named fields but cannot replace parent roles or IDs.
On a wide or rectangular Heatmap split ordinary attachments repeat by source
row, including nullable exact `id` fields. These fields are data, not unique
observation identities.
Already native vectors address the actual observation slots. After `into_parts`
and restoration without data, new direct fields still work; new table selectors
require a retained source.

### Marginal Draws

The ndarray and Polars `Marginal` and `MappedMarginal` adapters accept
`joint(draw)?`, `top(draw)?` and `right(draw)?` in any order. Each returns
`MappedMarginal`. Pass an adapter or core `PanelDraw`, a bare panel function,
or a native `Plot` by value or reference. Named fields bind once before the
paired selection; only the parent can supply observation IDs. Joint receives
`X` and `Y`, Top receives `Value = x`, and Right receives `Value = y`.
The measurement is horizontal on Top and vertical on Right, including
the observed values of a Q-Q plot.

Changing `source_rows`, `hue` or `group` regenerates projected children
synchronously and preserves independent drawings. `panel_draw(region)`
reads the declaration and `get_panel(&path)` snapshots the actual child.
`into_parts` and `from_parts` preserve the declaration and binding metadata.
After disconnection, new fields must use direct inputs, not table selectors.

### Matrix Draws

The ndarray and Polars `Matrix` and `MappedMatrix` adapters accept
`diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?`
and `pair_mark(x, y, mark)?` by original typed `RawKey`. Each returns
`MappedMatrix`. A mark accepts the adapter or core `PanelDraw`, a bare panel
function, a native or adapter plot, a structural core `plots::MatrixMark`, or
the adapter `MatrixMark` (`Blank`, `Pair` or `Draw`). Named fields bind once
against the Matrix observation domain before mounting; only the parent can
supply observation IDs. Native selection order, corner masking and revival,
strict original-key paths, and `Blank`/`Pair` semantics follow
`02_RENDERING_CONTRACT.md`.

`MappedMatrix` adds `clear_pair_mark(x, y)?`, fallible `corner(bool)?`,
`panel_draw(&path)` and `get_panel(&path)`; `source_rows`, `hue` and
`group` regenerate only affected projected children and preserve independent
drawings. `panel_draw` reads the effective core declaration, and
`get_panel` snapshots the actual child. Bound region draws are native core
`PanelDraw` declarations, so Full capture retains their rules, attached
fields and original selectors, and rebuilding with a replacement table applies
the new binding domain; process-local functions still fail capture at their
rule path. `into_parts` and `from_parts` preserve the declarations and binding
metadata. After disconnection, new fields must use direct inputs, not table
selectors.

PointInterval/Coefficient/Forest status is explicit: Boolean true/false maps to
Estimated/NotEstimable; categorical status uses an exact supplied mapping.
Null/unmapped status fails at binding; numeric absence never infers availability.
Native `estimate_status(iterator)` forwards unchanged. Binding null numeric tuples
must not reject a plot before a valid later availability setter can be applied.

PointLayerAdapter and BarPointLayerAdapter own direct `new` and independent
`from_data` constructors. Coordinates/category/value roles align only within that
layer, not with the main plot's count or source. Point-layer labels and bar-layer
series resolve locally, without inherited hue/facets or SourceRows. Exact native
paint, radius, alpha, legend identity, text layout and public accessors retain
native behavior. Bar point-layer construction requires only category/value;
its optional series, color and radius edits preserve independent source scope
and explicit presence. Layer conversion ends lookup and moves the native
layer; PlotAdapter `point_layer(impl Into<NativeLayer>)` also accepts native layers.
Native Plot setters keep their original exact native arguments and family bounds.
Both point-layer adapters also expose independent routing: `.facet(cell)`,
`.target(target)`, `.split(field)` and `.split_grid(row, column)` replace the
native route; `split` and `split_grid` bind only that layer's own source or
direct values, validate length against the layer's own points, and preserve the
original field, selector and source identity. `get_target()` and `get_split()`
read the native declaration back. Routing agrees with the host's original
line or ordinary bar panels; it never resolves from the parent plot's fields.


Scatter and PointLayerAdapter bind `labels_at(values, PointLabels)` against
the receiving owner's original rows. `binding::LabelInput` admits category
inputs, native `data::TextValues` and `data::LabelValues`. ndarray also accepts
one-dimensional views of owned or borrowed Text, optionally nullable and/or
paired with a logical validity view. Polars resolves names in the retained
frame and snapshots borrowed Series or Column values at the call. Preserve
the actual field, selector and validity; pass the original strings or native
trees to the [rendering contract](02_RENDERING_CONTRACT.md) for validation.
Structural lookup and alignment failures retain the adapter error type.

Python `Scatter.labels_at(values, *, layout=None, color=None, alpha=None,
syntax=None)` replaces the binding atomically. Line's append-only
`point_layer` takes `labels_at=` with `label_layout`, `label_color`,
`label_alpha` and `label_syntax` on the independent layer. These options
require `labels_at`; the literal `labels=` slot is mutually exclusive and
retains its category contract. `label_text_layout` is the layer fallback.
`PointLayerAdapter.get_point_labels()` and Python `get_point_labels()` on
the supplemental Layer or data-label Element return the bound requests.

Python ordinary Line and Bar/HorizontalBar `point_layer` also accept keyword-only
`facet=`, `target=`, `split=`, `split_row=` and `split_column=`. `facet` uses
the shared typed address parser (single raw key, crossed/typed address or
one/two-level address tuple); `target` accepts `"all"`, one `PanelPath` or a
non-empty sequence of paths. At most one of `facet`/`target`, `split`, or the
paired `split_row`/`split_column` may be supplied. Both split forms read only
the supplemental layer's own data or direct values, with the same original
source selection and row order; they never query the host plot's fields.
Binding finishes with native `layer.validate_route(&plot)` before commit: bad
keys, dimensions, lengths, nulls or empty intersections leave the host
unchanged, original Python exceptions propagate, and a reentrant host change
fails the stale preparation. `Layer.get_point_target()` reads `None`, `"all"`,
a `FacetCell` or a tuple of `PanelPath`s; `Layer.get_point_split()` reuses the
`FacetBinding` `get_wrap()`/`get_grid()` readback. `DataRole.SPLIT` (and
`FACET_COLUMN` for the second grid side) expose the same original selections,
and Full recipes save/rebind the point layer's own target or split bindings.

A selector uses the receiving source. A Python list or tuple admits `str`,
`Text` and `None`. A string-only input stays a string column. If any item is
Text, snapshot a `data.TextValues` column, importing just the strings under
the explicit syntax (literal Text otherwise). `DataRole.LABELS` exposes
the original payload through `DataValue.value`; `DataValueType.TEXT_VALUES`
supports indexing, validity and iteration, including explicit empty Text.
A captured TextValues can be rebound without parsing. Import failures on
mixed sequences retain the original slot or row ID and UTF-8 source span.

Both adapters forward `series_key(elements::LayerKey)` and borrow the native
request through `get_series_key()` only for `kind::SeriesKey` (Scatter and
ordinary Line). The [whole-series key rules](08_GUIDE_SYSTEM.md#whole-series-keys)
apply before and after handoff to the native plot.

Python exposes `series_key(key)` and `get_series_key()` on those same
two families. `str` and native `Text` select `Label` (read back as `Text`),
the Python singleton `False` selects `Hidden`, and `None` selects `Auto`.
Reject `True` and non-Boolean substitutes such as `0` or NumPy booleans.
`overlay(plot, key=...)` and `add(layer, key=...)` use this conversion too:
omit `key` to inherit the source request, or pass `None` to reset it on the
attached instance. A failed conversion does not replace a request or append
a layer. Reentrant changes to the host or source plot during target or split
resolution invalidate the pending attachment.

## Alpha And Independent Selector Tables

`point_alpha`, `line_alpha`, `fill_alpha` on Rust adapters accept a fixed f64 coefficient,
actual numeric observation values, or an unchanged native AlphaEncoding on
the corresponding native target capability. Ordinary foreign values use row
origins; `_cells` selects expanded slots. `_single` explicitly broadcasts
exactly one bound value; ndarray distinguishes fixed `0.5_f64` from selector
`0usize`. Constant columns are not inferred Single. All raw coefficients
must be present, finite and within [0,1].
Native target/unit/schema applicability remains preflight-owned: e.g. Line stroke
alpha is series-scoped, not observation-scoped. No row-to-series reduction occurs.

`_linear(binding, domain, range)` delegates to the native linear factory.
`_map(binding, mapper)` supplies native NumericValues to a FnOnce returning native
Result<AlphaValues>; `_map_categories` supplies native CategoryValues. Callers can
choose native linear/log10/continuous/threshold/categorical factories without
constructing converted foreign values themselves. Mapper output length must match
its bound variable. Wide row mappings materialize once before selection/repetition,
retaining the full declaration and callback timing; cell mappings materialize
from explicit cell values. No callback survives into rendering/replay.

`_keyed(keys, values)` and `_keyed_from_data(source, keys, values)` bind ordered
`(plot_field, source_binding)` category selectors for exact actual series/aggregate
and optional facet keys. Independent tables resolve at the call, retain no borrow
and do not replace the main source. Histogram `fill_alpha_bins(lower, upper,
facet_keys, values)` and its source form use exact native intervals, never sample
inference or approximate edge matching. Native tuple uniqueness/completeness rules
apply; unused pooled tuples do not create marks.

`_columns(column_key, other_keys, values)` and independent source forms resolve
the generated dimension without a magic field string. Keys are raw Polars selected
names, ndarray selected indices, or zero-based local ordinals for direct
collections/matrices. Numeric/category mapped `_single_map`, `_cells_map`,
`_keyed_map`, `_columns_map` and Histogram `_bins_map` variants retain these units;
independent keyed/column/bin forms end in `_from_data`. Native Theme reset remains
`AlphaEncoding::theme()` in the ordinary one-argument method, not a compatibility
reset wrapper. Alpha zero preserves scientific membership.

Python uses one setter for each of the three targets: an ordinary observation
binding, `Wide.cells(values)`, `fixed=coefficient`, `single=variable`, or
`None` to restore theme opacity. Exactly one input form is required. For a bound
variable, at most one of `linear`, `log10`, `threshold`, `continuous`, or
`categories` may be supplied; fixed opacity and theme reset accept no mapping.
`scales.Alpha.keyed(values, keys=...)`, `Alpha.columns(values, column_key=...,
other_keys=...)`, and Histogram `Alpha.bins(values, lower=..., upper=...,
facets=...)` declare the independent selector units of the corresponding
native bindings. Each declaration also accepts `data`: omission looks up the
plot's main source, while explicit `data=None` accepts only direct values.
An independent source never falls back to the main source.
`get_point_alpha`, `get_line_alpha`, and `get_fill_alpha` return owned native
encodings, usable directly as another setter input without reevaluating a
mapping or querying a source. `AlphaValues.values` exposes the retained
materialized coefficients; Fixed and Theme have no bound values.
The original numeric or categorical source of a mapping is available through
`get_numeric_source` or `get_category_source`. `get_mapping` exposes the
authored domain/range, complete evaluated custom table, category mapping or
threshold boundaries; `get_threshold_indices` and `examples` expose the
actual assignments and numeric explanation samples. Selection preserves the
complete declaration and selects source members with their coefficients.
Keyed and bin encodings expose their ordered supplied tables through
`get_keyed` and `get_bins`; lookup normalization never replaces the original
column order, raw key types or signed-zero interval endpoints.

## Significance Results

`significance_pairwise(left, right, marks)` and `significance_attached(target,
marks)` append native typed annotations. Their independent `_from_data` forms
resolve their own source, never the parent as fallback. Each endpoint independently
accepts a category variable, category/series pair or typed native target sequence.
Bare numeric bindings are supplied p-values; typed native marks remain marks.
`(category_binding, mapping)` explicitly maps categories to marks, rejecting absent
or unmapped values. Native target/mark scalars explicitly broadcast; all non-scalar
inputs agree on result count independently of main observations. All-scalars forms
produce one annotation; empty sequences do not invent annotations.

`_in_facet` adds one field/view or typed native FacetCell; `_in_grid` binds row and
column fields/views. Both have source forms. Raw targets and facet identities are
not display aliases. Native p-value/target/facet/placement validation retains its
normal timing. No tests, p-value adjustment, star-string inference or joins occur.

Python exposes only `significance_attached` and `significance_pairwise` with
literal target/mark keywords and optional independent `data`. Omission uses
the retained source; explicit None is direct-only. `facet` selects one actual
raw facet key (`FacetCell.single` disambiguates a tuple key from a grid pair).
`split` binds a result-specific facet
variable, and `split_row` with `split_column` binds the two grid dimensions.
The three scope forms are exclusive; each bound column uses the same result
source and all vector members must align.

The common native batch retains the ordered original target and mark inputs,
complete supplied categorical mapping, actual facet variables and source
selections, with a shared capture for fields selected from the same result
table in one operation. Independent direct fields and subsequent captures
retain their own identities. `get_significance` reads the actual original
annotations and their batch relations without running placement or borrowing a
foreign table. These result columns are not primary-observation DataRoles.

Functions in `elements` with these same semantic names/arguments return standard
`Result<Vec<Significance<Placement>>, AdapterError>` for reusable native results,
without retaining foreign sources. Original native `significance(iterator)` is
forwarded and appends rather than replacing existing annotations. Attached is
admitted on Bar/HorizontalBar/Coefficient; Pairwise on Bar/HorizontalBar,
StackedBar/StackedHorizontalBar, Boxplot/Violin/Raincloud, with native runtime
restrictions for supplied geometry.

## Forwarding, Errors And Verification Ownership

Each adapter's `src/frontend/forwarding.rs` is its local native-configuration
inventory. Preserve original consuming shape, arguments, callbacks, return types
and kind bounds for text/labels, numeric formats/ticks/guides, categories/scales,
themes/paint, sizing, legends, raw overlays, family-specific policies and text
layout. Do not erase families, replay configuration or require a configure closure.
The separate data-bearing methods above bind fallibly; root native methods remain
unchanged. Unsupported target/family setters remain compile-time unavailable;
native data/unit/geometry/facet restrictions remain native preflight failures.

The primary `get_x_tick_generation` and `get_y_tick_generation` readers
follow [the native generation contract](06_NUMERIC_PRESENTATION.md#tickgeneration-and-exact-ticks).
ndarray and Polars return `AxisTickPolicy`; Python returns the corresponding
`TickGeneration` or `TimeTicks` with its own callback roots, usable after
the plot changes or is released.

Terminal exports borrow the frontend/native configuration and perform a fresh
render per call. The retained source is not reread; conversion into native Plot
still explicitly ends its lookup lifetime. Native Canvas copies and borrowed
failure-safe placement, and shared frozen Output handles/publication, remain the
same native capabilities through the unrestricted re-exports.

The local forwarding inventories include native Text-slot clearing with the same
family bounds, and PointLayerAdapter forwards legend-label style/layout clearing.
They do not reconstruct owners or store an adapter-specific appearance override.
Both adapters also provide function-curve constructors on `Line` and `LinePath`
(`function`, `function_nodes`, and `function_nodes_from_data`) and forward
`sampling`, `domain`/`parameter`, `periodic`, `parameter_unit`, `get_domain`,
`get_sampling`, `get_function`, `get_periodic`, and `sample_result*` without
evaluating callbacks at binding time.
Both adapters also forward `Plot::pathtext(carrier, text)` (alongside existing
`add`, `add_named` and `add_with` acceptance of `Element::pathtext(...)`) with
original native `Result<Self>` error preservation, exact-family retention and
preserved source lookup, and symmetrically re-export root `TextTarget`.
`PlotAdapter::pathtext_from_data(track, x, y, label)` binds independent `track`
`AxisInput` coordinates through `LayerAdapter::from_data` and
`PathTextCarrier::LayerXY`, releasing `track`'s borrow on closed-snapshot
attachment without borrowing the main plot source or drawing a hidden carrier;
missing columns/indices, invalid shapes and `x`/`y` length mismatches fail at
binding as `AdapterError`, while missing travel, undefined tangents and
insufficient capacity remain native projection/layout diagnostics. See
[the path label contract](05_LAYOUT_SYSTEM.md#path-labels) and
[independent `LayerXY` rules](02_RENDERING_CONTRACT.md#paths-layers-and-specialized-inputs).

Python `plot.pathtext(text=label, data=track, x="east", y="north", name="river")`
uses `plot.add(Layer(Element.pathtext("layer_xy", label), data=track,
x="east", y="north"), name="river")`. Require all three binding inputs
together, with `x` and `y` selecting individual columns, mutually exclusive
with a path or reference. Look up and capture
coordinates through that layer's own source, never the primary plot table.
Binding or attachment failure leaves the plot reusable. The same explicit
template can be grouped or used for replacement inside a bound layer.

Both ndarray and Polars `LayerAdapter` also provide `middle`, atomic
`notches(lower, upper)`, `body_width(MarkWidth)`, and `position(Positions)`
alongside `x`, `lower`, and `upper` for binding `Element::crossbar_template()`
layers from column indices, column names, or direct typed arrays.

Binding returns standard `Result<_, AdapterError>`, without a public result alias.
AdapterError retains structural/lookup/dtype/shape/slot context and original native
or upstream sources, with lossless From<native Error> for combined `?` workflows.
Do not stringify into native Error::Data or parse native errors to duplicate
scientific validation. Root Error/Result remain native, and terminal `svg`,
`svg_preserve_text`, `png`, `png_preview`, `png_with_options` return native
Result<Output>, preserving operation/publication behavior.

The package-local examples use adapter-only renderer imports, default to the
working directory and accept one optional output directory. They share real source
anchors and frozen outputs with equivalent peer-language single-page guides.
Cross-adapter native identity and handoff are exercised by ordinary public-API
consumers, not dependencies of the Book command. Its production command does not
depend on the renderer.

## Native Recipe Input Binding

A complete editable recipe records logical input requirements and the original
selection rule. Observations, validity bitmaps and foreign table objects are
supplied separately. The core owns `Recipe`, `BindingInfo`, `BindingRequirement`,
`BindingSource`, `Bindings` and the native role evaluator. `BindingRequirement`
reports the actual role path, logical value type and related dimensions; it
does not retain the old number of observations as a new required shape. For
default-reference chains, each source also reports the dependent roles with
their ordered `binding_path` and `selectors`. The role path still addresses
the actual declaration being edited; the chain reports which selections
produce that input when the defaults are used.

The two Rust adapters implement the core's parameterized input protocol for
their actual external container types. The marker is inferred from normal
`recipe.build_with([("data", &frame)])` and `Bindings::bind` calls. A registry
can contain differently typed vectors, tables and nested named collections.
Registration does not convert the inputs. A successful build owns its actual
native values; it retains neither the borrow nor the foreign lookup context.
Python uses the same evaluator and the existing admitted container bridges.

Each binding has a unique logical name and an optional complete default source:
a local file or a reference to another declared binding, with an explicit
selection. Declaration structure and all reference dependencies are validated
before selecting inputs. Undefined names and cycles fail even when an in-memory
replacement would otherwise bypass that source. The adopted sources share one
operation-local read/selection context. An in-memory replacement bypasses the
entire corresponding default, including paths, format inference, key mapping
and reading options; no fallback is consulted after a replacement fails.
Unused registry values need not be converted.

For an inner Full Plot, `PanelDraw::recipe(&recipe).bind("data", PanelRole::Data)?`
snapshots the declaration and maps that logical binding to the immutable
panel projection. `X` and `Y` supply the corresponding numeric or exact
temporal axis vectors; `Value` supplies a numeric vector. `Data` selects declared fields by original key
or position in the ordered projection, never by a local alias or display
label. Select a vector explicitly, or, for Matrix `variables`, `x_vars`
and `y_vars`, select an ordered collection of numeric columns with
`keys` or `indices`. Each selected vector keeps its own source slots and
the panel's original observation slots and IDs. An externally bound
`draw.collection` can instead supply the primary collection as a whole.
The inner Plot has no dynamic discovery or access to the parent table. Reference chains may
select from an explicitly mapped binding. A file default never supplies
missing data. `get_recipe`, `recipe_bindings` and `recipe_requirements`
expose the inner declaration, mappings and effective typed selection chains
without evaluating a panel.

`Plot::facet_map` checks the Full Plot (including Matrix or Marginal,
excluding another row partition), all mappings, required
fields and role types before mounting children. Each occupied panel and
new subtotal then runs native construction on its actual members. The
values keep their original selection, validity and column slots independently
of aligned observation slots and IDs. A declared `source_rows` vector takes
precedence over inherited IDs. Sampling units are actual categorical inputs
on that same observation domain.

The selection grammar distinguishes original keys, signed logical indices,
ordered collections, slices, all columns, and numeric-only discovery. Resolve
authored slice bounds against the current width without clipping. For a
reverse slice the exclusive stop may resolve to the boundary before column
zero; an explicit negative stop remains relative to the new width on replay.
Named members of a structured object have no implied table axis. Dynamic discovery
requires a real logical column axis and actual logical numeric types. Direct
vectors preserve their declared semantic names separately from binding names.
Automatic binding groups use actual logical-source and capture evidence.
A later capture of overlapping fields shares the earlier source only when
their retained native observations and validity agree; conflicting captures
require independent inputs. Unrelated direct values stay independent.
A captured verbatim field-label rule follows the eventual selected field
(`verbatim_label`); renderer tokens and data-derived aliases are generated
again from the new original identities. The original key's type is part of its identity: an integer key is not a
positional selection, a tuple is one complete key, and an unresolved key
cannot silently become another field. Portable keys preserve exact integer
and temporal values and finite binary64 keys. A missing portable key is an
explicit unresolved declaration rather than a guessed column.
When a Python recipe vector supplies a NumPy floating scalar wider than
binary64, numeric roles may use its binary64 projection. A finite scalar
of that type retains an unavailable key identity, even when the projection
equals an existing key.

Wide and indexed Line/Scatter inputs, wide and column-category distribution
inputs, rectangular Heatmap grids and ordered Matrix variables retain their
actual collection modes. A primary rectangle declares related row and column
dimensions, independently of its current size. A row-scoped channel adopts
one value per original row and repeats it across the new selected columns;
this rule also survives a currently single-column collection. Cell-scoped
rectangles match both dimensions, while explicit record-scoped inputs adopt
already expanded slots. Generated row positions and column identities are
recreated from their actual original generation rules and require no supplied
observation vector. They retain original keys independently of renderer
identities and field labels. A selected collection, a single field and a
logical sequence of complete tuple keys remain distinct.

Python `matrix(data, x_vars=cols["t", "v"], y_vars=cols["v", "w"], corner=True)`
takes two ordered column selectors instead of `variables` or `numeric_only`.
Both lists must be nonempty and unique within each axis. A shared source
column is captured once. `data(DataRole.VARIABLES).value` exposes the column
and row sequences as `x_variables` and `y_variables`; `variables` lists each
original key once, in X order followed by Y-only keys. `column_labels` follows
this unique order. `is_corner` reports the snapshot's mask. `corner(False)`
on the plot restores the full rectangle, including any newly active density
requirements. A square selection accepts the same mask.

Python `matrix` accepts `diagonal`, `lower`, `upper` and `off_diagonal` together.
The core resolves the whole set before invoking any factory, using the
original-key and positional rules of `02`. The same-named methods and
`pair_mark(x, y, draw)` accept a Plot snapshot, a panel function, a
`PanelDraw`, a direct constructor (with optional `draw_options` on methods),
or `"blank"`. Only `diagonal` also accepts `"pair"`. `clear_pair_mark(x, y)`
resumes the regional rule. `get_panel(path)` returns a detached mounted Plot.

Factories and independent Plot prototypes belong to the declarations, even
when masked or shadowed. Each occupied child keeps its own callback roots.
A retired occurrence releases those roots; later expansion uses the current
declaration and parent bindings, never the retired child's local edits.

Full Matrix recipes use exactly one of two input modes. In
`plot.input.columns`, `variables` selects at least two ordered variables for
both axes. In `plot.input.pairs`, the required `x_vars` (columns) and `y_vars`
(rows) select nonempty ordered collections independently, including 1×1.
Both modes accept `corner` (default false). For example:

```toml
[plot.input.pairs]
binding = "data"
x_vars = { keys = ["B", "A"] }
y_vars = { numeric_only = true }
corner = true
```

The two requirements share the observation dimension, not the variable
dimension. Direct native vectors use a `variables` binding with their ordered
original keys. Explicit keys or indices stay fixed; discovery runs again on
the replacement's logical column axis, even if both selections previously
matched every field. A field selected from the same binding on both axes
shares one capture, while each axis retains its own selector for subsequent
extraction. Repeating a key within an axis or resolving the same key to
different fields or bindings fails. Apply corner removal to the new positions
before resolving original-key paths and equal-key diagonals as specified in
`02_RENDERING_CONTRACT.md`.

For an actual generated-column alpha selector, the supplied integer vector
is independent of the generated raw key. A keyed alpha declaration can use
`column_key="position"` on its key binding to resolve exact nonnegative
integer positions in the adopted collection. An independently declared
named ndarray projection retains its original namespace as an ordered array
of `{index, key}` entries in `column_key`. This contains field identities,
not the captured selector rows. The binding requirement reports
`column_index`; repeated positions in distinct complete selector tuples
remain valid. Ordinary named-column selectors still consume raw keys.
Captured author label aliases address both the exact raw key and its actual
source label, so a different display in another source domain does not
acquire that alias.

Grid display labels preserve their actual axis and position. Literal labels
retain their requested text and axis length; bound row labels instead retain
the original vector requirement. Cell highlights, exact record IDs and
opacity retain their separate supply domains. Rebuilt collections support
the same row, cell and generated-column edits using their retained native
collection state, without retaining the original foreign lookup context.

The six local readers are ordinary internal core dependencies. CSV and TSV
retain original text tokens, with the declared delimiter, encoding, header,
schema and missing-token policy. Each actual consuming role interprets the
tokens independently, respecting declared binary32 precision for numeric
interpretation. Boolean schema checks, typed keys and Boolean roles accept
trimmed `true` and `false` in any ASCII letter case. Empty tokens remain
missing for Boolean consumption. JSON uses explicit members and logical
vector/rectangle shape; repeated object members are rejected. Integer tokens
retain exact record identities, including integer zero written with a negative sign,
while numeric consumption retains that sign. NPY and NPZ preserve the admitted
array rank, dtype, logical coordinate order and declared byte order; NPZ
members remain independently shaped and are selected by their real member
keys. NumPy day and week datetime arrays represent whole calendar dates
relative to 1970-01-01, with `NaT` missing. No timezone is inferred from
sub-day datetime arrays. Parquet supplies actual schema, nullable primitive
values, dictionary identities and exact supported temporal values; only
adopted fields are decoded. For a zoned timestamp, derive the offset and
fold from the exact instant in its declared zone, as for Polars. A timestamp
without a zone retains its local wall-clock fields. Local sources are resolved when used, with explicit format taking
precedence over suffix selection. The renderer has no network reader.

A selected numeric Arrow field can declare `org.lichtung.plot.unit` as
UTF-8 `v1:` followed by a standard scientific expression, e.g. `v1:mm`.
`Unit::to_arrow_metadata` writes the complete JSON declaration after the
same prefix. `Unit::from_arrow_metadata` validates either form. Use the
complete declaration for custom definitions, explicit kinds, alternative
syntaxes and logarithmic references. An unsupported version, conflicting
declarations or an unsupported Arrow extension on an adopted field fails.
Plain third-party `units` metadata has no implied grammar. A standalone
array has no parent field. Parquet must retain the Arrow schema for field
metadata to survive. Preserve original integer keys and table cells. When
projecting an Arrow or Parquet column into numeric plot values, reject an
integer that binary64 cannot represent exactly, including on fields without
unit metadata.

For schema `Conventions` naming CF-1.10, CF-1.11 or CF-1.12, read the
field's `units` in a reviewed subset of the CF grammar. Multiple conventions
follow CF §2.6.1: split on commas if any are present, otherwise on blanks.
Conflicting CF versions fail. Accepted physical spellings are `m`, `km`,
`mm`, `cm`, `s`, `ms`, `h`, `kg`, `g`, `Pa`, `hPa`, `K`, `mol`, `1`,
`Hz`, `W`, `J`, `A`, `V`, `N`, `%`, `rad`, `degree_Celsius`,
`degrees_Celsius`, `degC`, `m s-1`, `m/s`, `kg m-2`, `kg m-2 s-1` and
`W m-2`. For `units` with `since`, use the CF time contract above,
including `calendar` and `time_scale`. Explicit `units_metadata` for time
must be `leap_seconds: none`. A physical declaration cannot override an
epoch. The reader does not infer a leap policy from the dates.

Selected table fields preserve the resolved source declaration independently
of header edits. `TableField::unit()` exposes its text, `measurement_unit()`
preserves the resolved definition closure, and `cf_reference()` preserves
the reference of decoded instant cells. Raw source labels carry no implied
scientific meaning. A `column_units` declaration must agree with a measured
field even for table materialization, which retains exact integers and decimals.

Temperature `units_metadata` distinguishes `temperature: on_scale` from
`temperature: difference`. A missing attribute or `temperature: unknown`
retains `temperature_unspecified` (CF §3.1.2). Preserve the original scale
until the producer or caller specifies the role. For example, a Celsius
column can be declared as `°C` or `Δ°C` before conversion. A Kelvin point
would reinterpret the stored numbers using another origin and is rejected.
Neither declaration can change an already known role.

Recipe `date` keys and the date part of `local_timestamp` keys use the
proleptic Gregorian calendar, including year zero and the full signed 32-bit
year range. Write year, month and day in that order, with at least four year
digits and a leading minus for negative years. A date has no timezone.
Python reads years 1 through 9999 as `datetime.date` and other years as
immutable `data.Date`. Both representations round-trip as the same Gregorian
date type in keys, table cells, columns and axis coordinates. In the shared
year range they compare and hash equally.

CSV/TSV `schema` and per-field `null_values` use one ordered list of
single-column selectors and payloads per option. Header dictionaries are
shorthand for records with a string `source`; records can also specify
`source = { key = "0" }` or `source = { index = -1 }`. The payload is
`dtype` (string) or `values` (string list), respectively. `null_values`
also accepts a global string list, including `[]`; `{}` is an empty field
map. Mixed strings and records in one array are invalid. Reject repeated
selectors at declaration time. On adoption, resolve signed positions at
the physical width and string keys against unique original headers. A
numeric spelling is always a name. Headerless fields have no original key.
Reject aliases of the same physical column within an option, including
empty token lists. A column can carry a type, null tokens and a unit at
once. Apply missing tokens before validating selected values. Resolve
file options before `key_map` and bypass them for memory replacements.

`key_map` is an optional property of an adopted file source. It resolves
logical keys against actual file keys or positions simultaneously, preserving
the real column order and dtype. Repeated mappings of one actual field and
ambiguous key lookups fail. Referenced objects, explicit inner selectors and
in-memory replacements all use the same original-selector protocol.

`get_recipe` captures a declaration independently of rendering. `recipe(path)`
writes it atomically and returns that same declaration. `Recipe.read(path)`
accepts a real local TOML document without reading its data sources or resolving
fonts. `rename_binding`, `set_selector`, `set_binding_source` and `add_binding`
modify only the declaration, validating references before installation.
Writing to another directory retains the base of fixed relative paths and
fixed relative template prefixes; a path whose base depends on a leading
variable expression retains that expression. No variable must exist merely
to read, edit, or write the recipe.
`Recipe.check` evaluates the used bindings and the actual font-independent
scientific preparation, including local domain and categorical scale
requirements. Only scene extraction (`drawn` or `text_outline`) requires
preparing and freezing its source, including any font and layout work
that source needs. Checking publishes no image or layout report.
Rebuilt figures retain their concrete native family and
use the ordinary native publication and composition terminals.

### Authored Configuration in Recipes

The native declaration codecs retain entire text values, including absent
content with local appearance, a supplied default layout, semantic
coordinates, and the actual owner-level text roles. Numeric formats retain
their complete normalized policy, including locale tokens, grouping, signs,
field width, exact factor/prefix selection, literal units and explanation
text. Generated ticks preserve their actual locator branch, coordinate
space, singleton and cap; exact ticks and category-label selection remain
separate instructions. Nonportable position and numeric formatting
callbacks fail extraction at their actual field, before replacing a file.

Full and Style use the same [theme grammar](03_THEME_SYSTEM.md#portable-theme-declarations)
for every theme slot, including nested panels. Rebinding data retains the
preset, reading context, component bases and supplied fields. The native
reader treats supplied leaves as explicit even if an earlier writer happened
to emit preset values. Python `copy_with` forwards the supplied edits to
the native component together; an omitted keyword retains the previous
source and an optional `None` clears the component.

#### Full Text Declarations

Full recipes use one Text grammar in memory and in TOML. It applies to
Plot and Canvas prose, axis and guide titles, supplemental point legend
labels, explicit attachment keys, panel and null-row annotations, waterfall
total names, static numeric explanations, Canvas headers and row titles,
TextPanel title and body, native text elements and `ElementEdit.text`.
Nested plots, canvases and composition placements follow their actual
declaration. A `native` binding still names a replaceable input; it does
not embed the bound element or a rendering of its text.

A string is literal, even `"$x_2$"`. A block with content has exactly one of `plain`,
`math`, `markup` or `runs`, plus optional `alt`, complete `style` (TextTheme)
and `layout` (TextLayout). An appearance-only slot may have just `style`
and/or `layout`. For example, `{layout={}}` resets layout without supplying
content; `{plain=""}` and `{runs=[]}` supply distinct, present declarations.
`layout.frame` retains the complete optional measured background: default
square or explicit round with `radius_px`, explicit pill, optional padding
where omission inherits the host role and zero remains explicit, and tri-state
fill/stroke where omission inherits, `false` disables, and a complete recursive
Paint or Stroke is retained. The same entries apply to every TextLayout
owner, including prose, `text_layouts`, `guide_text_layouts`, `labels_at`,
PointLayer `label_text_layout`, and local `text_layout` edits; curved path
labels reject frames.
An empty table or a description alone does not supply a Full Text value.
Plot and Canvas prose, primary axis and guide titles, `PointLayer.legend_label`
and automatic numeric explanations can retain appearance before content
is supplied. An explicit secondary, floating or local axis title, a label
key, an annotation, a total name, a header, a TextPanel field or an
element text declaration or replacement requires content.

```toml
title = {runs=[{plain="H",style={font_style="italic",color="#18508C"}},{subscript="2"},{plain="O"}]}
subtitle = {markup={syntax="mathtext",source="Rate $a$"},alt="Original rate"}
caption = {math='\ratio{a}{b}',macros={'\ratio'='\frac{#1}{#2}'},display=true}
```

Only intact imports use `markup={syntax,source}` with syntax `math`,
`mathtext`, `mathml`, `markdown` or `html`. Reparse the original bytes to
restore the source map. Once invalidated, store only the current tree and
its remaining descriptions and independent formula sources. Never store
the block string projection, historical spans or a second tree alongside
the import. Preserve CRLF and backslashes through TOML escaping.

Each ordered run has one of `plain`, `math`, `formula`, `span` (an array), `subscript`,
`superscript` (one child each) or `scripts`. The latter requires `base`
and admits named `left_subscript`, `left_superscript`, `subscript` and
`superscript` children. A child string abbreviates a plain run; an array
abbreviates a span. Each run can carry its own `alt` and sparse `style`:
`color`, `family`, `math_family`, `weight`, `font_style`, `font_size` (px)
or `relative_size` (em), `underline`, `strikethrough`, `offset=[x,baseline]`,
`language` and ordered `features=[{tag="kern",value=0}]`. Preserve explicit
false, empty feature resets, repeated tags and the difference between
omitted and empty local style.

Only `math` accepts formula options. Use either `display` (Boolean) or
`math_style` (`script` or `script_script`) for level. Independent options
are `math_direction` (`left_to_right` or `right_to_left`) and `math_breaks`
(`explicit`, `relations`, `binary` or `relations_and_binary`).
A native formula body is a string and accepts
a local `macros` table. An independent MathML leaf uses
`math={syntax="mathml",source="..."}`; preserve overrides to the XML's
initial level and direction. Validate all formulas even under an alt.

`formula` is an already typeset graphic. It is a run, never a fifth Text
root kind. For example, in a document declaring `[bindings.equation]`:

```toml
title = { runs = [
  { formula = { asset = "label.svg", baseline = 12 }, alt = "rate" },
  { formula = { asset = "ratio.svg", width = 18, baseline = 7 } },
  { formula = { asset = "term.png", advance = 31, ascent = 11, descent = 4, viewport = { left = -5, top = -10, width = 20, height = 12 } } },
  { formula = { binding = "equation" }, alt = "change", style = { offset = [1, 0] } },
] }
```

Use CSS pixels. Measure `baseline` down from the image top within its
height. Use reliable intrinsic dimensions, or supply one positive `width`
or `height` and infer the other from the aspect ratio (required for a
viewBox alone). Alternatively, give all three nonnegative pen metrics
and a positive viewport relative to the baseline pen, x right and y down.
Preserve the sizing choice, including bearings and tail space.

Read and relocate local paths under the same rules as other image assets.
Reading a recipe, saving it elsewhere and projecting Style require no
graphic. Check and build adopt the actual local asset or input. Neither
path accepts a command, preamble or typesetting program.

A named input takes one complete native `FormulaBox`, optionally selected
by `key` or `index`. Use `key` on nested `&Bindings` (Python: a dict),
or a signed `index` on an ordered collection of boxes (Rust: a slice;
Python: a list or tuple). Negative indices count from the end of the
current collection. Named members have no implicit positions.
In Rust use `recipe.build_with([("equation", &box_)])?` for a direct input
or supply it alongside other inputs through `Bindings`. The box supplies
both image and geometry. Keep the role's `alt` and local style on the run.
Re-extract the actual binding and selector; an unbound pathless image
creates a required box input without a fabricated path or embedded bytes.
An ordinary replacement of a run or Text keeps only the new value's
descriptions.

The TOML parser limits simultaneously open arrays and inline tables
(80 with the current `toml_edit`). Read the actual spelling without a
separate run budget. Capture uses strings and arrays for plain runs and
spans without local style or alt. For example, a section's `runs` array
can hold 79 such nested spans around a string. Guard extreme trees before
recursive encoding, then check the assembled declaration, counting actual
inline owners, run wrappers and local appearance. Section headers and
scalar values consume no inline levels. Reject overflow before replacing
the destination. Intact imports use their own parser limits.

Full primary `axes.x.ticks` and `axes.y.ticks` store ordered
`{position, label}` pairs. Each label requires Text content. The empty
literal keeps its tick and grid position without painting text. Positions
on one axis share one kind: numeric, date, exact timestamp (including
nanoseconds and zone metadata) or duration in nanoseconds. Keep positions in
source order and store `reversed` separately. Do not save projected values,
generated labels or the result of a callback. The separate `exact_ticks`
fields of secondary, floating and panel-local axis options stay literal;
reject an inherited label that cannot be represented there.

Only Scatter and ordinary Line admit Full `series_key`. It uses the same
closed declaration as `added_layers[].layer_key`: `{kind="auto"}`,
`{kind="hidden"}` or `{kind="label",text=...}` with required Text content.
The default source request is Auto. An omitted scientific attachment key
inherits the source request, preserving automatic mappings. An explicit
attachment overrides it, including Auto to reset it. When capturing an
attached instance, write the inherited request on its nested plot or the
explicit policy on the attachment, never a stale source request alongside
the override. The [whole-series key rules](08_GUIDE_SYSTEM.md#whole-series-keys)
apply to rebuilt plots, panels and composition sources.

Category keys, column strings and unit strings stay literal.

Full Scatter `labels_at` and ordinary Line `point_layers[].labels_at` use
one required `values` vector reference. String shorthand selects a field
from the label group's binding, defaulting to the owning plot or supplemental
layer binding. For example, with a `data` table:

```toml
[[plot.point_layers]]
binding = "data"
x = "time"
y = "reading"
labels_at = { values = "eq", syntax = "math", color = "#123456", alpha = 0.8 }
legend_label = "Selected readings"
```

The default `value_type="category"` reads original strings through the
ordinary category input, including CLI table fields. Parse only under an
explicit `syntax`. For native trees use
`labels_at = { values = { binding = "notes" }, value_type = "text_values" }`.
This requires `BindingValueType::TextValues`, supplied in memory as
`data::TextValues`; a file column cannot supply it. Retain an explicit
`syntax` even here, without parsing native trees. `data::LabelValues` supplies
the type of its actual variant. Both forms retain optional `layout`, `color`,
`alpha` and `repel` independently. Only the reference and requests are
saved, never row contents, derived display trees or solved layout geometry.
`repel` stores the policy declaration: `direction` (`both`, `x`, `y`),
finite nonnegative CSS `box_padding_px`, `point_padding_px` and
`min_leader_px`, positive `max_iterations`, exact nonnegative `seed` and
optional `max_overlaps`, `failure` (`error`, `hide`), optional
`leader=false` or complete Stroke, and optional `leader_arrow` ArrowStyle
(requiring an enabled leader). Omitted fields use native defaults; omitted
`leader` inherits the effective `AnnotationTheme::label_leader`. Full keeps
the true original bindings and label source, while Style retains only the
visual request without scientific values or samples. Capture rejects
nonportable leader strokes, callbacks and invalid combinations at their field
instead of dropping them; dashed gap paints and tile-text formula failures
propagate like other Strokes. Rebuilding original-key selectors and source
row identities reattaches the same policy to the supplied observations.

Direct vectors normally receive `labels_at` or `points_labels_at` binding
names, subject to ordinary owner prefixes and collision resolution. The
editable roles are `plot.labels_at.values` and
`plot.point_layers[i].labels_at.values`. Use the original observation domain
of the receiving owner, including missing slots. Restore row IDs before
validating labels and applying local edits. A point layer admits either
literal `labels` or `labels_at`, never both, independently of `legend_label`
and fallback `label_text_layout`. Apply the same
[observation-label rules](02_RENDERING_CONTRACT.md) in nested plot sources.

See [Guide titles, layer keys and observation labels](#guide-titles-layer-keys-and-observation-labels)
for the corresponding Style declarations.
Capture rejects dynamic formatters and custom element callbacks without
invoking them. Style scope retains its separate appearance-only grammar.

#### Path Commands

Native paths, polygon geometry, custom point shapes, path clips and
explicit path labels share one `Path2D` declaration: ordered `commands`,
optional `fill_rule` and optional positive `reference_area`. A directed
arc command `{op="A", cx=0, cy=0, r=116, start=12, sweep=110, unit="degree"}`
requires exactly one of `stop` (absolute end angle) or `sweep` (signed
angular travel). Preserve the supplied branch and unwrapped value in
the declared unit (`degree` by default, or `radian`). Converting a sweep
to a stop can lose precision at a large start angle.

In Full plot declarations the path itself can instead be a named input:

```toml
# Declare [bindings.symbol] and [bindings.mask] at the document root.
# On a scatter plot:
point_shape_override = {path={binding="symbol"}}

[[plot.added_layers]]
slot = 0
elements = [{kind="path", path={binding="symbol"}, clip={kind="path", path={binding="mask", index=-1}}}]
```

Use the same choice for polygon geometry, explicit path label guides,
layer and element clips, and plot, interaction and element marker shapes.
Supply exactly `binding` and optionally one `key` or signed `index`, with
the same member and collection rules as for a named `FormulaBox`. Never
combine this form with `commands`, `fill_rule` or `reference_area`.
The requirement is `BindingValueType::Path2D` (Python: `"path2d"`), at the
path field itself, e.g. `plot.point_shape_override.path`. It has no row axis.

Reading and editing the declaration need no geometry. For check or build,
pass a native `Path2D` through Rust `Bindings` or a Python binding dictionary.
An extracted text outline is already such a path. Use its coordinates,
curves, contours, fill rule and reference area as supplied; the consumer
owns any transform. No file, coordinate columns, font or source text are
needed to recover the geometry. A marker requires a nonempty path.
Extracting the built figure saves the editable geometry as inline commands,
without its binding or former source. Style accepts only known compatible
marker shapes. Projecting a dependent marker to Style fails; build first
to fix its shape. Themes and decorative tiles remain static.

To follow changes to a source, use the third, mutually exclusive Full
path form at any of those sites:

```toml
[bindings.data]

[sources.formula.plot]
kind = "drawing"
input.blank = {}
primary_present = false
title = {runs=[{math='\frac{a}{b}'}]}

[plot]
kind = "scatter"
input.xy = {binding="data", x="time", y="value"}
point_shape_override = {path={text_outline={source="formula", target="title", space="local"}}}
```

The outline itself adds no binding. Its `source` names a scene or the
declared composition base (`"base"`). Space defaults to `"page"`
(CSS pixels from the top left).
`"local"` uses the actual first baseline origin and direction. Both use
the placed glyphs, rules and clipping of the same frozen output as
`drawn`. A flat asset cannot supply that scene. Propagate extraction
errors at the consuming path with the source name.

The optional `text_outline.panel` is the source's `PanelPath`: a named
anchor, `[row,column]`, or a sequence of typed steps (`panel`, `facet`,
`matrix`, `marginal`). For example:

```toml
path = {text_outline={source="sheet", panel="trend", target={kind="tick_label", axis="x", index=1}}}
```

Use a string for a parameterless `target`: `"title"`, `"subtitle"`,
`"caption"`, `"text_panel_title"`, `"text_panel_body"` or
`"value_explanation"`. Every other target is a closed table with `kind`
and exactly the fields below.

| `kind` | Required fields in addition to `kind` |
| --- | --- |
| `column_header` | `column` |
| `row_header`, `row_title` | `row` |
| `facet_strip`, `panel_annotation` | `index` |
| `axis_title`, `axis_explanation`, `minor_tick_explanation`, `time_context` | `axis` |
| `tick_label`, `minor_tick_label` | `axis`, `index` |
| `guide` | `section`, `role`, `index` |
| `guide_explanation`, `guide_missing` | `section` |
| `scale` | `scale`, `role`, `index` |
| `scale_explanation`, `scale_combination` | `scale` |
| `element` | `selector` |

All indices are zero-based. Headers use their starting track, strips
their cell's strip ordinal and annotations their declaration index.
`axis` uses `AxisRef`: `"x"`, `"y"`, `{side="top",index=0}` (secondary
index defaults to zero), or `{floating="name"}`. Major and minor labels
use their own source slots, before reversal or omission of empty labels.

`role` is a `GuideTextRole`: `"title"` (requires `index=0`), `"entry"`
or `"number"`. A guide belongs to its final consuming section, including
shared legends. A scale uses the same `ScaleRef` as a scale group member:
required `channel`, optional `panel` (root), `layer` (`"primary"` or an
added slot, default `"primary"`) and `component`. Select the emitting
channel and component; `scale_combination` belongs to the whole scale.
For example, `target={kind="scale",scale={panel="trend",channel="point_size"},role="number",index=1}`.

For layout targets, omitting the outer panel selects the root, except
that a scale supplies its own owner. If both are given they must resolve
to the same panel.
Resolve addresses as for [frozen text metrics](02_RENDERING_CONTRACT.md):
reject missing slots, covered cells and wrong owners, even when the same
text occurs elsewhere. Never search by displayed text or replay callbacks.

For a text element, use a nonempty portable `drawn` selector, with
`panel` allowed **only** on `text_outline`. For example, this selects a
repeated path label in a named layer in the second cell:

```toml
path = {text_outline={source="sheet", panel=[0,1], target={kind="element", selector={name="all", role="path_text", element_path=[0], group=[7]}}}}
```

- `slot` is `"primary"` or the actual added slot. `name` can name the
  declaration or, for a qualified child, its owning layer. `role`,
  `side`, `axis` and a nonempty zero-based `element_path` through the
  layer and nested Groups narrow the address. A layer alone requires
  one text declaration, counting hidden siblings. A Group is not a text
  leaf. The label owns the text, not its guide.
- Supply at most one of `row_id` (original source ID), `row_slot`
  (original observation slot), `group` (nonempty array of original raw
  keys) or `member` (typed scientific key, e.g.
  `{kind="cell",row="C",column="A"}`). `group=[7]` and `group=["7"]`
  select different keys. Matching a declaration does not imply a member
  exists.
- An element address must identify one installation. Without `panel`,
  the selected member must have one occurrence. A composition exposes
  only its native base, not independently placed content. Hidden or
  clipped-to-empty text yields an empty path; transparent paint can
  still supply geometry. No drawable fragment is required.

Reading, renaming bindings and writing preserve the declaration without
preparing the source. Each rebuild queries the new output. Existing
figures and recipes extracted from them retain the installed geometry;
they never remeasure the text.

#### Path Labels

In an authored layer or group, `kind="path_text"` requires the same Full
`text` content as `kind="text"` and one `guide`. For example, these are
two independent attachments to a plot with a declared `track` binding:

```toml
[[plot.added_layers]]
slot = 0
name = "river"
binding = "track"
x = "east"
y = "north"
elements = [{kind="path_text", text={math="Q_i", alt="flow"}, guide={layer_xy=true, bend=true, align="center", at={fraction=0.4}}}]

[[plot.added_layers]]
slot = 1
elements = [{kind="path_text", text="A", transform="figure_px", guide={path={commands=[{op="M",x=30,y=60},{op="L",x=200,y=60}]}, at={px=20}}}]
```

Choose exactly one guide source: `path`, `layer_xy=true` or `element`.
`path` uses the shared [path commands](#path-commands). `layer_xy=true`
reads both coordinates on the owning layer, without group or hue.
Layer bindings keep their own selections, row
domain and validity on replacement. They do not borrow the plot's
primary columns or extend its ranges just to position a label.

An `element` is a portable selector for a real leaf in the same Plot.
For example, on a grouped primary LinePath:

```toml
[[plot.added_layers]]
slot = 3
elements = [{kind="path_text", text="B", guide={element={layer="primary", role="line", group=["7"]}, gap=4}}]

[[plot.added_layers]]
slot = 4
elements = [{kind="path_text", text="A", guide={element={layer="primary", role="line"}, repeat_groups=true}}]

[[plot.element_overrides]]
selector = {layer=4, element_path=[0], group=[7]}
properties = {text="North"}
```

- Require `layer` (`"primary"` or the integer added slot) and `role`.
  A scientific Line or LinePath uses `role="line"` without an index.
  A native leaf also requires a nonempty `element_path` of zero-based
  declaration indices through the layer's elements and nested groups.
  Require the actual role: `line` for a polyline, `segment` for a segment,
  `path` for a Path, Arc or Curve. Never infer a leaf from a name, draw
  order or a layer with only one candidate.
- Select a line by its complete ordered array of original `group` keys.
  The string `"7"` and integer `7` above select different groups.
  `repeat_groups=true` requires an unselected grouped line. Resolve the
  label's member overrides against that line's rebound domain. For an
  independent Segment, Arc or Curve, select a record by `row_id` in bound
  source rows or by original `row_slot`. Never combine selections.
- Only a reference accepts `gap` (nonnegative CSS px, including zero)
  and `repeat_groups`. Placement belongs to the carrier. Restrict facets
  on the label layer, never by embedding a panel occurrence in the edge.
  Build all layer declarations before resolving references and apply
  member edits afterwards. Reject missing, ambiguous, nonterminal and
  mismatched targets before publishing the plot. Each build and Canvas
  installation owns fresh references; no process identity is portable.

`guide.at` is absent for automatic alignment or contains exactly one
nonnegative CSS `px` distance or `fraction` in [0, 1]. The guide owns
`align` (start, center or end), `part`, `continue_parts`, `line_parts`,
`visible_only`, `reverse`, `normal_offset`, `upright` and `bend`.
`guide.bend` is an optional boolean (default `false`). Set it to `true`
to bend outlines continuously on any carrier, including a path resolved
from a binding or `text_outline` at build time. Apply the
[native placement rules](05_LAYOUT_SYSTEM.md#path-labels), including
the conflict between nonempty `line_parts` and a nonzero `part` or
enabled continuation. For `path` and `layer_xy` the element retains
its own frame and CSS `offset`.
On rendering, project and measure the new parts; never save measured
stations, shaped units or row masks.

Full capture rejects a referenced carrier or LayerXY track filtered
to a source view when only the old row mask survives. Bind the selected
track directly instead.
[Style](#native-element-text-and-local-text-edits) omits the guide and
preserves the receiving label's `bend` setting.

#### Scientific Configuration

Color scales retain their actual palette/map and exact or automatic domain
selection. Supplemental point layers, supplied histogram curves, facets
and estimate-status bindings use their original input roles and independent
relationship dimensions. Array indices in a requirement path identify
actual ordered layer declarations, never observation indices. A point-layer
role such as `plot.point_layers[0].x` is directly editable.

Theme alpha is an omitted/reset instruction, Fixed is a literal coefficient
with no binding, and Single retains a one-value input and explicit broadcast.
Observations, Keyed and Bins retain their actual supply domains, original
value source and complete key columns or exact bounds. An alpha mapping
retains the normalized declared policy: linear, logarithmic, threshold,
categorical or an already-materialized finite continuous table. Restoring
a materialized table uses exact declared coordinates after clamping and
rejects unknown coordinates. It never interpolates a new mapping, invokes
the old application function or derives its inputs from rendered opacity.

Significance declarations preserve the actual ordered attached/pairwise
annotations and their owning batches. A batch retains independently supplied
targets, marks and facet dimensions, distinguishing fixed broadcast, aligned
key columns, mapped categories, numeric p-values and typed native sequences.
Explicitly selected result rows and per-occurrence facet overrides retain their
original batch relationship. A later `batch_ref` reuses the earlier batch's
declaration, including after intervening manual annotations. All of these result
inputs are independent of the main observation domain. Only adopted marks
undergo the ordinary native p-value/placement validation; unused map entries
are retained. Key-role text reading honors explicit Boolean, integer and
floating-point schema while a categorical role can still read the same
original string token.

Hand-authored recipes admit configuration through the same exact-family
capability inventory as native typed setters. Inapplicable family, axis,
text-owner and significance-placement declarations are rejected before data
resolution. Static alpha mapping declarations likewise validate their domains,
coefficients and complete tables before reading bound observation values.

Full records `into_drawing()` as `drawing_editable = true` on the converted
Plot itself. Rebuilding restores its scientific family and allows primary
layer replacement or removal. On a scientific Plot, `primary_present = false`
requires `drawing_editable = true`. A blank `kind = "drawing"` is always
editable, has no primary layer and alone accepts `drawing_axes`. These rules apply
independently to nested Plots. Matrix and Marginal hosts with regional
rules (including projected `region_plots`) cannot declare `drawing_editable`
or acquire such rules while editable. See `01_ARCHITECTURE.md` for marker
recovery and `kind::IntoDrawing`.

`plot.facet.empty` accepts `"drop"` (default, omitted on capture) or
`"keep"`. Recompute occupied and layout-only intersections from the
current bindings. Preserve explicitly targeted themes and panel-relative
notes by original key, including when a formerly empty panel gains rows.
Do not serialize empty observations, projected coordinates or track sizes.

`plot.facet.axes` and `faceted.axes` accept `"all"` (default), `"outer_labels"`
or `"outer"` for primary tick display. Recompute the outer panels from the
occupied grid after rebinding and ordering.

### Derived panel themes

Rust core, ndarray and Polars expose `theme_in` and `get_theme_in` on the
same underlying Plot. Full and Style store the explicit slots as
`panel_themes = [{ panel = [{ facet = "B" }], theme = { preset = "science" } }]`
on that plot. Each entry has exactly one local facet path and a complete
theme. Duplicate targets and per-panel `default_theme` fields are invalid.
Full rebuild resolves the targets after binding the split. Style applies
to compatible original cells on the receiver, without changing its data or
order. Clearing the slot removes its entry. Independent plots in a `Faceted`
root use their own ordinary `theme` field instead.

### Table recipes

`kind = "table"` rebuilds `RecipeFigure::Table` or an ordinary Table panel
inside a Canvas. The input mode determines the body address space:

- `input.columns = { binding = "data", keys = ["station", "n"] }` selects
  original fields in the specified order. A shared selection keeps the A10
  selector, including `all = true` and `numeric_only = true`, rather than
  the last set of expanded keys. Independently supplied vectors use an
  ordered `input.columns` array of `{column_key, name?, values}` entries;
  each `values` is a separate binding reference.
- `input.rows = { binding = "rows" }` takes a rectangle in logical row
  order. Its headers and body addresses remain positional even if the new
  rectangle comes from a named table.
- `input.empty = { rows = 2, columns = 3 }` declares sparse topology.
  Each occupied anchor has its own value binding. Unoccupied slots are
  holes, distinct from bound nulls.

A dense shape has related `rows` and `columns` dimensions. `source_rows`
binds IDs aligned to the row dimension. A `[[plot.cells]]` entry targets
one actual anchor with `at = { row_id = 10, column_key = "B" }` or the
corresponding `row_slot` and/or `column_slot` rules. A display-only edit
uses the new observation. A replacement uses `value = { binding = "cell" }`
with its own scalar requirement, even when equal to the old observation.
Missing IDs, keys or anchors, collisions and out-of-range slots fail the
build. Neither the input rectangle nor edited scalar values enter the file.

Core bindings accept borrowed arrays of `TableColumn`, rectangular arrays
of values convertible to `CellValue`, and `CellValue` for individual edits.
A selected field keeps its actual source, field index and validity.
`BindingObject::with_table_column` lets adapters supply a lossless column
lazily alongside the existing vector conversion for other roles.

`plot.table` contains the table-wide `style`, ordered `row_styles` and
`column_styles` with one-axis `at` addresses, `formats` with original
`column_key` and `format`, and `row_headers` and `column_headers`.
A header `value` is an authored, typed label. Automatically derived names
are regenerated from the selected fields. `row_tracks` and `column_tracks`
use the same sparse `index` and `size` entries as Canvas, excluding aspect
ratios. `plot.table.align_columns` retains the supplier `panel`, `axis="x"`,
ordered numeric or exact temporal `positions` and optional numeric `unit`.
It excludes explicit column tracks. Style does not replace the alignment.
An independent Cell uses `input.empty` with shape 1×1, `standalone_cell=true`
and its own scalar binding, so a new mount does not inherit old neighbors.
Cell and header declarations share optional
`display`, `row_span`, `column_span` and `style` fields. The latter includes
text style, alignment, padding, fill and individual physical edge strokes.
`edge_order` retains the tie-break order of explicit strokes across body
and header lists, independent of the order in which they are restored.

Table Style retains the visual rules and format policies, using only the
addresses needed to attach them. A styled display override projects the
appearance of its `Text`, never the string or original scalar. Application
requires the actual matching anchor and preserves its current value source,
display content and footprint. Tracks and header values are Full-only.
The same fields and constraints apply to a Table panel in a Canvas.

### Plot components

Full `plot.components` orders measured rails, floating placements and gridlines together. Each rail
requires a physical `side` and accepts a finite nonnegative `gap` in CSS px
(default zero). Use the same local destinations as Plot annotations:
`facet` selects one original key, `target = "all"` broadcasts, and a
nonempty `target` array selects explicit panel paths. They are mutually
exclusive. Install each rail against the rebound host and check occupied
facets and column alignment through the regular component API.

```toml
[[plot.components]]
side = "bottom"
gap = 6
facet = "B"
plot = { kind = "table", input = { rows = { binding = "summary" } } }

[[plot.components]]
side = "right"
target = "all"
text = { body = "Counts" }
```

Each rail owns exactly one Canvas-compatible `plot` (Table, including
a standalone Cell), `text` (body with optional title), `axis`, `ticks`,
`guide`, `element`, `native`, `asset`, `frozen` or `drawn`. The child
retains its own declarations, theme slots and binding
requirements, such as
`plot.components[0].plot.input.rows`. A Table cannot host components.
A rail may use a same-document definition of its admitted content type,
with optional `binding_map`. Put `use` on the rail alongside `side`, or
inside `placement` alongside its target for a float.

A `native = { binding = "parts", key = "keynote" }` rail takes a complete
portable native object from the selected input. It must be admissible on
that edge: a Table, prose, ruler, authored legend component or standalone
local Element. Scientific Layers, other Plot families, Canvas and frozen
media cannot stand in for these objects. Readback retains the actual
component type, including the distinction between a group and an entry.
Full recapture preserves the binding and selector until a local content
edit or a matching Style replaces the declaration. To extract Style,
build the rail first so the style reader has its actual visual role.

For `axis` and `ticks`, use the independent or borrowed Canvas declaration.
The outer `side` is the physical rail edge. It must match an independent
axis's side. A borrowed ruler may use either parallel edge; its inner
source path and axis reference continue to identify the supplier.
Rebinding uses the original member paths, such as
`plot.components[0].ticks.axis.values`.

A `guide` accepts authored `groups` (Legend) or `symbol` (LegendSymbol).
A single attached LegendGroup uses the same one-group declaration with
`guide_role = "group"` on the component. A LegendEntry uses
`guide_role = "entry"` and a single untitled group containing just that
entry. Omit `guide_role` for a complete Legend or a standalone symbol.
Shared, routed and native reference guides cannot occupy these rails.

```toml
recipe_version = "0.7.0"
[plot]
kind = "drawing"
input.blank = {}
primary_present = false

[[plot.components]]
side = "right"
guide_role = "entry"
guide.groups = [{ entries = [{ label = "Reference", symbol = [{ kind = "line", width = 2 }] }] }]
```

A grid entry instead owns `grid_lines`, with a required `band` (`major` or
`minor`) and the same `axis` as a Canvas tick band. It accepts the same
local destinations as a rail and forbids `side` and `gap`. Independent
values bind at `plot.components[i].grid_lines.axis.values`. A borrowed
axis retains its source path and axis reference for the actual host.

```toml
[[plot.components]]
facet = "B"
grid_lines = { band = "major", axis = { side = "bottom", options = { window = [0.0, 10.0] } } }
```

Use `asset` for a local image path or image binding and `frozen` for
a binding to an Output, Composite or DrawnElement. The component exposes
the actual type supplied at build time. A `drawn` source and selector
resolve to a DrawnElement; a subsequent capture of the built figure uses
a frozen binding for that fragment. Style matches `asset = {}` or
`frozen = {}` and keeps the receiver's media.

An `element` rail uses the same standalone local declaration as a Canvas
panel. A `placement` wraps one ordinary `at` or `box` declaration with the
same content, bindings and projection options as an editable Canvas float.
Only the enclosing component can select the host facet. A placement
accepts no `side`, `gap`, reserved `slot` or frozen paint `boundary`.
Dual-target connectors remain in `plot.connectors` and consume no component
index. For example, this floating label is painted after the first connector:

```toml
[[plot.components]]
after_connectors = 1
placement = { at = [48, 36], text = { body = { math = "x_0" } } }
```

Full `after_connectors` counts the connectors preceding this entry in
`Plot::get_components()` declaration order. It defaults to zero and capture
omits zero. Counts must be nondecreasing and at most the length of
`plot.connectors`. For counts `[1, 1, 2]`, install the first connector,
the first two entries, the second connector and the third entry, then any
remaining connectors. TOML field order has no effect. Binding paths and
diagnostics use the original indices within each list.

Style addresses each entry by its ordered slot, original facet
selection and content role. Both direct capture and projection from Full
use the corresponding Plot, panel text, Axis, Ticks, Guide, local Element
or placement style. Floating coordinates and content stay on the receiver.
Rulers match by axis or major/minor band; guides retain `guide_role` and
match the ordered group, entry and symbol roles. A style can change
visibility or label appearance while retaining the receiver's axis source,
data, tick positions, prose and image bindings. Grid styles store
`grid_lines = { band = "major", visible = false }` (or the corresponding
minor band and visibility). The band must match. Only visibility transfers;
the receiving axis, supplier, tick positions and target remain in place.
Applying a style preserves the receiving side, gap, selection, scientific
inputs, table geometry and text content. Style excludes `after_connectors` and preserves the receiver's
connector declarations and order. Missing or incompatible roles fail the
whole edit.

### Matrix Full Recipes

The optional `plot.matrix` table adds regional rules to the ordered
`input.columns` or `input.pairs` selection. Its presence requires at least
one rule and builds `RecipeFigure::MappedMatrix`, still of `PlotKind::Matrix`.
Omit it for the native `RecipeFigure::Matrix`. Clearing the last pair with
no other rules restores that native declaration on Full capture.

```toml
[plot.matrix]
diagonal = { mark = "pair" }
upper = { mark = "blank" }
pairs = [{ x = 7, y = "7", mark = "pair" }]
edits = [{ x = "7", y = 7, theme = { preset = "science" } }]
```

Each `diagonal`, `off_diagonal`, `lower`, `upper` or `pairs` record declares
exactly one `mark` (`"pair"` or `"blank"`) or `draw`. Each pair uses both
original keys, never positions or display labels. Apply the native selection
order in `02_RENDERING_CONTRACT.md` after rebinding both axes and the corner
mask. Preserve shadowed and empty regional rules. Explicit pairs must be
occupied, even when their mark would match the default.

Resolve each independent `draw.plot` once with its own inputs. For a
`draw.recipe`, bind the attached fields to the parent observation domain
once, then project all rows, including their aligned IDs, into each effective
child. Equal-key draws use `value`, unequal-key draws use `x` and `y`; both
allow `data`. The `"pair"` mark selects the general bivariate rule even on
equal keys. A function fails capture at its draw path without evaluation.

`edits` is a sparse list keyed by `x` and `y` with the same physical controls,
overlays and element edits as [Marginal](#marginal-full-recipes). Apply edits
only after the new rules have selected actual mounts, including blanks.
Reject duplicate addresses within either list and edits without a live
mount. Never substitute a captured cell for its producer.

For live remounts compare the effective draw before and after rule
selection at the original pair, including whether it receives a value or
a pair. Sharing a cell address or plot kind does not establish declaration
identity. The [remount rules below](#regional-remounts) apply to both hosts.

### Marginal Full Recipes

A Full `kind="marginal"` Plot keeps the paired `input.xy` measurements.
Omit `marginal` for native scatter and KDEs. Otherwise declare one or more
of `joint`, `top`, `right`, each with one logical `draw`. Rebuilding returns
`RecipeFigure::MappedMarginal` with `PlotKind::Marginal`.

- `plot.marginal.joint.draw.plot` (likewise on Top and Right) is an independent
  single-area Full Plot. Its requirements have their own observation domain.
- `draw.recipe` and `draw.bind` use the [panel projection](#mapped-panels)
  protocol. Joint provides `x` and `y` in paired order; `value` selects
  paired X on Top and paired Y on Right. `data`
  selects from that projection, including available Hue, Group and named
  `draw.fields`. Each attached field binds the full parent row domain before
  gathering paired slots. The nested recipe's bindings are private.
- A function is not portable. Capture reports the actual side's draw path
  without executing it or substituting its last result.

Mount the logical drawing once, then apply physical parent controls.
The child returned by `get_panel` already has physical axes. Its standalone
Full Plot records `axis_order = "transposed"` for a transposed producer
(e.g. a Right histogram or a Top or univariate Matrix Q-Q plot).
The default `"direct"` (including a Right Q-Q plot) is
omitted on capture. The order maps logical scientific coordinates to physical
axes; it does not permute the inputs, reducer, or record IDs. Axis declarations,
windows, labels and authored geometry are already physical. Scientific layers
carry their own order. Reading the snapshot or mounting it as an independent
`draw.plot` with the same orientation must not exchange axes or layers again.
Moving a strip drawing between Right and either Top or a univariate Matrix
cell exchanges them once, in either direction. Transposition requires
one Cartesian pair of numeric primary axes, without secondary or floating
axes, coordinate grids or a projected window. Grouped producers have
their own orientation even with a continuous grouping axis; a strip
factory cannot exchange their axes.

For a detached projected `xy` or `samples` Plot, `row_slots = [0, 2, 3]`, for
example, gathers those distinct zero-based observations in order from the
original equal-length vectors, including `source_rows` when present. Retain
both the original column slots and the aligned observation slots. Reject
incompatible source maps on capture and out-of-range slots on binding.
The selection belongs to this Plot, not independent layers. A panel recipe
already receives projected columns and cannot apply a second selection.
Export the parent instead to recompute paired membership on new data.

`theme` sets the explicit slot, `theme=false` restores inheritance, and
omission leaves the producer's theme intact. `local_axis_overrides` target
the child with `target={kind="each"}`. Ordered `overlays` retain their own
`plot`, attachment options, first declaration `slot` and any partially
`removed_slots`. Completely removed contributions supply no data. If an
independent axis survives its layers, an `overlays` entry declares only
`secondary_axis` and its zero-based `index` on that side, in attachment
order. The index must be the next available on that side.
`removed_layers` selects deleted draw-owned layer slots. `layer_draw_order`
and `element_overrides` address the live child after mounting. The same
rules apply to a facet's `regions`.

A `replacements` entry names the original `target` and supplies a native
`layer` (including its slot), or a single declaration in `point_layers` or
`bar_point_layers`. Added slots stay fixed. Replacing an editable primary
allocates an added slot in its original draw position. Removing the
replacement leaves only the original target's removal.

A `siblings` entry identifies an authored `layer` slot and a zero-based
`path` through the original groups (empty at the layer). Its `children` give
the complete current order: each integer selects a distinct original child,
each element declaration supplies a replacement, and omitted originals
retire. Restore descendants before ordering their parents. Properties and
channel selectors then address the resulting live tree. Preserve surviving
declarations and their member edits when rebinding the draw; a replacement
owns fresh identities and its own inputs.

A mounted override normally owns the keys in `properties`. When it also
overrides a producer value with inheritance, `fields` names its complete
set of owned properties. For example, `fields=["point_alpha","point_size"]`
with `properties={point_size=6}` inherits Alpha even if the draw supplied
a fixed value. An empty `properties={}` requires a nonempty `fields`.
Omit withdrawn edits when the draw already inherits. Neither a change
history nor null values are stored. Resolve each field on its actual
owner, reject duplicate requests, and restore complete blocks before
their finer directives.

A regional `channels` row addresses a whole declaration by its local
`selector` and carries its own mapped `point_color`, `point_size`,
`line_width`, `point_alpha`, `line_alpha` or `fill_alpha` using the native
channel syntax. Bind observation vectors to the receiving layer's rows;
a single Alpha retains its one-value binding and broadcast. Keep the
draw's inputs independent. A property can belong to only one of
`channels` and `element_overrides` at that address. Member selectors cannot
own a channel. A later fixed value or inheritance drops the regional
mapping and its binding.

If an authored layer's unique Point or Line is replaced, removed or no
longer unique, its layer may still own the channel. In this case
`layer_channels` names the `layer` slot and its current `point_color`,
`point_size` or `line_width` inputs. A value of `false` withdraws a
producer input. Leaf appearance and member edits retire with the leaf.

The same declaration, sibling and channel rules apply to keyed
`inset_edits` at the complete original panel path. Only that occurrence
owns the new inputs. Style leaves data bindings and structure in place.

#### Regional Remounts

When parent IDs, Hue or Group change, an unchanged independent `draw.plot`
keeps its edited child and occurrence. A regenerated child has a fresh
occurrence: query new references; earlier frames still describe their own
data. Only the same projected `draw.recipe` can reapply draw-local portable
edits to matching layer declarations, roles, sides and authored paths.
A different draw or a fresh function result supplies its own content.

Resolve member edits on the actual receiving layer, including its own ID
field when supplied. Keep `row_id` if the original source and ID field still
identify the key and it is present. Equal integers from a different field
do not match. Keep `row_slot` only for the same ordered observation
projection and unchanged ID capture. Keep `group` only for the same grouping fields
in the same roles and a surviving original key. Typed members must still
resolve in unchanged observation and grouping domains. Changing an
unrelated column does not retire these edits. Drop invalid member edits
individually on live remount; they must not reappear on a later remount.
Full rebuild resolves recorded selectors against the supplied bindings:
an ID can follow a row across a reorder, but a missing member is an error.

Across draw changes, independent host overlays keep their edited content
and relative order by attachment and contribution ordinal, including
partial deletions. Reassign local slots around the new draw's own layers;
never revive a removed contribution or transfer its edits to the new
occupant of its old slot. Recapture the live addresses and edits under
the same Full portability limits. A failed remount leaves the prior
mounts and edits intact.

### Faceted Full Recipes

`Faceted::get_recipe()` and `Faceted::recipe(path)` capture the independent
or mapped scientific root. Both have `_with_operation` forms. The exclusive `[faceted]`
figure declaration builds `RecipeFigure::Faceted`, with the same native
check, layout, render, results, publication and recapture path as a Canvas.
The same Full `faceted` declaration can supply a Canvas grid panel or
ordinary composition content. It retains the independent series or mapped
draws, both theme slots and the edits on the mounted occurrences. Binding
roles and dimensions start at the actual owner, for example
`canvas.panels[0].faceted.panels[1].plot.input.xy.y` or
`placements[0].faceted.map.inputs.fields[0].values` with the mapped row
domain `placements[0].faceted.rows`. Independent mounts have independent
inputs unless the author shares a binding. A Canvas Layout retains the
external footprint as a refillable slot. Faceted has no Layout scope.

Independent series and portable maps accept `PlotRecipeScope::Style` through
`get_recipe_with_scope` and `recipe_with_scope` (Python `scope="style"`).
The `[faceted]` style root requires `scope="style"` and its effective
`theme`. For a series, each entry in the nonempty `panels` list pairs an original
`facet` with a child Plot style. Canvas panels and floating placements use
the same `faceted` role with an optional explicit child theme. Projecting
a Full recipe with `style()` needs no data. Selecting a series or ending
a path with `PanelPath::facet` in `style_in` makes the selected owner a
style root, resolving its theme through the actual parent chain.

A mapped style uses `map` instead of `panels`. Its `draw` holds exactly
one child Plot style: `plot` for an independent snapshot or `recipe` for
a projection. Independent `region_plots` match the actual strip or Matrix
rule. Match `margins` by the set of original `over` keys, pooling `mode`
and shared versus alternate draw. A shared margin follows the default.
Sparse `edits` match occupied original facet keys, distinguishing a
detached `plot`, a `replace` draw and ordered live `overlay` draws.
A keyed theme changes the occurrence; `false` requests inheritance.
A missing or ambiguous role fails the whole operation. Unedited ordinary
membership may change. Selecting one mapped Plot without inputs requires
an explicit key and a uniquely determined standalone Plot style; a key
with occurrence-only controls needs the enclosing mapped style.

Style updates the receiving draw declarations and their installed
occurrences together. A projected Full draw retains the receiving
`recipe`, `bind`, collections and input fields. Optional `draw.appearance`
is a child Plot style of that recipe's kind, applied after binding on
each generation. This preserves local defaults, scientific inputs and
new memberships across recapture, row changes and subsequent margins.
A map style carries no projected rows, bindings, contribution slots,
layer ordering or deletion commands. An opaque function draw fails at
its declaration path without executing the function.

For a series, `apply_style` requires the same occupied keys and compatible Plot roles;
acquisition order, physical positions, track policy and input values may
differ. It transfers legend policy and composition, explicit child themes
(including clearing them), and Plot appearance. Optional `empty_panels`
pairs retained crossing keys with explicit themes or note styles. Target text, data,
layout, scale sharing, edit ownership and construction defaults survive.
Retained crossing notes match ordered text roles within the original key;
their text and positions belong to the receiver. A facet-owned region
matches the original Matrix pair or Marginal strip. Transfer explicit
theme sets and clears, and display requests on matching physical axis
controls. No selector, scientific window, removed layer or draw order
is installed by those controls.
Extraction never calls a draw factory. A composition plan with a Faceted
base has no whole-plan style.

`layout` is `"row"`, `"column"`, `"grid"` or `{wrap=N}` with the original
positive native column request. `scales` defaults to `"fixed"` and also
admits `"free_x"`, `"free_y"` and `"free"`. Optional `faceted.space` uses
the same `FacetSpace` declaration as `plot.facet.space`: `"equal"` (default,
omitted on capture), `"by_x_span"`, `"by_y_span"` or `"by_both"`. Recompute
weights from the rebound plots at their current physical positions. The
policy adds no bindings or measured geometry. `size`, `theme` and
`default_theme` are native requests. A nonempty ordered `panels` array
stores each occupied `facet` (the common `FacetCell` grammar) and its full
`plot` in acquisition order. A tuple-valued single key is not a crossed
cell. The native constructor checks shape and uniqueness, recovers each
dimension's first-occurrence order and applies `faceted.empty` (`"drop"` by
default, omitted on capture, or `"keep"`). The policy creates no bindings.

On a kept grid, optional `faceted.empty_panels` records only explicitly
decorated empty crossings. Each entry names a unique unoccupied `facet`
of existing side levels and supplies a `theme`, a nonempty `annotations`
array, or both. Use ordinary panel text declarations with axes-relative
positions and no further target. The occupied `panels` order and all
binding roles are independent of this array. See the retained intersection
contract in `05_LAYOUT_SYSTEM.md`.

The optional `legend_policy` (`"per_plot"`, `"shared"`, `"hidden"`) and
`legend_composition` (`"combined"`, `"separate"`) are independent requests.
The defaults are `"per_plot"` and `"combined"`. Retain the chosen composition
even while sharing is off. Recompute shared sections from the rebound children.

Optional `row_order` and `column_order` arrays retain explicit display
requests independently of `panels`. Each entry uses the same side grammar
as a crossed cell: e.g. `{key=["N","all"]}` is a single tuple,
`{nested=[{key="N"},{total=true}]}` is a nested side. The reader checks
the exact permutations against independent panels before resolving inputs,
or against the current dictionary after binding a map.
Ordering never renumbers binding names, role paths or parent targets, even
on recapture. See `05_LAYOUT_SYSTEM.md` for applicable sides and wrapping.

Each Plot owns its input modes, theme slots and editable declarations.
The path `faceted.panels[i].plot.input.xy.y`, for example, selects that
occurrence's Y role. Unrelated sources are disambiguated by acquisition
ordinal; explicitly shared bindings keep one logical input. Reading and
rebinding use the ordinary binding graph. Joint domains are trained from
the current children at preparation, not recorded as old limits.

A panel records ownership alongside the installed Plot declarations.
`parent_axes` counts the trailing occurrence-local axis requests;
`parent_theme` records an explicit set **or clear** that follows replacement.
`parent_annotations` names the live added-layer slots of parent guides
and notes. Their targets, drawing order and edits use the Plot codecs once.
Removing an annotation retires its slot. Restoring these boundaries keeps
`get_panel` independent and lets `replace_panel` transfer just the parent
requests to a new occurrence. A stale slot or mismatched target is an error.

For a composite member, `faceted.panels[i].regions` and
`faceted.map.edits[i].regions` use the same sparse list. Each entry targets a
single local `panel`, such as `[{marginal="joint"}]` or
`[{matrix={x=7,y="7"}}]`. Resolve the enclosing facet first, then this
suffix against the mounted drawings after selection and masking. Reject
duplicate, missing, native or masked targets. The physical
`local_axis_overrides` and explicit `theme` (including `false` to clear)
follow replacement by original keys. Keep these axes outside the child's
own controls. A snapshot keeps its effective explicit theme.

For generated members, record only the occurrence's additional
`element_overrides`, `removed_layers` and `layer_draw_order` in this list;
the shared draw retains its own edits. For independent panels and manual
replacements the Plot itself carries these edits. Rebuild against fresh
occurrences; replacing a member retires its element references and edits.

#### Mapped panels

`faceted.map` and `faceted.panels` are mutually exclusive. For a map, supply
`rows` (row layout), `columns` (column or wrap), or both (grid). Each side is
a nonempty ordered array of `{key, field}` declarations. The `key` is the
original dimension identity for pooling; `field` is an editable category
reference. One field produces a raw level, several a nested level. Rebuild
the occupied cells from current rows before validating orders, retained empty
crossings and original-key edits. Never serialize generated child data.

`inputs` declares the common observation projection. It may be empty;
the dimensions determine its length. `source_rows` binds exact observation
identities. Its `fields` and the separate `draw.fields` arrays bind each
`numeric`, `category`, `boolean`, `id`, `date`, `instant`, `duration`,
`text_values` or `estimate_status` column by `values`, with a stable
original `key` and a local `alias`. The common inputs also accept a compatible
`role` instead of an alias. For example `faceted.map.draw.fields[0].values`
may select a replacement measurement without changing its inner Plot key.
Temporal fields accept original roles `x` and `y` and use the same exact
keys as the corresponding Plot axes. Only `kind="duration"` accepts
`duration_unit` (default `ns`), using the Plot elapsed-unit vocabulary.
The Scatter `labels` role preserves its actual category or native
`text_values` input. A Full Plot selects the latter through `Data` with
`labels_at.value_type="text_values"`. Rebind native declarations in memory;
missing labels and present empty trees remain distinct.

For PointInterval, Coefficient and Forest, only explicit availability adds
the `estimate_status` role. Its `values` is the Plot status declaration:
for example, `{kind="boolean",values="ok"}` with a table binding.
Retain a direct status vector as such; for Boolean and category declarations
select the original column and decode it again on replacement, retaining
the complete ordered category mapping. An inner Full Plot selects that
source through `Data` with the matching binding type. A callback reads the
enum sequence via `values(DataRole::EstimateStatus)` or passes the projected
`PanelData::estimate_status` declaration to `Plot::with_estimate_status`.

For Python wide, indexed, column-sample and Heatmap grid draws, and for
square Matrix draws with direct variables or numeric discovery,
`draw.collection` records one external numeric collection requirement.
A direct rectangle has its own binding. Resolve ordered selectors or
explicit numeric discovery against the original logical column axis at
attachment and on each replacement, including for Plot recipes mapped
through `PanelRole.DATA`. The inner primary
input consumes that whole projected collection, independently
of scalar fields such as hue or group. Neither the current list of columns
nor a discovery request on the panel's own field directory is substituted.
A whole collection in the inner draw requires this outer supply.

For Heatmap, the inner role is `plot.input.grid.fill`. The outer collection
accepts ordered keys, signed indices or a slice on the parent table, or
a whole independent rectangle. Heatmap has no numeric discovery option.
Bound row labels follow the projected rows; literal labels must fit the
resulting axis.

For a projected Marginal or Matrix, `draw.region_collections` supplies
the same kind of outer reference separately for each regional draw that
consumes a whole collection through `data`. For example,
`draw.region_collections.joint={binding="data",numeric_only=true}` supplies
`plot.marginal.joint.draw.collection` in the private host recipe. Use
the actual rule name, including `"pairs[0]"` for the first Matrix pair
override. For a paired regional draw, `draw.region_x_collections` supplies
the X matrices by the same rule names. A shared coordinate vector is a
row field. Missing or unused supplies are invalid. The host's own
`draw.collection` and each regional selection have independent column
axes and binding paths. Gather the captured source rows first by facet
or subtotal, then by regional membership. On a wide split, each expanded
observation addresses its original source row but retains its own slot
and ID. Generated row positions use that source row. One column keeps
observation IDs; multiple columns
establish a new row-major cell domain. Grid projections require a facet
draw and cannot consume a regional supply.

For each collection, retain intermediate selections as external binding
references. Resolve each step on the preceding logical column axis at
every replacement, keeping member positions on the original table.
When attaching a new collection recipe to a restored split without a
retained table, only explicitly captured numeric fields from one
original table can supply the collection.

When converting a wide row split, the primary numeric `y` or `value` entry
in `inputs.fields` carries the original `column_identity` policy and an
unscoped collection selector in `values`. Only that entry establishes the
rectangle. Resolve it first, preserving field order for positional draws.
For example, `values={binding="data",numeric_only=true}` discovers the
current numeric columns on every build, including after a single-column
capture. The field key identifies the projected role, not the current
singleton column. No parent Plot or generated child data is required.

For a rectangular Heatmap split, `inputs.grid.fill` carries the actual
unscoped rectangle selection. Recreate the leading `x`, `y`, `fill` roles
in that order before projecting cells. The two axes are generated on
the current rectangle: zero-based column and row positions retain their
original member addresses independently of display labels. Neither
`column_identity` nor numeric discovery applies to this grid.

The other fields, including draw-local fields and facet dimensions, use
the original `rows`, `cells`, `wide` and `records` scopes as applicable.
Only a wide split supplies numeric `{generated="rows"}` or categorical
`{generated="columns"}` fields without another binding. Repeat a row-scoped
attachment across the selected columns before gathering panel members.
For estimate availability the nested `values` reference carries `scope="rows"`.
Repeat the actual direct, Boolean or categorical source, retaining the
original source slot separately from the expanded observation slot. A single
selected column still records row scope for subsequent changes of width.
`source_rows` identifies expanded observations and cannot be broadcast.
Subtotals gather each matching cell once in row-major order; column levels
and edits use the generated raw keys, never their display labels.

`draw.recipe` is a structured Full Plot with its own version and binding
namespace. `draw.bind` substitutes the projected `data`, `x`, `y` or `value`
for panel inputs. A binding used by one whole auxiliary geometry vector
instead takes an explicit outer vector, for example
`draw.bind.kde_x={values={binding="curve",key="time"}}`. The inner role
determines its type and component row domain. The outer selector is editable
and runs once per build, before drawing panels. Neither a panel role nor
an enclosing table default supplies a missing component source.
References inside the inner namespace remain local; file defaults are
removed, never read on a panel. When embedding a Full Plot, resolve
same-document uses against its own library before dropping that library.
An embedded Plot and its projected appearance cannot require local files
for tiles, formulas, legend images, rails or floating components. Independent
draws and regional plots use the enclosing document's file base and
definitions, including after relocation.

An optional nonempty `draw.region_plots` table supplies independent Plot
rules alongside a projected host. Each entry is an independent `{plot=...}`
draw in the **outer** binding graph, for example
`faceted.map.draw.region_plots.upper.plot`. Resolve it once per declaration;
its observations and IDs are independent of the host. Matrix allows
`diagonal`, `off_diagonal`, `lower` and `upper`; Marginal allows `joint`,
`top` and `right`. Each must be a single scientific area. A rule must not
also be specified inside the host recipe. Install all rules before applying
Matrix precedence, pair overrides or the corner mask.

`shrink` is optional and an explicit `false` survives the round trip.
Each `margins` entry records
its original `over` fields, `mode` (`nested` by default or `independent`)
and optional alternate `draw`. Recompute each subtotal from its members.

An existing plot instead uses `draw.plot`: one ordinary Full Plot in the
outer binding graph, with its own owner and row or rectangle domain.
For example, `faceted.map.draw.plot.input.xy.y` is the existing plot's Y,
independent of `faceted.map.inputs`. It accepts no draw-level `recipe`,
`bind`, `binding` or `fields`. Resolve the plot once per declaration and
mount its independent configuration on each applicable key, including
new keys. The same alternatives apply to margin draws and to each
replacement and overlay. An explicitly shared binding remains shared.

Each `edits` entry selects a unique occupied `facet`. `replace` installs
another draw; `plot` instead installs a manual replacement detached from
the draw inventory.
Only live `overlay` draws are recorded. The parent controls (`axes`,
`theme` or `inherit`, and `annotations`) stay outside the child. When
contributions are interleaved, `contribution_slots` lists the first slot
of each overlay followed by each annotation. Reinstall in slot order,
remove the individual `removed_overlay_slots` from partially retained draws,
then restore the mounted declarations. Root edits use the same
`removed_layers`, `replacements`, `siblings`, `layer_channels`, `channels`,
`layer_draw_order` and `element_overrides` as a mounted scientific drawing.
Only the selected occurrence changes. Rebinding the same projected recipe
resolves surviving siblings from the new draw and restores whole channels
before checking membership. A replacement draw retires the old edits.
For a projected primary, validate `row_slot` against the original slots
present in the rebound panel and `row_id` against its effective IDs.
Region selectors stay relative to that child. A missing member is an error.
Row-ID changes replay partial deletions by ordinal within the draw. If its
layer count changes, reject the ambiguous edit.
An unrepresentable function draw fails at its declaration path.

### Plot layout connections

Full `plot.connectors` uses the same ordered declarations as
`canvas.connectors` below. Rebuild them once on the declaring Plot after
rebinding its scientific inputs. A facet step selects an occupied cell by
original key, independent of its display position. The links are editable
Component roots, not scientific layers, and do not change the layer slots.
A missing target fails at its connector and endpoint. Direct Style capture
and projection from Full omit the connections and preserve the receiver's.
The usual restrictions on Plot hosts and ordinary floating placements still apply.

### Scientific Plot insets

Full Plot recipes store ordered `[[plot.insets]]` entries. Each has a
nested Full `plot` and a `rect` containing exactly one four-number
`fraction` or `px` array (left, top, width, height). Both use the native
`LayoutRect` rules relative to the parent's final scientific area.
`source_window` uses the same typed x/y bound pairs as Canvas zoom;
`connectors` defaults to false. Omitting the window preserves automatic
inference when connectors are requested. No inferred coordinates are saved.

```toml
[[plot.insets]]
rect = { fraction = [0.5, 0.1, 0.4, 0.4] }
source_window = { x = [1, 3], y = [2, 4] }
connectors = true
[plot.insets.plot]
kind = "scatter"
input.xy = { x = {binding="detail_x"}, y = {binding="detail_y"} }
```

Use the same original-key `facet`, `target="all"` or explicit path
list `target` as for panel annotations. Regional targets name Matrix
cells or Marginal strips. Capture writes the actual zero-based `slot`;
omission on input allocates the next native slot. Rebuild acquires the
regional drawings first and rejects collisions with their own slots.
A batch has one child declaration, including both theme slots and an
independent input domain such as `plot.insets[0].plot.rows`. The copies
installed on selected drawings do not add bindings or declarations.
`plot.inset_edits` records only subsequent changes by complete local
`panel` path beginning with a facet or region and an inset step. The
mounted drawing rules for `element_overrides`, `removed_layers` and
`layer_draw_order` apply. Inset selectors retain named layers and the
role of a guide, bracket, panel tag or path label alongside its element
path so Style can check the receiving leaf without loading the original
data. Missing or unoccupied keys fail on rebinding.

Style retains the declaration slots, destinations, nested Plot styles
and visual occurrence overrides. The receiving rectangles, window and
connector requests, data, construction defaults and layer order survive.
Apply the shared child style first. Keep more specific edits on the
receiver, then apply incoming overrides to their matching keys and roles.
A child without an explicit theme inherits from its actual parent at
each use, including a mounted drawing or a themed facet.

### Legend content plans

`plot.legend_content` and `canvas.legend_content` describe the owning
legend's requests against its automatic baseline. Omit the field for
automatic generation. `replace` takes a nonempty list of groups and
excludes every other field. Otherwise supply one or more of `prepend`,
`append` and `edit`, each a nonempty ordered list.

```toml
[plot.legend_content]
edit = [
  { update = {kind="entries", field="site", entry="A"}, label = "North" },
  { move = {kind="entries", field="site", entry="B"}, to = {before={kind="entries", field="site", entry="A"}} },
]
```

`prepend` and `append` use independent authored groups. `replace` and
edit items also accept native groups or entries as `{reference=...}`.
A reference carries its original keys and optional owner, field, channel,
unit and domain selectors. It resolves on the rebound baseline when
the owner is active. A hidden or dormant plan still round-trips.

Each `edit` row uses one of these forms:

- `insert` names a gap (`{before=...}` or `{after=...}`) and `items`
  supplies a nonempty sequence of `{group=...}` or `{entry=...}` records.
- `remove` names a native target. `move` names a target and `to` a gap.
- `update` names a target and supplies `label`, `symbol` or both.
- `replace` names a target and `item` supplies one matching record.

All references address the unedited baseline. The order of adjacent
insertions survives capture. Group and entry bodies share the native
guide codecs, including image and formula bindings. See
`08_GUIDE_SYSTEM.md` for selection, conflict and routing rules.

Style matches authored groups and the ordered insert, update and replace
roles by section, selector and item kind. It transfers appearance while
keeping the receiver's text, image inputs, samples, references, moves and
removals. Omitted content style leaves the receiver's plan intact. Canvas
Layout drops the plan with the old content.
### Canvas Recipes

Complete Canvas declarations retain actual named anchors, footprints, independent
theme slots, prose, guide policies, automatic panel-tag rules, independent
axis-collection policies, range groups and ordered floating placements.
Plot declarations, text panels, local image paths and typed asset,
native-configuration or frozen-output requirements remain distinct. A supplied
native configuration must be portable; it cannot introduce application callbacks
through a content binding. Bindings shared by explicit declarations remain
shared across panels. Independent sources receive names based on the actual
owning panel or placement. A grid or rect panel's `canvas` is a native Canvas
declaration. Keep its local `theme` and `default_theme` (including absence)
and resolve inheritance through the actual mount. The shared input registry
covers the whole tree; a nested owner contributes its own path to an
independent binding name. For `native` supplying a whole grid, keep the
original binding and resolve descendant range paths on its rebound grid.

A grid declares both `rows` and `columns`. Use `free = true` for a
gridless Canvas; omit grid dimensions, cuts, tracks and headers. Both
kinds accept free items in `canvas.panels`. Each has one content source
and exactly one of `rect`, `at`, `box` or `slot`. A native panel uses
`rect = { fraction = [0.1, 0.1, 0.8, 0.6] }` or
`rect = { px = [8, 8, 120, 60] }` in left, top, width, height order.
The rectangle follows the native Canvas LayoutRect rules in `05` and
accepts the same content and fixed-frame options as a filled grid panel.
The other targets use editable Placement declarations. Frozen paint
boundaries and dual-target connectors cannot be mounted as panels.

The optional `name` is unique across the level. `free_panel` is the
unsigned 32-bit declaration ID used by panel paths. It defaults to the
zero-based order among free items. Full writes the actual IDs in paint
order, including after moves and removals. IDs must be unique; the next
new item follows the greatest restored ID. A reservation may belong to a
nested Canvas selected by `owner`, including one mounted by `rect` later
in paint order. Covered cells, ordinary holes and vacant template slots
cannot supply a reservation.

Layout removes free items and any alignment or range group that depends
on them. It retains the Canvas and its grid slots and reservations.
Style stores all free appearances in paint order under `canvas.placements`.
Each rect entry wraps the content style in `panel` (for example,
`{ panel = { text = {} } }`); Placement entries use the ordinary placement
style fields. Application matches the mount type and content role at each
position, keeping receiver rectangles, targets, names and IDs. Selecting a
floating Plot or Canvas from Full by name or free path uses the mount's
effective theme. An exact slot borrower inherits from the owner of the
reservation; an inset box uses the Canvas declaring the placement.
A grid panel, composition base or placement may supply a standalone local
`element` directly or through a `definitions` entry. It uses the authored
Element geometry, transform, clip, paint and structured text declarations.
For example:

```toml
[definitions.arrow.element]
kind = "group"
space = "local_css_px"
viewport = [0, 0, 20, 10]
children = [
  {kind="rect", box=[0,4,12,2], fill="#17324D"},
  {kind="path", points=[[12,0],[20,5],[12,10]], closed=true, fill="#17324D"},
]
```

The compact `box` and `viewport` arrays give left, top, width and height.
`space="local_css_px"` selects the local transform. Capture writes the
corresponding native rect fields, viewport, transform and path commands.
Groups retain child order. `layout="badge"` selects `BadgeLayout` and
recomputes flow under the new constraints. Custom layout and build callbacks
fail export at their declaration. Full capture keeps sparse `edits` and
`row_edits` (`row_slot`, `properties`) on their owning elements. A supplied
`native={binding="model"}` retains the whole-object binding across capture.

A direct scientific `layer` uses the authored `added_layers` fields without
an attachment `slot`. A scientific `element.layer` has exactly one root
in `elements`; its bindings belong to that Element. Neither form exposes
the private training host as a Plot. Use the same content fields for a
grid cell, rect, Placement or definition. The declaration retains
`source_rows`, typed coordinates, `from_read_element` and sparse
`element_overrides`. Placement projection and axis references remain
on the use site. Style matches ordered element roles and retains the
receiver's data, projection, geometry and text. Each marker matches one
local `symbol` prototype. A reference guide matches its geometry kind;
a bracket retains its endpoints and label content.

When a source facet consumes a child layer's split, Full stores each
predicate under `source_filters` on that layer. Each entry has the original
`cell` and its own key bindings `split` and (for a grid) `split_col`. Apply
their intersection to the rebound observation domain before destination
routing. An empty match is valid. The source facet's own columns and a
child's split columns may have entirely different row domains. Never use
a previous mask, display labels, coordinates or row IDs as a proxy for
these keys. `source_rows` continues to identify the original observations.

For a primary snapshot, `layer.kind="scientific"` carries the selected
family and its inputs under `layer.plot`. A selected primary or label
collection keeps `layer.source_view` and validates the original cell against
the rebound plot facet. A detached identity mark retains that facet's
key columns as a further `source_filters` entry. Its only remaining owner
is the mark's own layer. The primary's own projection seeds the
panel; a Placement can still name a provider. Sibling attachments are
excluded. An `element.layer` of this kind draws only the `labels_at`
collection on its original anchors. An independently placeable PointLayer
uses the point declaration installed by the native snapshot conversion.
Routed point layers and BarPointLayer still require their parent geometry.

Canvas Style matches the actual `element.role` at each ordered group child.
It transfers paint, compositing and text appearance, preserving the receiving
geometry, local transforms, clips, text content, row selections, responsive
layout and placement targets. Layout scope leaves the grid footprint vacant.

Full `canvas.connectors` is an ordered array of the dual-target declarations
in `05` (Placement and final composition). These are editable components of
the Canvas, separate from `panels`. Install them after rebuilding the actual
panels and their scientific bindings. The array is absent from Layout and
Style; applying a style preserves the receiving connections.

Full `text={body="Calibration"}` supplies a single body. `body` is required;
an optional `title` supplies a separate first row, even for `title=""`.
Each supplied role requires content and owns its nested formula inputs.
A text panel Style without `title` applies only to the body and preserves
the receiving title. A requested title, including an empty style table
resetting its appearance, requires a real title on the receiver. Neither
operation creates a role or replaces receiving text or formula sources.

Full and Layout preserve sparse `canvas.row_tracks` and `column_tracks`.
Each entry has a unique zero-based `index` and a `size`: `"natural"`,
`{fixed_px=80}`, `{weight=1.5}`, `{min_px=20,max_px=90}` or
`{opposite_index=0,width_per_height=1.5}`. An omitted track retains the
ordinary grid rule. The opposite index refers to the other grid dimension,
not to a rendered rectangle. For a split grid, `x_cuts` and `y_cuts` are
ordered position components (`fraction` plus CSS-pixel `offset`); a missing
axis has no cuts. The resulting shape must match `rows` and `columns`.
A cut axis cannot also have track declarations. Style preserves the
recipient's grid, cuts and track policies.

Full and Layout preserve ordered `canvas.alignments` entries with primary
`axis`, canonical direct `panels`, `box` and `edges` under the native
`AlignmentOptions` and `AxisRef` validation. Reading resolves canonical
panel aliases, rejects duplicate or aliased members, secondary/floating axes
and invalid baseline options, and keeps repeated declarations and member
order. A Full recipe validates compatible filled members at build and retains
explicit vacant slots for later refill, while unknown holes remain errors.
Layout keeps groups of retained grid slots, including vacant slots, and
drops groups with free members. Only filled members participate
in the calculation. Replacements and removals of aligned members fail.
Style captures and projects no alignments, and applying a style preserves the
receiver's alignments.

Canvas layout scope retains the grid, footprints, reservations and layout
policies while removing the previous panel contents and their scientific
requirements. A vacant slot is a fillable anchor with its full footprint,
distinct from a deliberate reservation. Filling it by name or anchor restores
that footprint. A nested `canvas` in layout scope must itself have
`scope="layout"`. Each level keeps its Domain and Ticks groups when every
path addresses a retained slot, with original names or anchors at each step.
Drop a whole group that depends on a removed facet key, and omit scientific
scale groups. Range groups coordinate only actual filled scientific peers.
A complete declaration can retain a partially filled template through
explicit vacant slots; missing content in an ordinary full panel remains
an error. Both Full and Layout retain `auto_panel_tags`, `collect_axes` and
`collect_axis_titles`; Style does not capture, project or replace them. No
measured layout is serialized.

### Style Scope

`PlotRecipeScope::Style` and `CanvasRecipeScope::Style` extract native
visual requests without source observations. The selected root records its
effective complete Theme; descendant native owners retain their explicit
theme requests and inheritance. The style document has no construction-default
theme slots. A complete or already scoped declaration can also be projected
with `Recipe::style`, including a grid Plot or nested Canvas selected with
`style_in` by its complete path. Resolve that root's theme through the
actual ancestors, even when the source is already a style. Descendants
match local panel names or anchors within the selected branch. This
projection requires neither the old files nor fonts. Theme capture retains
`annotations.text_frame` and `annotations.label_leader` as complete
independent roles; nonportable leader strokes or callbacks fail extraction
before changing any receiver.

Applying a style to an existing owner retains its input snapshots, scientific
windows, exact ticks, category membership and order, statistical policies,
authored text, and local construction default. Local text appearance and
layout, numeric presentation, guide paints, color maps and scale policies,
and actual layer visual requests are restored together. Ordered layer slots,
raw key roles and populated Canvas owners must have compatible targets.
Named panels can move to other anchors without changing their style identity;
the receiving grid's dimensions and footprints remain its own.
Bound opacity styles use the receiving encoding's original values and
selector relationship, with the declared mapping reapplied to that domain.
A scalar style cannot take the place of a bound value source.

Every Style `TextLayout` excludes scientific positions. This applies to
structured text, Plot `text_layouts`, Canvas `guide_text_layouts`,
`labels_at.layout`, PointLayer `label_text_layout` and local `text_layout`
edits, including those inside attachments and panels. Direct capture and
projection from Full omit a data-direction `orientation` as a unit. A
handwritten Style cannot supply `from` and `to`. Fixed screen rotations,
ordered tick angles and other visual layout fields remain portable. Full
retains the complete direction and both typed endpoints.

Keep each receiving data direction when replacing or resetting the visual
request, even for a color-only style. When a new local layout would mask
an inherited data direction, retain that direction in the new layout as
well. For instance, a new bound-label alignment must respect a receiving
PointLayer fallback direction. If both layers already specify directions,
preserve each separately. Never infer a group direction from a bound row.

#### Structured text appearance

Plot and Canvas `title`, `subtitle` and `caption`, Plot `x_label`, `y_label`,
`color_label` and `raincloud_hue_label`, Canvas header and row-title `text`,
and TextPanel `title` and `body` accept a `fragments` table alongside the
existing block `style` and `layout`. Use the same declaration for direct Style
capture and projection from Full. For example, within a Plot style:

```toml
title = { fragments = { "scripts.superscript.math" = { color = "#18508C" } } }
```

Each quoted key is a complete structural path from this Text's root, ending
at an actual `plain`, `math`, `formula`, `span`, `subscript`, `superscript` or `scripts`
run. Descend through a span or unary script by appending the child's kind.
For paired `scripts`, insert the actual slot name (`base`, `left_subscript`,
`left_superscript`, `subscript` or `superscript`) before the child's kind.
The example styles a superscript formula even if other script slots differ.
The distinct `formula` role can style a graphic without transferring its
asset, input name, dimensions or description.
The path is a single key; it adds no nested TOML container per ancestor.

Capture only explicit local `TextRunStyle` requests. A referenced path must
identify exactly one run on the source and on the receiver, counting unstyled
siblings too. Neither wording nor order resolves ambiguity. Match the owner
first, including named panels and header start/span. Reject missing or
ambiguous roles with their path before committing any changes.

Replace the local style at each matched run and leave all other runs alone.
An omitted fragment table makes no inline changes. The receiver keeps its
text, alt descriptions, independent formula sources, syntax, direction,
level, break policy and macros. These are not style fields. An actual inline
change invalidates whole-input markup and its spans; equal local requests
or changes limited to block style/layout retain the import.

#### Guide titles, layer keys and observation labels

In a Line style, for example:

```toml
line_width_label = { layout = { alignment = "end" } }
series_key = { fragments = { math = { underline = true } } }
point_layers = [
  { legend_label = { fragments = { plain = { color = "#18508C" } } }, labels_at = { alpha = 0.6 } },
]
added_layers = [
  { name = "fit", kind = "line", layer_key = { fragments = { math = { color = "#18508C" } } } },
  { slot = 3, kind = "scatter", labels_at = { color = "#30475E" } },
]
```

Use structured text appearance for `color_label`, `raincloud_hue_label`,
`point_size_label` and `line_width_label`. Require the corresponding mapped
color channel (including Heatmap and Beeswarm color), supplied Raincloud hue,
mapped Scatter size or mapped Line width on the receiver. A block request can
style its automatic title. Only an authored tree can satisfy a fragment request.

Scatter and ordinary Line `series_key`, attachment `layer_key` and ordinary
Line `point_layers[].legend_label` use the same appearance grammar. Require
an existing label at that role. A key style contains neither a directive
nor text. Capture the effective label's appearance only: an explicit
attachment request wins over its source, including `auto` and `hidden`.
Those two policies and unstyled labels contribute no key request. Applying
a style preserves the receiver's choice of inherited or explicit policy
and its original label content. An attachment key never replaces a
supplemental point legend or a mapped key.

Each `added_layers` row names one sibling by `name` or, for an unnamed
layer, by its native `slot`. Require the same scientific plot `kind` or
`authored` for an authored attachment. The latter accepts `layer_key` and
`elements` text requests.
A scientific row can also request that source's guide titles, `labels_at`,
`point_layers` text roles, Heatmap merged-row annotations or its own
`element_overrides`. Point layers use their existing ordered declaration
slots within that owner; empty placeholders in a scientific row skip slots.
Reject duplicate addresses, absent owners and incompatible roles. Never
search for matching display words or use draw order.

`labels_at` applies only to an existing Scatter or supplemental point
binding. It replaces the group's optional `layout`, `color`, `alpha` and
`repel` requests, keeping the receiver's syntax and data direction. Omit the
group when none was requested; an explicit group without `repel` clears that
request. The receiver retains its column, original row IDs, missing values,
displayed trees and member edits. Per-row text and its fragments belong to
the input, even when every row looks alike. Literal `labels` cannot satisfy
`labels_at`; `label_text_layout` is a separate point-layer fallback for
either source. Capture and projection retain the repel policy declaration
without source observations or solved label geometry.

#### Native element text and local text edits

An authored attachment styles its actual text leaves. For example, in a Plot
style:

```toml
added_layers = [
  { name = "notes", kind = "authored", elements = [
      { element_path = [0, 1], text = { fragments = { math = { color = "#113355" } } } },
      { element_path = [1], role = "path_text", text = { fragments = { plain = { underline = true } } } },
      { element_path = [2, "symbol"], text = { layout = { alignment = "end" } } },
  ] },
]
element_overrides = [
  { selector = { layer = { name = "notes" }, element_path = [0, 1] }, properties = { font_size = 17.0 } },
  { selector = { layer = { name = "notes" }, element_path = [1], role = "path_text" }, properties = { font_size = 21.0 } },
]
```

The first index selects a top-level declaration. Further indices enter
groups, counting all children in declaration order. The `symbol` step
enters a marker's single prototype, independently of its observations.
Require the exact leaf role: `elements[].role` defaults to `text`.
Use `role="path_text"` for a path label, including on its local edit
selector even if the edit is the only visual request. A plain Text
and a PathText are not interchangeable. Use the attachment `name` or the
actual unnamed `slot`, never draw order, a text search or the ordinal of
a rendered mark. A scientific Element or Layer in a Canvas grid panel uses
the same rules in the panel's Drawing. A local `element` panel matches
roles on its own tree as described under Canvas Recipes. A bound text
column remains an input, including when the authored element is its empty
template.

Reference guides keep their ordered guide appearance. A separate local
element override on a guide targets its actual attachment and element path
with `role="reference_line"` or `role="reference_band"`. Reject a mismatch
before applying any style: a segment at the same slot cannot receive a
reference line's width edit.

Direct Style and Full-to-Style projection retain the same structured
text appearance, including unique fragment styles and compatible fit
and overflow requests. A text leaf may also specify `visible`, `opacity`,
`blend` and `isolation`. These alone do not reset its typography.
Reject path-incompatible layout both in `text.layout` and in local
`text_layout` edits, before committing the application.

Native brackets use `kind = "bracket"`. A fixed pair stores the ordered
typed `DataPosition` values in `endpoints`; a `Layer::bracket_template()`
omits `endpoints` and consumes the owning layer's `x0/y0/x1/y1` columns
and optional `text` column. `shape` (`curly` or `square`), `side`
(`left` or `right`), explicit positive finite `bracket_depth_px` and
signed finite `bracket_offset_px` preserve the declaration; absent
dimensions restore defaults rather than sharing a stroke width. Optional
Full `text` retains complete structured text, frames, formula inputs and
appearance-only style and layout; capture uses the owning content writer
so formula boxes and nested tile paints keep actual bindings. Style rows
use `role = "bracket"` for text appearance, `shape`, `side`, the two
bracket dimensions, local stroke and path effects, and compositing; they
never carry or resolve typed endpoints, bound columns, source rows, text
content or formula inputs. Bracket-only Style fields require role
`bracket`. Applying a bracket style keeps the receiving endpoints or
template, layer columns, original rows and text body, and rejects a
different role or incompatible text structure. Local bracket edits use
`bracket_depth_px`/`bracket_offset_px` in `element_overrides`; the old
`width_px`/`offset_px` spellings are not aliases.

A path label can receive a style from a label on another kind of guide.
Do not resolve a path binding to project the style. The receiver keeps
its text, alternatives, carrier, geometry, row or group selection,
repetition, member edits and all travel instructions (including station,
direction, line parts, offsets, gap and bending). Measure the receiving
label on its own path. An unresolved marker shape still blocks projection.

`ElementEdit::text` on a required native text element updates the current
declaration. Its appearance therefore belongs to `elements[].text` even
after replacement. The example's independent `font_size` instruction
takes precedence over the text block; clearing it exposes the block's
size. Clearing required content remains invalid. Element placement anchors,
coordinates, transforms, placement offsets and clips stay on the receiver.

A whole-label text replacement has its own appearance. For example, in a
Scatter style:

```toml
element_overrides = [
  { selector = { layer = "primary", role = "data_label" }, properties = { text = { fragments = { math = { underline = true } } }, font_size = 18.0 } },
]
```

`properties.text` addresses an **existing** unselected display-text edit,
never an inferred input label or an edit on a selected member. PointLayer
edits use their actual numeric layer slot. Scientific attachments keep
`element_overrides` inside the matched `added_layers` row, with `primary`
and supplemental slots relative to that source. No observation, group,
member or panel-occurrence selector belongs to Style. Clearing an optional
display-text edit reveals the receiving binding; independent properties
and member edits retain their own precedence.

Both `text` fields use structured text appearance. Keep the block on its
actual tree, the separate `text_style` and `text_layout` instructions on
their owner and the more specific property requests above those blocks,
regardless of TOML key order. Missing or incompatible owners, repeated
paths or selectors, and ambiguous fragments fail the whole application.

#### Plot annotations

Use structured text appearance for authored annotation text. For example,
within a Waterfall style:

```toml
panel_text_annotations = [{}, { fragments = { math = { color = "#113355" } } }]
waterfall_labels = { base = { fragments = { subscript = { underline = true } } }, terminal = { layout = { alignment = "end" } } }
```

Panel notes match by declaration slot. An empty placeholder skips that
slot; the example targets the second note. The receiver keeps its typed
position, including corner, data and fractional references. A position
is never a Style field or a matching key.

`waterfall_labels` addresses the authored `base` and `terminal` names
independently. An appearance requires an existing pair of names; automatic
fallback strings are not authored targets. Resolve fragments before
appending the receiving total. Block appearance covers the complete total,
but a name's inline appearance and description never extend to the formatted
number. `total_format` remains a separate numeric request.

Staged waterfalls bind through `nd::Waterfall::stages` / `stages_from_data`
and `pl::Waterfall::stages` / `stages_from_data`, reusing `PlotAdapter::series`
(`kind::Series`), `.base(...)`, `.base_values(...)`, `.connectors(...)`,
`.terminal_total(...)`, and `.direction_cues(...)`. Full recipes encode staged
inputs under `plot.input.stages` (`category`, `value`, `measure`, and either scalar
`base` or per-row `baseline`) alongside `plot.series` and the optional display
flags `waterfall_connectors`, `waterfall_terminal_total`, and
`waterfall_direction_cues` (also supported in Style recipes). Rebinding validates
`measure` strictly against `"relative"`, `"absolute"`, and `"total"`, converts
`value` in difference units and `baseline` in position units, and preserves
original keys and per-series accumulation.

Stage funnels bind through `nd::StageFunnel::new` / `from_data` and
`pl::StageFunnel::new` / `from_data` with `DiscreteKeyInput` on both `stage`
and `.series(...)` (preserving distinct raw keys without merging by display
text) and `NumericInput` on `value`. Full recipes serialize `kind = "stage_funnel"`
solely through `plot.input.stages` (`stage`, `value`, optional `series`),
rejecting top-level `series`, ambiguous `kind = "funnel"`, and diagnostic
`effect`/`se`/`variance` fields, while supporting `encoding`,
`stage_funnel_connectors`, `stage_funnel_show_values`,
`stage_funnel_percent_labels`, `stage_value_format`, and `stage_percent_format`
in both Full and Style recipes.

For a Heatmap style:

```toml
heatmap_null_row_annotations = [
  { row = "site_b", text = { fragments = { math = { color = "#113355" } } } },
]
```

Match the exact original `row` of an existing merged-row annotation,
independently of declaration order, current row order or displayed aliases.
The same field is available on a scientific `added_layers` Heatmap row,
after matching its attachment address. The receiving cells must satisfy
the usual fully-null row rules. Duplicate keys, missing targets and
ambiguous fragments fail the entire application with their owner path.

Capture only requested appearances, retaining necessary slot placeholders.
Never carry annotation content, coordinates, observations or calculated
values. Generated cell values, estimates and significance marks keep their
existing formatting and role layouts.

#### Axis text roles

`axes.x.tick_label` and `axes.y.tick_label` are one structured text
appearance for all nonempty exact labels on that primary axis. Numeric
and temporal positions, their types, order, reversal, empty slots and
the receiving label trees stay with the receiver. There is no per-tick
identity: compare the complete appearances (including absent overrides)
and reject differences. Never pair labels by position, ordinal or text.
Omit the request when none carries appearance. Applying a request needs
at least one nonempty exact label and all such labels must match. An
all-panel replacement or clear masks the base exact list. Exact appearance
does not install or reset a major generator, formatter or time policy;
a numeric minor format can accompany it. The other axis-option tick
lists remain literal.

`axis_text` addresses existing secondary, floating and panel-local
AxisOptions text slots. For example, within a Plot style:

```toml
axis_text = [
  { axis = { side = "top", index = 0 }, converted = false, role = "label", appearance = { fragments = { math = { underline = true } } } },
  { axis = { floating = "cut" }, role = "explanation", appearance = { layout = { alignment = "end" } } },
  { axis = "x", target = { kind = "each" }, role = "label", appearance = { fragments = { plain = { underline = true } } } },
]
```

Use the secondary axis's explicit side-relative index and matching
independent or converted mode, or the floating axis's unique name.
An unnamed floating axis cannot export a local text appearance. A
`target` identifies a local override by its original selector, distinct
from the base axis even for `each`. Within the same selector and axis,
the last declaration of the requested slot wins, including explicit
clears. Member order is immaterial. Require a target for primary axes.
Duplicate requests, missing slots and incompatible roles are errors.
The roles `label`, `explanation` and `minor_explanation` change only
the title or the corresponding numeric format's explanation appearance;
they supply no coordinates, transforms, units or replacement format.

#### Numeric presentation and application

Numeric presentation preserves the receiving literal unit and authored
explanation. The shared numeric format's `explanation` uses the same block
and fragment appearance as other structured text, including matrix formats
addressed by original variable key. Resolve fragments only against an
authored explanation, never against generated factor or unit text. Block
appearance alone can also style an automatic explanation.
Explicit color domains and centers require a compatible literal
unit reference; the style engine does not infer conversions from display
text. An omitted numeric presentation restores the native omitted policy.
If that policy cannot be represented while retaining an explicit unit or
explanation of the target, applying it reports the incompatible request.
Effective arbitrary formatting callbacks are not portable; generated tick
and format instructions superseded by actual exact ticks are not needed
for the visual projection.

A style is applied by the same native configuration transaction from a
borrowed Recipe or local file. Target role compatibility and scientific
preparation are checked before installation. Failure cannot install partial
visual edits, and a successful Python edit returns the original owner while
retiring its replaced callback roots. Keep the receiver's locator alive
when exact labels mask it or only temporal presentation changes. Decide
from the committed primary policy: a Style cannot supply a new function.
Data adapter lookup context remains available for subsequent input edits.

### Composition Declarations

A `CompositionPlan` owns a snapshot of the actual native or fixed base and
its ordered `Placement` operations. Construction and recipe extraction
do not prepare layout. Each composed step retains its viewport policy
and uses the same frozen composition operation as a receiver's `compose`;
later steps retain the first base's coordinate frame and earlier clips.
Applications may compose captured native callbacks normally, but an
effective program cannot be exported as a portable declaration.

Independent plan recipes distinguish the explicit base from its placement
list. A mixed document may select its own native Plot, Canvas or Faceted root as the
base (`base.native = true`), or declare a different native, image or frozen
source. `build` still constructs the editable native root. An independent
composition restores its actual `RecipeDocument::Composition` through
`build_document`; `composition` explicitly restores that portion of a mixed
document. A standalone Placement can likewise be extracted or written.
The placement-list accessor adopts the base only if a placement depends
on it. Multi-step plans keep separate ordered placement lists and
expansion policies rather than flattening their clipping semantics.

A `Faceted` base, whether supplied directly or through `RecipeFigure`,
is captured as the full `[faceted]` root and `[base] native = true`.
The base and placements share one binding graph. Recapturing a rebuilt
plan preserves the acquisition roles, typed panel paths, display requests
and parent edits. A `native={binding="model"}` content reference can
instead receive a portable `Faceted` configuration. Recapture retains that
whole-object requirement until the mounted configuration is edited.
Using the editable Faceted root base
as a frozen scene supplier (`drawn` or `text_outline` with `source="base"`)
is rejected before input resolution; ordinary keyed placement targets and
picking still address the live base.

All parts undergo structural declaration validation. Full checking
consumes actual native and composition dependencies together. It does
not prove measured boundary locations or render the final result.
Building a native root, taking placements alone, or restoring a selected
composition adopts only that part's dependencies. An unrelated missing
file or unresolved data key cannot become an input to the selected base.
Local asset paths in bases, nested Canvas content and ordered steps retain
their declared path bases on writing to another directory. This includes
images used by tile paints, directly or inside the tile's local Element.
Reading, moving and projecting the recipe do not load these images.
Building the owning declaration or applying its paint style resolves
them relative to the source file and retains the resulting image data.
Saving a declaration does not assert that its tile can be frozen. Use a
direct image tile for a bitmap or local vector paths for an element tile.
Visible mixed image and path children, child clips, effects and unconverted
text in an element tile fail during preparation.

`Recipe::publication_reports(spec, bindings, options)` selects the same
complete product as an image, pages or animation run, without executing
`[output]`, expanding its destinations or requiring a full `check`. It returns
ordered pairs of `PublicationOccurrence` and `PublicationReport`. An image
uses the declared composition base and steps when present, otherwise the
native root. Themes, styles and placement lists without a base cannot supply
an image. Pages and frames retain zero-based occurrence indices, optional
names and exact frame durations before encoding. Validate names as a set
during declaration decoding; batch reconstruction need not scan earlier names.
Prepare shared domains and fixed layout before freezing configured frames.
Inspect and release each newly frozen output before freezing the next, under
one cancellation scope. Already bound scenes, source dependencies, shared
preparation and retained report records have their own lifetimes.

Named scenes in `[sources.<name>]` contain one content declaration or
a base with placements. A `drawn` selector or a `text_outline` path refers
to one such scene or to the explicitly declared `"base"` before the
ordered steps. With `base.native=true` that node is the editable root
itself. Nested content, including Canvas panels, contributes edges
to its owning scene. Check all
links and report the fields on an actual directed cycle before opening
inputs. A downstream scene can use the base even if the base itself uses
a different scene. For each operation, freeze each referenced predecessor
once in dependency order and share that Output across consumers. Checking
also freezes the scenes it needs for extraction. Unreferenced scenes
require structural validation only.

### Reused Native Declarations

A document can declare named typed content under `definitions` and use
it in an actual Canvas panel, composition base or placement with
`use="..."`. A use retains its owning slot and geometry. The definition
and use-point graph is validated even for declarations outside the
requested operation. Unknown names and cycles are declaration errors;
unadopted bindings and local assets are not opened.

`binding_map` at a use replaces an entire logical source name simultaneously.
All original role selectors, value names and shapes remain those of the
native declaration. Nested uses apply each mapping once, from the
innermost declaration outward. File-specific `key_map` is a separate
source option. An in-memory replacement never applies that file option.

`bindings()` reports actual use-point roles as well as the declared
definition roles. `set_selector` can edit a definition, affecting its
remaining uses, or detach an independent use and change just the
addressed selector. `rename_binding` updates declarations, default
source references and use-point mapping names together; it does not change
original source keys or authored display text. Writing retains reusable
declarations and their local path bases. Each ordinary use constructs
its own native owner, while an intentionally shared binding is resolved
once within one operation.

The `.avif` and `.jp2` suffixes select `avif` and `jp2`. Both devices
default to source size and accept at most one of `sizing="source"`,
`width`, `height`, `scale` or `dpi`.
Both keep alpha by default. With `alpha=false`, supply an opaque `matte`
if any transparency remains. `icc` is a complete RGB profile describing
the sRGB samples. Encode `icc` and AVIF `exif` as standard base64 strings
in the document. AVIF `xmp` is UTF-8 XML text.

* AVIF defaults to `lossless=false`, integer `quality=75` (0–100),
  integer `speed=6` (0–10), `full_range=true` and `chroma="420"`.
  Other choices are `"422"`, `"444"` and monochrome `"400"`.
  `lossless=true` selects `"444"`, requires full range and excludes
  `quality`. `pasp=[4, 3]` records horizontal and vertical pixel spacings;
  both must be positive 32-bit unsigned integers. `exif` requires TIFF
  data with orientation absent or 1 and conflicts with `dpi`.
* For AVIF collections, choose `action="pages"` with `output.pages`
  pointing to an `.avif` file. In `output.pages_options`, `primary`
  selects the zero-based cover
  occurrence (default 0). It must exist. The collection keeps repetitions,
  page sizes and order without durations. Remove bookmarks before export.
* JP2 accepts one image. Omitting `ratio` selects lossless coding.
  A finite `ratio` greater than one selects lossy coding. An explicit
  `lossless` must agree with that choice. JP2 rejects `quality`. Explicit
  `dpi` must round-trip through the JP2 resolution fields (see the
  rendering contract). This also applies to independent images in ZIPs.

For example, this output declaration keeps full chroma resolution in a
resized AVIF preview:

```toml
[output]
action = "image"
image = "preview.avif"
image_options = { width = 960, quality = 85, chroma = "444" }
```

For `composite`, `.avif` and `.jp2` accept `--lossless`, `--no-alpha`,
`--dpi` and `--icc FILE`. AVIF also accepts `--quality`, `--avif-speed`,
`--avif-chroma`, `--avif-limited-range`, `--avif-pasp H V`,
`--avif-exif FILE` and `--avif-xmp FILE`. Supply binary ICC and Exif
files and UTF-8 XMP. Use `--jp2-ratio N` for lossy JP2.

For Windows metafiles, use `device="emf"` or `device="wmf"` in
`output.image_options`, or infer the device from `.emf` or `.wmf`.
Both accept the vector `graphics` and `raster_dpi` options and only
`text="outline"` (the default). WMF alone accepts `units_per_inch`
(integer 1–65535, default 1440; `composite --units-per-inch`).
This sets the coordinate grid independently of local image sampling.

For example, add these tables to a plot recipe to halve the WMF grid density:

```toml
[output]
action = "image"
image = "wide.wmf"

[output.image_options]
units_per_inch = 720
```

Use `device="ps"` for PostScript or `device="eps"` for a single
encapsulated figure in `output.image_options`. The suffixes `.ps` and
`.eps` also select these devices. Both accept the vector `graphics` and
`raster_dpi` options and `text="outline"` (default) or `text="embedded"`
(`composite --text`). PDF metadata and tagging are unavailable.
To publish a book, set `action="pages"`, provide `output.pages` and put
the PS settings in `output.pages_options`. EPS accepts only one figure.

For example, add these tables to a plot recipe to sample transparent
marks at 192 DPI while keeping the other marks as vectors:

```toml
[output]
action = "image"
image = "figure.eps"

[output.image_options]
graphics = "mixed"
raster_dpi = 192
```

Use `graphics="vector_only"` without `raster_dpi` to reject local
sampling. Make all marks opaque first, including any point markers.

### Static web page

`action="image"` with `image_options.device="html"` writes one
self-contained, script-free page. The default suffix is `.html`; `.htm`
is accepted too. The page embeds the outlined SVG for the requested
region, including its title and description. It accepts the vector
graphics policy and local raster DPI. It has no action or timing fields.

### Photoshop delivery

For `device="psd"`, `image_options.layers` is `merged` (default) or
`native`, and `compression` is `rle` (default) or `none`. The equivalent
`composite` flags are `--psd-layers` and `--psd-compression`. Omit sizing
to preserve the source grid. Setting `dpi` resamples the image and records
the density. At 300 DPI a 240 × 120 CSS pixel drawing becomes 750 × 375 pixels.

### Page collections

`Pages` captures each complete figure at insertion. `Pages.get_recipe()`
and `Pages::get_recipe()` describe all occurrences in order, including
repeats. Native plots, faceted figures and whole canvases keep their
configuration. Previously rendered figures and composites use a `frozen`
binding. They keep the supplied scene and cannot be laid out again.
A book must contain at least one page.

```toml
recipe_version = "0.7.0"

[bindings]
east = {path = "east.csv"}
west = {path = "west.csv"}

[definitions.daily.plot]
kind = "line"
input.xy = {binding = "east", x = "day", y = "rain_mm"}

[pages]
items = [
  {name = "overview", use = "daily"},
  {name = "detail", use = "daily", binding_map = {east = "west"}},
  {use = "daily"},
]

[[pages.bookmarks]]
page = 2
title = "Return to the overview"

[output]
action = "pages"
pages = "rain.pdf"
pages_options = {device = "pdf", text = "embedded"}
layout_target = {page = "detail"}
```

`Recipe.build()` in Python and `Recipe::build_document()` in Rust
restore the collection without measuring the pages. Rust returns
`RecipeDocument::Pages`. `page` returns a `PageSnapshot`; `replace`
changes the selected occurrence while retaining its name and bookmark
destinations. A local name must be unique. An integer is a zero-based
position; the string `"1"` is a literal name.

`run --action layout` uses `output.layout_target.page` to select one
native occurrence. In this example it needs only the western station's
data. The API accepts `LayoutTarget.page("detail")` in Python or
`LayoutTarget::page("detail")` in Rust as a call-local override.
A collection layout requires an explicit target. A single figure
does not accept a page target.

### Timed collections

`frames` is a document root. Its ordered `items` use the same native figures,
frozen bindings, definitions and local names as `pages`. Every item also
requires `duration`, positive seconds written as a decimal (`"0.20s"`) or
an explicit ratio (`"1/30s"`). Parse unsigned ASCII digits directly. Decimal
seconds must still give whole nanoseconds; trailing zeros are immaterial.
Ratio components must be positive and fit `u128` / `u64`. Capture writes
decimal seconds for whole nanoseconds and a reduced ratio otherwise. The
limits on holds and sums are defined in the [rendering contract](02_RENDERING_CONTRACT.md#finite-timed-frames).

Python accepts `fractions.Fraction` seconds alongside integer seconds,
float seconds rounded to nanoseconds and `data.Duration` nanoseconds.
`duration_fraction` returns the exact `Fraction`, `duration` a float, and
`duration_ns` raises `DataError` if a whole-nanosecond conversion would round.

```toml
recipe_version = "0.7.0"

[bindings]
jan = {path = "jan.csv"}
feb = {path = "feb.csv"}

[definitions.profile.plot]
kind = "line"
size = {width = 480, height = 320}
input.xy = {binding = "jan", x = "site", y = "temperature"}

[frames]
domains = "shared"
layout = "fixed"
transition = "cut"
items = [
  {name = "first", use = "profile", duration = "0.20s"},
  {name = "second", use = "profile", binding_map = {jan = "feb"}, duration = "0.35s"},
]

[output]
action = "animation"
animation = "river.png"
animation_options = {device = "apng", loop_count = 3}
layout_target = {frame = "second"}
```

`Recipe::build_document()` returns `RecipeDocument::Frames`. Python's
`Recipe.build()` returns `lichtung_plot.animation.Frames`. Use `frame`
with a name or zero-based index. `replace` preserves the occurrence name
and, unless explicitly changed, its duration. A `ConfiguredFrame` provides
a detached editable figure. A `TimedOutput` preserves the supplied scene.

The defaults above train compatible domains together, fix the layout across
configurations and cut directly between occurrences. `domains` and `layout`
can each be set to `per_frame`. The only transition is `cut`. A frame
layout request requires an explicit `layout_target.frame` or a call-local
`LayoutTarget::frame` / `LayoutTarget.frame`. A frozen occurrence cannot
provide a new layout. Resolve the configurations needed for shared domains
or fixed layout; when both policies are `per_frame`, resolve only the
selected configuration. Mixed configured and frozen sequences require both
per-frame policies. To share domains across configurations, render those
together before inserting the frozen scenes.

`animation` writes the whole sequence and returns `RunResult::Written`
in Rust or `None` in Python. `output.animation_options` selects the device:

- `apng` (including the `.png` suffix), `gif`, `webp` and `avif` take their
  still-image options plus `loop_count`. Omit `primary` on timed AVIF.
- `mp4`, `webm`, `mkv` and `mov` accept an optional positive integer `fps`
  or a ratio string such as `"30000/1001"` (positive `u32` components).
  Capture reduces the ratio and uses an integer for a whole rate. Python
  accepts `int` or `fractions.Fraction` for this option. Native validation
  checks component ranges and device limits after structural schema checks.
  `webm` accepts VP9 `crf` and `alpha="preserve"`. `mkv` uses FFV1
  with `pixel_format="bgra8"`. `mov` accepts `profile="prores_422_hq"`
  or `"prores_4444"`; explicit alpha preservation requires the latter.
  Video files reject `loop_count`.
- `html` takes `playback="frames"` (default) or `playback="video"` with
  `video="mp4"` or `"webm"`. Here `loop_count` controls the player.
- `zip` takes a nested `image` declaration. For example,
  `animation_options = {device="zip",image={device="png",scale=1}}`
  writes each source-sized PNG and its exact duration in the manifest.
  `pages_options` accepts the same ZIP settings without timing. A page
  archive cannot carry PDF bookmarks.

### Document Execution and Publication

`Recipe.run` executes the explicitly selected `image`, `pages`, `animation` or `layout`
action (`output.action` or a call-local override). Image execution
publishes through the ordinary single-image terminal and returns the
complete frozen `Output` created by that execution. For a composition,
the receiver's native or fixed-base PNG sizing default applies when
sampling has been omitted. The image's publication region does not
replace the underlying frozen scene.

Layout execution returns the actual native base's `LayoutReport`.
It includes editing-time grid content and borrowed slots; it does not
adopt bindings, assets, or actual paint-boundary locations used only by
final composition steps. A fixed base cannot supply a new editable
native report. A chosen `output.layout` file receives indented JSON
containing the actual viewport, layout nodes, allocated cells, ink
extents, clips, ordered paint batches, and closed boundaries. The
semantic references have the corresponding Recipe structure.

The `pages` action publishes the entire collection in one operation.
It returns `None` in Python and `RunResult::Written` in Rust.
`output.pages_options` takes the same options as the corresponding
single-image encoder, for PDF, PS, TIFF, AVIF and PiCTeX, or the ZIP settings above. Each page has its
own dimensions. Only PDF accepts bookmarks.

`output.image`, `output.pages`, `output.animation` and `output.layout` specify independent destinations.
`output.image_options` specifies the device and the native publication
options; a supported suffix on the declared path selects the device
when `device` is absent. An output override does not rewrite the
document or change the declared encoder. Local declared paths keep
their base directory when the recipe is written elsewhere.
`set_output` sets the requested action's declaration while preserving
the other actions' settings. API output paths passed at execution time
are relative to the caller.

The `svg`, `svgz`, `html`, `pgf`, `pgf_bundle`, `ps`, `eps`, `emf`, `wmf`, `pdf` and `pict` single-image devices accept `graphics="mixed"` or
`graphics="vector_only"`. A positive finite `raster_dpi` selects local
mixed sampling and conflicts with `vector_only`. `preserve_text` and `emit_element_ids`
belong to SVG and SVGZ. Only SVGZ accepts `compression_level` (0–9).
GIF, JPEG, WebP, TIFF, PNG, BMP, PPM, SGI and RGBA accept at most one of `scale`, `width`, `height`
or `sizing="source"`. PNG, BMP, JPEG, WebP and TIFF also accept `dpi` as an alternative
that records physical density. PNG accepts its own compression presets.
BMP takes `bit_depth` (24 or 32). PPM takes `encoding` (`p3` or `p6`),
`transfer` (`bt709` or `srgb`) and `maxval` (1 through 65535).
GIF accepts `palette` (`"auto"`, `"exact"` or an array of opaque colors),
`dither` (`"none"` or `"floyd_steinberg"`), an optional UTF-8 `comment`
and `threshold` from 0 through 1. A threshold and a matte are mutually
exclusive.
SGI takes `compression` (`none` or `rle`). JPEG and WebP accept integer
`quality` from 0 through 100. WebP `lossless=true` conflicts with `quality`.
TIFF accepts `compression` (`none`, `deflate` or `lzw`). WebP and TIFF keep
alpha unless an opaque `matte` is supplied. Device names are `jpeg`, `webp` and `tiff`; paths with
`.jpg` or `.tif` infer the same devices as `.jpeg` or `.tiff`.

For an image or a collection of pages, `device="pictex"` selects a
LaTeX fragment in `output.image_options` or `output.pages_options`.
A `.tex` path infers `pictex`. `mode` is `"pure"` (default)
or `"color_package"`; `text` is `"document"`. The frame, padding, structural
paper and matte options apply. Raster sizing, graphics policy, sampling DPI
and PDF bookmarks are unsupported. Both data adapters forward
`PictexOptions` through `save_with`, `encode` and `write_to`.
See `02_RENDERING_CONTRACT.md` for the supported marks and physical units.

PDF accepts `text="outline"` (default) or `text="embedded"` in
`output.image_options`. The corresponding `composite` flag is `--text`.
Set `tagged=true` in PDF `image_options` or `pages_options` to write
the logical structure. The `composite` flag is `--tagged`. An authored
`alt_text` is part of the full plot or canvas declaration. It accepts
the same content forms as a title and stays separate from file metadata.
For PDF, `output.image_options.metadata` accepts optional strings `title`,
`author`, `subject` and `creator`, an array of `keywords` and an optional
`creation_time` using the existing exact timestamp record. These properties
belong to the output declaration. Layout requests do not publish them.

Region declarations use `region="tight"`, a four-field CSS rectangle,
a semantic rectangle reference, or a structured region with
`kind="full"`, `"rect"` (and `target`), or `"tight"`. Tight regions may
include `include`, `exclude`, `within` and explicit `pixel_coverage`
sampling. `pad` may be specified within a structured region or beside
it in `image_options`, but not both. A single padding number is in
CSS pixels; `pad="layout"` requests the actual accepted root padding.
All declared device and region fields receive the native structural
validation before any data is opened.

### PGF image declarations

For a single figure, `output.image_options.device` accepts `pgf` and
`pgf_bundle`. Their inferred suffixes are `.pgf` and `.zip`; the saved
device identifier for a ZIP is `pgf_bundle`. Both accept `text="outline"`
(default) or `text="document"`, `graphics`, `raster_dpi`, `region`, `pad`,
`transparent` and `matte`. Explicit local DPI requires mixed delivery.
Page collections do not accept either device.

The ndarray and Polars adapters forward `pgf`, `pgf_with_options`,
`pgf_bundle` and `pgf_bundle_with_options` to the same Rust publication
methods. `PgfOptions` selects a single picture; `.bundle()` selects a ZIP
for `save_with`, `encode` or `write_to`.

### Machine-Readable Declarations

`recipe_version = "0.7.0"` identifies the current native declaration grammar.
`specs/recipe-0.7.0.schema.json` is its JSON Schema Draft 2020-12 projection,
generated by `Recipe::schema()` (Python `Recipe.schema()`). The generator
uses the renderer's actual field tables, type codecs, family capabilities
and input modes. `just recipe-schema` regenerates the versioned file;
`just recipe-schema-check` checks that it matches the native grammar.
Density, Histogram, Violin, Raincloud, Matrix and Marginal admit optional
`density_kernel`, `density_bandwidth` and `density_adjust`. Violin also admits
`violin_side`, `violin_inner`, `violin_normalization`, `violin_profile_scope`,
`violin_grid_scope`, `violin_gap`, `violin_orientation`, `violin_series_order`,
`violin_show_means`, `violin_show_extrema`, `violin_show_medians`,
`violin_quantiles`, `position` (via `kind::Positioned`), and the `"curves"`
input mode carrying independent curve and auxiliary domain bindings. Standalone
Density also admits `density_support` (two increasing source coordinates),
`density_boundary` (`truncate` or `reflect`), `density_support_norm`
(`whole_density` or `within_support`), `density_grid_scope`,
`density_normalization` and `density_cumulative` (Boolean)
fields; defaults are omitted and `recipe_version` remains `0.7.0`.

Editors can use the local JSON Schema to validate the structure projected
from TOML. Named bindings remain an arbitrary-name map of source tables;
the short source form is selected only by its string `path`. Unknown fields,
incompatible owners, competing input modes and exclusive publication options
are distinguished explicitly. Exact TOML numeric/key types, native value
validation, reference graphs and actual source compatibility are checked by
`Recipe.read` and `check`. No schema retrieval is needed at runtime.

`Recipe::template(task)` or `Recipe::template_for(task, mode)` returns
commented TOML using the same native input-mode and role tables. Python
uses `Recipe.template(task, input_mode=...)`. A mode is required only when
the task has distinct input constructors: for example a Line has `xy`,
`wide` and `indexed` modes, while Forest has one interval input. Coefficient
estimates omit bounds; its intervals mode requires both bounds. The
template's required scientific selections are marked for completion,
and independently supplied geometry groups retain separate bindings.
`template_tasks()` and `template_modes(task)` report the actual available
tasks and modes, including standalone Theme, Canvas, fillable Canvas
layout, `faceted` (Line and Scatter sharing a named table), `faceted_style`
(the same keyed roles without inputs), other visual styles,
compositions and placements. A template is text;
reading it still uses a real local file, and checking it requires the
marked selections and adopted sources to be supplied.

### Shared Command-Line Interface

`lichtung-plot-cli` provides the executable `lichtung-plot`. The ordinary
Python wheel installs the same native command implementation through its
console entry point. Core-only consumers do not depend on the CLI or either
adapter.

| Command | Contract |
| --- | --- |
| `fonts list [--json]` | Copyable discovered family selections, one per line or the equivalent JSON string array. |
| `fonts check FAMILY... [--json]` / `fonts check --all [--json]` | Actual native family/variant/source reports in request order, or all discovered families. A valid report succeeds even for missing, partial, unavailable or undetermined families. |
| `composite BASE --overlay FILE … -o OUT` | Ordered local SVG/PNG overlays, with each geometry and fitting request belonging to its preceding overlay. |
| `run FILE [--action image\|pages\|animation\|layout] [-o PATH]` | Execute one explicit native action and optional call-local destination override. Layout without a dedicated destination writes the same indented report JSON to stdout. |
| `template TASK [--input-mode MODE] [-o FILE]` | Generate the native commented template; output defaults to stdout. |
| `check FILE` | Validate the declaration and adopted inputs, freezing sources needed for scene extraction. Publish no image or layout report. |
| `publication-report RECIPE` | Inspect complete recipe products at a specified physical width; print findings and measurements without executing output actions. |

```text
lichtung-plot publication-report RECIPE (--preset PRESET --columns N | --width-mm MM)
    [--dpi DPI | --raster-width-px PX | --no-sampling] [--transparent] [--matte '#RRGGBB'] [--json]
```

Read a TOML recipe once. `nature`, `science` and `chi` use the native column
constructors, `--width-mm` uses `custom`. Inherit the `PublicationSpec` sampling
choice unless explicitly replaced. Background flags may be combined.
See `02_RENDERING_CONTRACT.md` for the preset defaults, exact dimensions and
fixed raster rules. The CLI uses `Recipe::publication_reports` for the whole
operation. Exit 0 indicates report generation even when warnings are present.
Parameter and execution failures write diagnostics to stderr and exit 1.

Text lists the preset and dimensions, sampling request and actual grid, the
whole-page contrast upper bound or its absence, effective bitmap PPI, local
coverage and findings. Human-readable page and frame numbers start at one.
`--json` emits one object with `spec` (including `preset`, nullable `columns`
and `dpi`), the report's snake_case measurements, `findings` and `coverage`.
A collection always wraps these objects in `reports` in occurrence order.
Each has `occurrence.kind` (`page` or `frame`), zero-based `index`, nullable
`name` and, for a frame, exact rational `duration` in seconds such as `"1/30s"`.

`coverage.whole_page_sampling` is `performed` or `disabled`.
`coverage.max_pixel_contrast` is `whole_page_upper_bound`, `unknown_background`
or `not_sampled`. Findings based on that bound use `scope="whole_page"`.
Findings with a local site use `scope="local"` and include `reason`,
`affected` and `checked` occurrence counts, and a `site` with an item index,
CSS-pixel position, optional owner, panel display string, role, layer
(`"primary"` or a zero-based added slot), and placement index. A local site
may represent static geometry rather than a pixel sample.

Under `coverage.local_checks`, the `text_contrast`, `mark_contrast` and
`mark_visibility` objects expose the native `measured`, `partial`, `unknown`,
`disabled`, `invisible`, `attempted_sites`, `measured_sites` and `weak_sites`
counts. `--no-sampling` retains static visibility findings and marks
unmeasured appearance candidates as `disabled`. The `color_scale`,
`color_separation` and `guide_match` objects use the same coverage fields for
static scope checks even without sampling; their pixel site counts stay zero.
These findings use `scope="static"`, optional `measured`/`unit` (such as
`"oklab"`), `reason`, `affected`, `checked`, and optionally `scale_scope`
(panel, actual layer, channel, nearest placement, and page-local figure
owner). Per-row `source_values` remain `not_performed`. No
local pass can be inferred from the page bound or the absence of findings.

Composition accepts exactly one `--at X Y` or
`--box LEFT TOP WIDTH HEIGHT` per overlay. Point placement admits its own
`--anchor`, `--overlay-width` and `--overlay-height`; box placement admits
`--fit` and `--position`. `--image-rendering` selects the actual sampling
request for an image. Coordinates are CSS pixels relative to the original
base. `--expand-canvas` enlarges the completed viewport for actual visible
ink. The destination suffix selects SVG, SVGZ, PGF, PGF bundles, PDF, PiCTeX, PICT, PNG, GIF, JPEG, WebP, TIFF, BMP, PPM, SGI or RGBA.
For `.tex`, `--pictex-mode pure|color_package` and `--text document`
select PiCTeX options. The flat-file `composite` command imports its base
and overlays as images. A visible image fails with a page and item error;
use a native drawing through a Recipe for PiCTeX.
For PGF, `composite` selects a single picture with `.pgf` and a resource
bundle with `.zip`. Use `--text outline` or `--text document`. A visible
external image that needs a separate resource requires `.zip`, for example
`composite base.svg --overlay mark.png --at 8 12 --raster-dpi 192 -o paper.zip`.
SVG and SVGZ accept `--preserve-text` and `--emit-element-ids`.
SVGZ also accepts `--compression-level`. Vector devices other than PiCTeX accept `--graphics` and
`--raster-dpi`. Use `--matte "#RRGGBB"` to supply an opaque background,
for example when expanding a canvas for PPM. For raster output, a flat composite uses source dimensions
unless given one of `--scale`, `--output-width`, `--output-height` or
(PNG, BMP, JPEG, WebP, TIFF, AVIF, JP2 and PSD) `--dpi`. Use `--quality` for JPEG or
lossy WebP, `--lossless` for WebP and `--tiff-compression` for TIFF.
Other device-specific options are `--png-compression`,
`--bmp-bit-depth`, `--ppm-encoding`, `--ppm-transfer`, `--ppm-maxval` and
`--sgi-compression`. Their values follow the Recipe declarations above.
Incompatible or unowned options fail explicitly.

All commands report actual failures to stderr with a nonzero exit status.
Recipe input I/O failures retain the actual local path, consuming declaration
context and original OS error; Python preserves its OSError classification,
errno and filename. Image publication uses the common atomic native terminal.

## Bar Label Bindings

`lichtung-plot-ndarray`, `lichtung-plot-polars`, and Python expose
`bar_labels`, `get_bar_labels`, `clear_bar_labels`, and `bar_label_format`
across `Bar`, `HorizontalBar`, `StackedBar`, and `StackedHorizontalBar`.
Each frontend accepts both native `BarLabels` configurations and local bindings
(arrays, `Series`/`Column` values, bound column selectors, `TextValues`,
`NumericValues`, and keyed `CellValues`) for authored text (`DataRole::Text`)
and per-entity CSS pixel padding (`DataRole::Padding`).

Text and padding bindings align to the prepared bar entity domain (by entity
slot or `(facet..., position[, series])` raw keys), never requiring the
pre-aggregation observation count on sample or stacked bars. Picked
`DataLabel` marks retain original observation or aggregate member provenance
alongside bound `DataRole::Text` and `DataRole::Padding` slots.

## Horizon observations

`Plot::horizon(x, value)`, adapter `Horizon::new` / `Horizon::from_data` and
Python `horizon` share the original predictor, numeric response and optional
group. Preserve original column and row identities through grouping and
composition. The full `horizon` recipe uses `input.observations` for `x`,
`value` and optional `group`. Derive row panels from that group on each bind.
Keep `baseline`, `interpolate`, `bands`, optional `band_width` and its unit,
`negative` and `saturate` on the plot. Recompute automatic width on rebind.

`stat_result()` returns all complete observations in source order;
a panel selection and individual rendered results restrict rows while
retaining full-source training. `HorizonResult` exposes the original x axis,
width, units, source relations and observations with group, source slot,
row identity, value, baseline, signed deviation, layer thicknesses and
saturation status. Missing responses or baselines have no contribution.

## Single indicators

`Plot::indicator(v)` owns a rank-zero `Value`. An explicitly supplied
`Reference` has its own original domain. `delta_kind(kind)` with no reference
compares the current value to itself. The effective reference is available
in the result; its source, members and reduction are absent.
`Plot::indicator_delta(d, kind)` owns only `DeltaValue`. Scalar payloads are
`NumericScalar` or `IntegerScalar`, shape `[]`; direct scalars have no row IDs.
A length-one vector still requires a reduction.

For columns, retain the original vector, validity and selection. Use
`last_valid` for the last non-null input in observation order, or an explicit
summary over all non-null observations. Reject nonfinite observations and
empty samples. Preserve the contributing original slots and any assigned
row IDs. Two columns must align. Python uses `reduction` and
`reference_reduction`; a number selects the type-7 quantile probability,
and `value_type="integer"` or `reference_type="integer"` requests exact
integer binding. A supplied delta is scalar only.

Full recipes use `input.value`, `input.delta`, `input.records` (value column)
or `input.reference_records` (scalar value and reference column).
Preserve the actual selectors, scalar declarations, reductions, delta mode,
unit declarations and numeric formats. Rebinding prepares the new inputs
and verifies measurement compatibility again. Process-local callbacks
follow the common recipe restrictions.

### Waffle

Pair ordered unique Category keys with exact Count integers or finite Mass
in one additive unit or without units. Require nonempty, complete, equal-length
inputs and nonnegative values. Retain zero allocations and original source
members. Cells never expand the observation domain.

Supply at least one positive dimension. Infer a missing dimension by ceiling
division of occupied cells, with minimum one. Reject insufficient capacity,
overflow and grids exceeding 1,000,000 cells. Exact counts occupy their
original number of cells, including an empty grid for total zero (missing
shares). They accept neither rounding nor a declared amount per block.

Mass requires positive total. Without a declared amount, require both dimensions
and allocate full capacity K by largest remainder using quotas K times each
original share. With finite positive `unit_value`, divide each mass by that
amount. Largest remainder then targets the sum of quotas rounded to nearest
with ties to even. In either case take floors and award remaining cells in
descending exact fractional order, breaking ties by input order. With a
declared amount, nearest (ties to even), floor and ceil can instead round
each category independently. Compute using exact ratios of supplied binary64
values, including when the sum exceeds binary64 range.

WaffleResult retains keys, counts or mass, unit, totals, proportions, quotas,
integer blocks, errors (blocks minus quota), effective block value,
dimensions, capacity, occupancy and placements. A total mass or fixed-grid
block value outside positive finite binary64 range may be absent. Original
shares always use the source total. Recipes bind input.counts (category,
count) or input.mass (category, mass) and retain grid policies and the
declared amount's unit. Convert that amount on compatible measured rebind
and recompute allocations. Reject incompatible dimensions.
