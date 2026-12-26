# Rendering Contract

Canvas::panel_span owns one positive checked rectangular footprint with its sole
anchor at the top-left coordinate. Placement rejects empty/overflowing/out-of-grid
footprints and, for strict insertion, any occupied-owner overlap in either order.
Explicit set_panel/set_panel_span replace whole intersecting owners. Covered slots
are occupied, not repeated payloads. The parent supplies the entire rectangle,
including intervening track gaps; standalone child requests do not override it.
Natural, exact-width/content-height and exact-pair roots share this allocation path.
Shared range members must name configured Plot anchors. FirstColumnPerRow requires
equal vertical owner intervals across each complete row band and equal full category
orders/selection policies. Structural interval mismatch and row titles cutting through
a footprint fail before fonts. External headers retain declared track boundaries.
Guide/font/scientific preparation and final capture retain one contribution per
real owner, without duplicated source occurrences or partial publication.

## Scientific Inputs And Validation

Authored Plot configuration uses a by-value description with one shared payload.
Cloning shares that payload; payload setters use copy-on-write and leave sibling
configurations unchanged. Const-capable inline setters remain const. Forest's
literal reference belongs to its native input; Matrix names come directly from
the ordered native variables rather than a second name inventory.

Plot consumes owned immutable native values. Semantic constructors return exact
`Plot<kind::Family>` values; sealed capabilities reject categorically unsupported
configuration at compile time. Data-dependent checks validate aligned lengths,
finite values, categorical identities, source provenance, bounds, facets, actual
axis kinds and representable geometry before backend begin. Standalone and Canvas
children use the same canonical validator in `crates/lichtung-plot/src/orchestrator/validation.rs`;
composition adds restrictions and never weakens Plot invariants.

Constructor-owned channels have one owner. Trajectory, Interaction and
stacked-series groups, LinePath's optional group, Heatmap cell values and
Beeswarm's chosen color source cannot be replaced by a later setter.
Explicit `Plot::erase` retains common/output
operations without regaining exact-family configuration. Canvas accepts exact
children and erases only at storage.

### Categories, Groups And Provenance

First-observed categorical order is deterministic by default. Explicit order
names every rendered category exactly once. Value-derived order is valid only
when the family prepares one unambiguous scalar rendered value per category.
Physical input row order does not substitute for category order.

A plot owns one effective diagnostic provenance map for all plot-aligned
values, facets, composed views and raw-observation overlays. An explicit
`Plot::source_rows` takes precedence over inherited IDs. Original slot indices remain distinct
from arbitrary SourceRows IDs through filtering, sorting, status handling and
scientific preparation.

`crates/lichtung-plot/src/data/panel.rs` owns the native `PanelInputs`
alignment and immutable `PanelData` subprojection. A declaration binds only
named columns or explicit original plot roles admitted by the shared role and
type table (positional, grouping and observation channels). A string is always
an alias: `"x"` does not select `DataRole::X`. Aliases do not replace original
field keys, source selectors or category dictionaries. `IntegerValues` fields
retain exact integers and do not implicitly bind diagnostic IDs. Only a
supplied `SourceRows` map denotes unique record identities.

For date, instant or elapsed-duration axes, pass
`s.values(DataRole::X)?.axis()?` (Python `s.values(DataRole.X).axis()`)
or its Y counterpart to the native plot constructor. The projection retains
exact days or nanoseconds, timezone, offset and fold, declared elapsed unit
and missing slots. The numeric shortcuts `s.x()?` and `s.y()?` (Python
`s.x` and `s.y`) reject temporal roles.

`project(path, slots)` checks distinct in-range logical positions and retains
their supplied order. Lookups report the actual `PanelPath`. Projected
columns and `DataValue` snapshots own their immutable storage. Subsequent
selection composes both the column's source relation (including repeated,
cycled or previously gathered slots) and the aligned observation slots.
These are separate coordinates: the same source member may supply several
observations. Repeating an observation in a vector selection cannot carry a
unique row map. A new projection of columns sharing a known domain and slot
order retains that alignment; equality of measurements or IDs is no proof
of common origin.

Plot construction and replacement of observation roles use the same alignment
check. All participating inputs, including sampling units, must carry the same
known projection and order to inherit IDs and original slots. A new vector
or independently aligned input breaks this common relation. Replacing it
with an aligned column restores the relation. An independent added layer
does not participate. `data(role)` exposes the bound domain's IDs and the
field's actual source members. Dense local positions index the projected
buffers; public row selections, mark capture and picks address the original
observation slots or exact record IDs. Never use an ID as an array index.

Bars, HorizontalBars, Boxplots, sampled Violins and sampled Rainclouds optionally
use `Plot::series` for positioning, color, guide identity and supported significance
targets. Stacked bars require series atomically. Supplied Raincloud geometry
shares its marker but rejects sample-only series during preflight.

Density, ordinary Line, Interaction, Marginal, Matrix and Hue LinePath keep group
and hue independent. Each observed `(group,hue)` pair owns one collective mark;
hue without group partitions by hue. Do not create unobserved Cartesian pairs.
Ordering is first-observed group, then first-observed hue within group. Density,
Marginal and Matrix reject a pair unable to produce its required geometry.

Equal group/hue field names require identical aligned raw values and collapse
to one semantic dimension. Same name with different values rejects. Distinct
fields stay distinct even if display values/aliases or paints are equal.

Discrete `group` and `hue` roles accept exact strings (continuing on the plain
`CategoryValues` path) as well as exact raw keys (`RawKeyValues` for arbitrary-
precision integers without `f64` conversion, finite floats, and Booleans).
Measured values carrying a physical unit, unavailable identities and non-finite
floats are rejected, including inside tuple and interval keys. Null slots
remain missing at binding. Distinct
raw keys never merge by formatted display text, and readback reports
`DataValueType::Category` for strings and `DataValueType::RawKeys` (with unit
`None`) for non-string keys through `data(role)`, picking (`GroupKey` /
`MemberKey`), statistical layers (`Stat::rank` retains `Hue` without subdividing
the ranking population), and full recipe round-trips. The same key rules apply
to the input group of Trajectory, row-based LinePath and Interaction, including
when a replacement binding changes the primitive key type. Ordinary text-category
roles keep rejecting numeric and Boolean inputs.

Interaction cells are unique by `(condition,group,hue)`. Explicit InteractionStyle
maps raw group to point shape/connector pattern, applying to every hue-specific
trace of that group. Selectors are nonempty already-trimmed control-free raw
identities; preserve interior spaces/Unicode bytes. Reject unknown, duplicate or
incomplete configured group mappings before fonts. Color maps key hue when
present, otherwise the actual color-owning group. Plain unstyled grouping
partitions geometry without creating a guide identity.

InteractionStyle consumes `point_shape(value)` / `line_pattern(value)` edits and
retains `get_point_shape()` / `get_line_pattern()` readers. Its read-only raw
selector keeps `group()`. Point shapes use the shared built-in circle, square,
diamond, upward-triangle and downward-triangle declarations or an explicit
custom path. Each edit validates the complete style.

### Summaries And Closed Sources

Ordinary bars consume one BarInput: explicit cell counts (`BarInput::counts()`,
optionally `.weights(values)`), raw samples, one estimate per cell, estimates
with enclosing error bars, or estimates with independent supplied intervals.
`BarInput::counts()` counts actual observations per category (and optional
series/facet cell) without fabricating synthetic sample values; `DataRole::Category`
and optional `DataRole::Series` are the only bound roles unless `.weights(values)`
is supplied, which adds `DataRole::Weights` and sums non-negative finite
additive weights in their declared physical unit while preserving exact row
counts (`SummaryField::N`) and contributing row provenance. Sample-only policies
(`statistic`, `error_bar`, sampling units, frequency weights) are rejected on
count inputs. Recipe `input.counts` stores `category` and optional `weights`.
`BarInput::estimates_with_error_bars` keeps the Bounds containment rule.
`BarInput::estimates_with_intervals(value, lower, upper)` requires one aligned
finite triplet per cell and `lower <= upper` in a common physical unit. A
percentile interval can exclude the mean. Both endpoints are positions and
inherit the estimate unit unless individually declared. Automatic ranges include
the baseline, estimate and both endpoints. Recipe `input.estimates_with_intervals`
requires `category`, `value`, `lower` and `upper`; `input.estimates` with endpoints
continues to require containment. Supplied results retain their members and
actual endpoints without estimating a level, sample count or new interval.
`BarInput::heights(values)` draws signed increments from the resolved baseline
to `baseline + height`; relative error offsets anchor at that actual end while
absolute Bounds do not add the baseline. `BarInput::spans(start, end)` draws
directed absolute endpoints and accepts no baseline. Both preserve exact temporal
endpoints on temporal value axes; heights require exact durations and a matching
explicit temporal baseline. `MarkWidth`, `Baseline`, `BarAlign` and the gap
branch of `BarSpacing` resolve once into shared category/series slot geometry.

Ordinary Bar and HorizontalBar accept identity or one dodge on the category
axis (x and y respectively). The default groups bound series side by side.
Explicit identity co-locates their anchors. Dodge selects the bound Series by
role or source field and preserves absent slots in the declaration's series
order; compact dodge closes absent slots at each anchor. An explicit dodge
span is the full group extent in slots, source units, elapsed time or CSS px.
Each occupied subslot has equal width in that space. A supplied body width
and its padding must fit; report the offending key, width, gap and span if
they do not. An automatic width uses the subslot less the declared padding.
When both widths and gaps are physical quantities, place the group in source
space before converting edges on nonlinear axes. When a source difference is
combined with pixel or slot spacing, center the complete group on the displayed
category position. Apply each difference at its actual edge; fixed screen dodge
moves the anchor before a source width is projected. Full recipes preserve the
declaration; style application keeps the receiver's placement.

For vertical and horizontal bars, an open break removes the corresponding
strip after slot placement. Retain all visible pieces of the body and
uncertainty arm under their original entity. A cut through the body adds
no outline; a cut through an arm adds no cap. Only retained original
interval endpoints carry caps. Suppress supplemental point centers in
removed strips. Split a zero reference at category breaks and omit it if
zero itself is removed. A fixed pixel breadth uses the scale of the retained
pieces, excluding the space reserved for visual gaps.
Breaks leave aggregate values, members and source rows unchanged.

Without a fixed span, a complete group with explicit widths and gaps uses the
sum of body widths and the adjoining half-gaps, centered on the original
category anchor. Comfort/compact spacing and gap-only automatic width retain
their assigned subslots. Marks, uncertainty arms/caps, attached significance,
pairwise series brackets, supplemental points, picking and recipe readback consume
the same prepared centers and starts/ends. Data width, gap and baseline units
convert in their role (deltas with difference conversions, points with point
conversions); slot/px widths stay relative or post-projection. Numeric native
positions require exact binary64 representability; ordinal key axes retain their
exact original key identities rather than collapsing them through numeric
conversion. Bar-matrix axes retain original keys and types (including exact
integers, temporal values and explicit raw keys) across source binding,
rebinding, recipes, results, legend, positioning, adapters and picking. Each
matrix axis requires unique original keys by raw-key equality; duplicate keys
reject with the axis and key named. Both matrix modes accept one optional
pair of `[category, series]` matrices: absolute `lower`/`upper` enclosing
the actual end, or nonnegative `error_minus`/`error_plus` distances from it.
For height `h` and baseline `b` the end is `b+h`; for estimate `e` it is `e`.
A matrix baseline uses the same shape. Bounds are positions, offsets are
differences. Each supplied matrix uses one source unit. Retain original
units, ordered keys and cell addresses under `Height` or `Estimate`,
`Lower`/`Upper` or `ErrorArms`. Recipes rebind each array independently and
recheck both axes; no flattening, transposition or broadcasting is implicit.

Long-form height/span records may repeat original anchors. A point or label
targeting one cell requires a unique measured center. Repeated rows with
the same center share that anchor; distinct centers make the cell target
ambiguous. A whole-mark width edit sets the full width in
category-axis slots before alignment and anchor resolution. Bound width, gap
and baseline payloads are exposed under their
roles; scalar/getter-only configuration remains declaration readback. Recipe
modes `heights`, `spans`, `heights_matrix` and `estimates_matrix` and the
`bar_width`, `baseline`, `bar_align`, `bar_spacing` fields preserve
declarations.

Built-in summaries reduce each sample cell in observation space:
`Summary::{Mean,Median,Quantile(q),Sum}`, default Mean, with type-7 quantiles
for `0<=q<=1`. The typed policy is stored only in samples; `BarSamples` and
the vertical/horizontal `Plot` accept `.statistic(summary)`, the latter
rejecting supplied estimates and intervals, while `get_statistic()` reads the
configuration without running a reduction. The default error bar is
deterministic two-sided 95% percentile bootstrap with 1,000 resamples and seed
zero; both ordinary and sampling-unit bootstrap paths recompute the selected
statistic on every resample. Sampling units select multilevel resampling within
category/group/facet cells. The deterministic cell stream uses original complete
facet field and level keys, category keys and series keys. Sampling-unit
grouping and ordering also use the original keys. Display aliases, private
renderer projections and independent captures of the same portable key do not
change the scientific resampling. `StandardDeviation` remains observation
spread, `PercentileInterval` remains the original observation distribution, and
`StandardError` and Student-t intervals require the mean statistic (rejecting
other statistics even for singleton cells). With built-in intervals a singleton cell otherwise renders
its selected statistic without error bar. `Sum` reuses stacked-bar additive unit
validation, rejecting temperature points and logarithmic levels. Stacked bars
retain separate supplied sum semantics. Picks of a stacked segment or sample
bar refer to the source members of that cell, including original row IDs when
available. The aggregate has no individual observation position.
For `StackedBar` and `StackedHorizontalBar`, sum the additive contributions
of each observed (category, series) cell in its panel before applying
`normalization`. The default `none` keeps those sums. `total` divides by
the category total and requires nonnegative cell sums and a positive total.
`sign` divides positive sums by their total and negative sums by the sum of
their magnitudes. Zero contributions stay zero. Missing cells do not create
segments or members. Neither axis direction nor clipping changes a divisor.

Form signed prefixes and individual thicknesses before rounding. In
particular a small contribution remains in `SummaryField::Estimate` even
when two displayed endpoints round to the same value. The original column
and its unit remain available as `DataRole::Value`. Normalized estimates and
segment labels use the dimensionless share axis (optionally displayed as
percent); the common baseline translates endpoints only. Full recipes
preserve the rule and recompute the sums on rebinding. Style transfer keeps
the receiver's rule. `alignment` and `stack_baseline` are Stackplot options.

Recipe `input.samples` optionally stores
`statistic` as `"mean"`, `"median"`, `"sum"`, or `{quantile=...}` (omitted
defaults to mean).

- Bind weights in the original sample domain. In each observed cell, compute
  weighted sum as Σwv and mean as Σwv/Σw. Weighted quantiles use the first
  positive-mass value whose cumulative mass reaches the requested fraction
  of the total. The zero quantile selects the minimum positive-mass value.
  Unweighted quantiles retain type 7. A denominator must be positive.
  `SummaryField::N` counts source rows, including zero weights;
  `SummaryField::WeightSum` reports total mass or the exact integer frequency.
  Original members and callback rows include zero weights.
- Frequency SD and mean SE use the repeated sample and an exact count.
  Case weights have no inferred degrees of freedom. Resample positive cases
  with their masses, or sample individual occurrences with frequency one,
  retaining original slots, IDs and sampling units. When units are supplied,
  draw units first and sample within each drawn unit. A single active unit
  yields no bootstrap interval. Check the weighted population size against
  1,000,000 occurrences and the population times resamples against 100,000,000
  before expanding it. The same caps apply to each actual draw and the
  cumulative drawn length when sampling unequal units. Student-t intervals
  use exact frequency minus one for the degrees of freedom. At 8,192 or
  more degrees of freedom use the Cornish–Fisher expansion through the
  fourth power of the reciprocal degrees of freedom.
  Custom centers receive original values and aligned
  weights; the author decides how to combine them.

`Summary::function` receives each observed cell in source order and must return
one finite estimate. `ErrorBar::function` receives that cell and its estimate,
including for singletons. It returns finite ordered absolute endpoints, which
may coincide or lie to one side of the center, or `None` for an absent interval.
Sample views carry the original category and optional series key, original
facet keys through `SampleView::dimension` (row facets as `FacetRow`, column
and wrapped facets as `FacetColumn`), input unit, slots and any explicit row IDs
and sampling-unit keys. During bootstrap all columns follow the same draw,
including repeated slots and unequal group lengths.
The center callback has no estimate yet. View access ends with the callback.
Copying a plot preserves the functions; `statistic` and `error_bar` replace
their respective declarations independently. Both policies are readable
without evaluation. Process-local functions cannot be saved to a recipe;
report the corresponding `input.samples.statistic` or `input.samples.error_bar`
path before writing the destination.

Bounds represents enclosing error bars and drawable bounds; it carries no inferred
classification, level, scale or statistical provenance. PointInterval and
Interaction require bounds atomically, Interaction also its graphical group.
Forest requires bounds and scientific reference. CoefficientInput selects
estimates or estimates_with_intervals. Validate aligned finite drawable endpoints
and `lower<=estimate<=upper`; unavailable rows retain explicit status semantics.
Ordinary Line alone accepts optional band geometry via `Plot::band`.

PointInterval, Errorbar, Forest, Coefficient with bounds, Interaction and ordinary Bar
and HorizontalBar accept an `elements::IntervalSelection`. `Errorbar` also
accepts independent per-axis overrides via `interval_selection_on` /
`interval_selection_mask_on` (`AxisRef::X` or `AxisRef::Y`). Validate the entire
scientific input and compute every estimate and interval before selecting arms.
Preserve every center, connector, reference, status, result field and member.
Exclude omitted arms and caps from ink, picking, clearance and alpha guides.
The default `IntervalDomain::Full` retains all finite bounds in automatic
position training. `Drawn` trains on selected arms and the remaining visible
marks. Explicit windows apply after selection. Clipping does not create caps.

Observation indices, positive strides and half-open slices count original
logical slots before display sorting, faceting or clipping. A Boolean mask is
aligned to observations, true for selected rows, with no nulls. Source IDs
refer to an explicit `SourceRows` binding. Sample bars count observed result
cells in first-occurrence order over original facet dimensions, category and
optional series. They accept complete `GroupKey` cells, and reject observation
masks and IDs. `by_series()` counts slots separately per series. `center`
and `intersects` compare closed numeric ranges on the estimate axis in the
input unit before nonlinear axis transforms. A supplied independent bar
interval can intersect such a range while its center lies outside.

HistogramInput and RaincloudInput select samples or supplied geometry
at construction. Supplied geometry is self-contained and rejects sample-only
facets/source-row channels at preflight. Supplied KDE over sample-owned Histogram
bins/rugs remains an explicitly selected composite, not a second whole input.
HistogramGeometry::bins owns contiguous finite lower/upper edges, nonnegative
finite supplied heights and their declared HistogramStat. Its optional KDE
and rug components are independently aligned and never inferred or normalized.
A supplied density curve requires density heights; sample normalization cannot
redefine a supplied statistic. Absent components produce no marks. A geometry
returned by a histogram result with an active kde_overlay is display readback,
not a raw density input: its KDE column is the scaled or derived overlay curve,
and supplying that geometry directly is rejected instead of treating the curve
as raw density or scaling it twice. Rebuild a fresh geometry from the bin
columns and HistogramResult::kde_raw to reapply an overlay. The inferred
scientific value dimension uses the original rug x name or "value"; the height
dimension uses the original bin height name or the statistic name. Explicit
scientific dimensions and display-title overrides are independent.
The sample and supplied KDE/rug paths apply the same geometry admission.
Nominal sampled grids retain distinct representable coordinates and their
exact endpoints. A sampled rug with zero representable height has no segments.
Raincloud aligns summary, density and points in three independent domains.
Summary order determines group order; child membership uses the original
position and hue keys, retaining within-group input order and original point
rows for observation alpha. On a native axis reserve one offset per hue in
summary first-seen order at every position, including positions with missing
series. The density, quartile box and strip share that offset. Nullable columns preserve validity, but supplied geometry
requires present finite values. Private prepared marks/groups are operation
results; the supplied geometry getters retain original native columns.
For a mapped constructor, validate the supplied geometry against each
panel's actual bins or summary. A density or point group absent from that
summary is still an error; do not filter or recompute component data.
Sampled violin/raincloud retain the nominal 64-node shared support and closing
seams when the nominal nodes leave at least four intervals per fitted
bandwidth. Otherwise add nodes near the samples for the fitted bandwidths on
the same common support, skipping a gap only when the kernel values at both
endpoints round to zero. At a narrow representable support, repeated rounded
coordinates are omitted and exact endpoints retained. The generated nodes and
their zero-valued gap endpoints use the actual fitted observations, positive
mass and retained bandwidths; no artificial positive density or divisor is
introduced.
The resulting raincloud geometry obeys the same group/member admission as
supplied geometry. Unrepresentable Tukey fences fail scientific preparation.
Scientific zero, missing, finite-filtering and availability policies belong to
each closed family input; appearance cannot substitute another source policy.

### Paths, Layers And Specialized Inputs

Scatter (`Plot::scatter(x, y)`) accepts numeric, exact temporal, or categorical /
exact `RawKeyValues` coordinates independently on `x` and `y` (including two
categorical axes). Ordinary Line (`Plot::line(x, y)`) accepts numeric, exact
temporal, or categorical / exact `RawKeyValues` `x` with numeric or exact
temporal `y`. Categorical coordinates on Scatter and Line preserve exact `RawKey`
identities and first-observed axis order without sorting lexicographically,
coercing large integers through `f64`, or merging distinct keys with identical
display text. Distinct keys that resolve to one tick label require an explicit
alias; storage suffixes are not axis labels. Overlays union shared categorical
axes by `RawKey`, and nonlinear
numeric `AxisScale` values are rejected on categorical axes with `Error::Data`.
Ordinary Line sorts each series by x (exact temporal order for dates and
instants, or the real discrete axis order for categorical x) and rejects
repeated x within a series. Step (`Plot::step(x, y)`)
reuses the same sorted-series, grouping, hue, break, picking and line-element
rendering path as Line, with `StepWhere::{Pre, Post, Mid}` (default `Post`,
mapped to `ConnectionTemplate::vh`, `hv`, and `mid`), `show_markers` defaulting
to `false`, and without arbitrary `connection(...)` overrides. Step accepts
numeric, exact temporal (including odd nanosecond spacing via exact `i128`
deltas), and categorical x; `StepWhere::Mid` requires an interpolable x axis
and is rejected with `Error::Data` on categorical x.

Line, Trajectory and LinePath accept `plots::GapPolicy`. `FamilyDefault`
preserves their strict coordinate validation. With `Break`, a null or NaN
response separates runs within its actual group and panel. With `Connect`,
the retained observations on either side become adjacent. Neither policy
accepts infinity. Line and Trajectory require an x even on a missing-response
row: sort by the original predictor or condition and check uniqueness before
applying the policy. LinePath uses source order, so a missing x can also
separate runs. A group must retain at least one point for Line and two for
Trajectory or LinePath, even if they fall in different runs.

Keep all source slots and validity on readback. A skipped observation
contributes no marker, interval, interpolation endpoint or picked segment.
Compute template extents, strokes, bands and text carriers within continuous
runs. A single retained observation can own a marker without owning a
segment. All runs in a group share its route and connector pick owner;
segment keys refer to the two real endpoints. An open axis break continues
to cut the visible path under either policy.

When a numeric Line, Step, Trajectory, LinePath, or connected `Element::line` layer
undergoes unit conversion on either logical axis (including transposed axes),
sorting, duplicate checking, and explicit connection template interpolation or
extrapolation evaluate in the authored source unit before converting to display
units, so decreasing or nonlinear unit conversions (such as wavelength to
frequency) preserve original-data order, `Pre`/`vh` vs `Post`/`hv` semantics,
exact source midpoints, and extrapolated automatic domains; undeclared-template
Line and LinePath continue to connect projected display vertices directly.

Data-backed `LinePath` accepts `.normal_band(error, metric)` and optional
`.normals(N)?` (`[n, 2]`), with `DataRole::NormalError` and `DataRole::Normals`
exposing the authored inputs and `ElementRole::Band` exposing the resulting band
segments. Tangents (one-sided at run endpoints, central at interior points) and
unit normals are evaluated in the declared `NormalMetric` (`Isotropic` or
positive finite `Scaled { x, y }`) in original source coordinates before any
display-unit conversion, axis reversal, or nonlinear scale projection. Under
`NormalMetric::Isotropic`, measured axes must have commensurable linear
difference units (rejecting absolute temperature points as error units and
requiring explicit error units when X and Y use different units). Supplied
normals are normalized in the declared metric without computing tangents,
permitting coincident vertices. Both the path and its band use the same
retained observations. Missing coordinates or distances split runs under
`GapPolicy::Break`; `Connect` joins the retained neighbors. A skipped coordinate
does not exempt a supplied distance or normal from validation. In particular,
non-finite or negative errors, zero/non-finite tangents or normals,
incommensurable units, shape mismatches, and precision loss (underflow,
overflow, or ULP collapse) are rejected with the offending slot and metric.
Check nonzero offsets against the center in both source and display units.
The default edges join projected endpoints directly. Explicit templates use
the same source interpolation, extrapolation and projection as the path.
The `Normals` domain is rectangular: a segment contributes both cells of each
endpoint in path order, preserving selected fields or original array indices.
Band polygons expand both axes' automatic domains and are clipped against
viewport limits and dual-axis breaks without emitting spurious boundary edges.

Stairs (`Plot::stairs(edges, values)`
and `Plot::stairs_indexed(values)`) renders `n` supplied constant-height intervals
over `n + 1` strictly monotonic numeric or exact temporal edges (preserving odd
nanosecond distinctions on `i128` clocks) without fabricating samples, statistics,
or corner points. Stairs defaults to an open contour (`ElementRole::Line`) with no
lower edge. An optional shared `Baseline` (`Baseline::constant` or `Baseline::values`
of length `n`) shares the value axis's unit and target conversion; mismatched baseline
lengths report the required `n` interval count. Filling (`fill(true)`) emits
`ElementRole::Area` and requires either a baseline or explicit `close_chord(true)`.
The closing chord is cut at open axis breaks; each retained face belongs to its original interval.
`coordinates::Orientation::Horizontal` swaps display axes only without altering `DataRole::{Edges, Value, Baseline}`.

SummaryLine accepts
repeated observations at each `(group, hue, x)` cell (with numeric, exact
temporal, or categorical/key `x` and numeric `value`) and reuses
`Stat::summary` directly for reduction, grouping, optional case or exact
frequency weights, independent sampling units, sample callbacks, and
`StatResult` readback without altering ordinary Line's unique-x or gap
contract. SummaryLine defaults to `Summary::Mean` with `DisplayInterval::None`;
single-level intervals (`SD`, `SE`, `Percentile`, `Bootstrap`, `Function`)
split bands across cells without bounds (such as singletons) while keeping the
center line continuous. Multi-level intervals (`DisplayInterval::Levels`) emit
one `IntervalField` domain alongside the single center domain, draw wider
probability levels underneath narrower levels, preserve non-nested HDI bounds
without clamping, and address individual level bands by `MemberKey::level`
(qualified with the actual `GroupKey` when grouped).

`IntervalBands` (`DataRole::Intervals`, `DataValueType::IntervalBands`) stores unique
ordered probability fractions `[k]` in `(0, 1]` and two nullable `[k, n]` matrices in the
same optional physical unit. Fractions may be bare or measured in unit `1`. At each
level and observation, both endpoints must be finite with `lower <= upper`, or both
must be absent. A missing interval leaves its center intact. Levels paint in descending
probability order. Endpoints may be non-nested and may exclude their center.

`Plot<kind::Line>::band_levels` requires a line without a single band. The existing
`band(Bounds)` setter replaces the band with single bounds. The line uses its normal
sort and gap policy before splitting each level at missing intervals. A run needs at
least two points. Axis breaks clip each retained face in data space. All visible
pieces of a level in one group share the same `MemberKey::level` and source members.
`Plot::point_interval_levels` (Python `point_interval(..., intervals=...)`) emits one
center `SummaryField` domain and one `IntervalField` domain of present pairs. It draws
one center per estimate and varies stroke weight by level. `interval_selection`
controls arms and the requested display range while preserving both domains. Neither
clipping nor axis breaks create endpoint caps.

Recipes preserve `matrix`, `wide` or keyed `long` declarations. Rebinding a long
table joins the new observations on their original typed keys and level. Duplicate
or unknown keys, conflicting units, and partially missing bounds are errors.

Trajectory requires
graphical group, sorts within it and always draws observation markers; its x
conditions may be numeric or categorical. LinePath takes quantitative x/y, optionally
an explicit group, and preserves source order/repeated x. With neither a group
nor a hue-styled partition it has one path, no synthesized group or group legend.
It alone accepts LinePathStyle. Ordinary Line and LinePath marker visibility
uses `show_markers`, not Trajectory's.
Trajectory/Neutral LinePath groups own connectivity while hue may vary by row;
their hue keys explain points, not neutral connectors. Hiding Neutral LinePath
markers suppresses that inert hue contribution.

Each primary or installed scientific line layer and its Line leaf expose
the observed connection keys in first source occurrence order.
For Line and Hue LinePath use
`ElementInfo::group_dimensions()` order: Hue, then Group, omitting absent
roles. An aligned common field counts once as Group. Neutral LinePath
uses only the actual path group, if present. A required constructor group
takes precedence over optional bindings. Use `GroupKey::single` for one
original key (including a tuple-valued field), `GroupKey::tuple` for
multiple dimensions. Carry that key on the prepared route, its strokes,
band and marker membership for editing, picking and frozen extraction.
Neither color nor presentation order identifies a route.

**Path colors and primary marker selection.** Observation Line and LinePath
accept one `line_color` declaration. `ColorChannel::vertices` uses all original
observation slots, including gaps. A vertex owns half of each incident projected
connector, measured along the fitted stroke after open breaks are removed and
before the panel clip. `ColorChannel::segments` uses one value per real ordered
pair in ascending original start-slot order. Construct pairs within a facet and
connection identity, after the family's ordering and gap policy. `line_segments`
reports those original slot pairs. For a row-aligned numeric or categorical
segment column, only the outgoing rows supply values; every unused row must
be null. A missing paint follows the scale's missing-color policy or leaves its
support unpainted. It cannot create a connector. Literal RGBA values bypass
training. Numeric and categorical values train `ScaleChannel::LineColor`.
`DataRole::LineColor` exposes the original values. Explicit row IDs identify
picked endpoints; absent IDs use original slots. A split in paint keeps the same
ordered endpoint key and group.

`markers_at` applies only to the primary marker group on owners of `show_markers`.
A stride, original slot list, Boolean mask or explicit source ID selection is
resolved before clipping. Projected spacing in CSS pixels snaps to the nearest
vertex along each run of projected observation chords, with earlier vertices
winning ties. Generated template samples are never markers. Summary and function
markers use result slots. Visibility preserves the rule, intervals, raw
observations, connector membership and independent layers. Full recipes bind
mask and color data. Style recipes carry positional rules, spacing and literal
paint; mapped inputs and masks stay with their data owner.

Ordinary Line and LinePath default to connecting the actual projected
vertices by straight screen segments, including on logarithmic axes.
When Line, LinePath or a line Element declares a `connection` template, each adjacent valid endpoint
pair `P, Q` in a contiguous run of one group uses the template in
declaration order. Each finite row `(u, v)` produces
`(Px + u(Qx - Px), Py + v(Qy - Py))` in
the original scientific coordinate space before axis scales, reversal or
joint coordinates project it; the connection endpoints are retained, and
smoothstep is the continuous `u in [0, 1]`, `v = 3u^2 - 2u^3` curve
sampled adaptively against actual projected CSS curvature within the
geometric tolerance and work budget. Built-in linear/hv/vh/mid templates
and finite two-column templates share this kernel. Numeric automatic
limits include extrapolated vertices from valid pairs within each group.
A segment entirely removed by an open break contributes no endpoint pair
to the picked line. A partially visible segment keeps both real endpoints.
Temporal interpolation
subtracts exact local endpoints before using the prepared temporal
display divisor; categorical x uses the display path between actual slots
rather than treating generated slot positions as time. Templates add no
rows, markers, source keys or members: generated vertices and segments
belong to the original group and endpoint pair. Line keeps its x-sorted
contract; LinePath keeps source order and repeated x. Invalid explicit
templates (missing column, non-finite or non-interpolable axis) report the
row and axis and never silently become linear; complete precomputed paths
are not re-templated. Gaps, group boundaries, facets and open breaks are
never bridged. Retain the producer's break intersections and, for joint
coordinates, its selected subdivision runs. Omit markers inside open
breaks. A change of stroke width or paint batch is not a break.
Consecutive fragments join only through a retained common vertex, even if
an excursion into a break returns to the same display point. Clipping,
member edits, picking, frozen paths and [path labels](05_LAYOUT_SYSTEM.md#path-labels)
consume these same operands and connectivity, without another scientific
preparation or projection callback.

For mapped Line widths, read the outgoing vertex's original observation
slot after grouping and sorting. Keep that width on every break fragment
and subdivision of the same connector. Source row IDs identify observations
but never index the aligned width column.

Resolve custom dash lengths and initial phase together for each scientific
stroke operation. For `DashUnit::LineWidth` use its effective painted
width, including canonical width rounding on ordinary polylines. SVG,
raster, picks and frozen extraction must use the same phase and vertices.
Named patterns retain their fixed CSS lengths and zero phase.
For primary and installed Line and LinePath, resolve the effective
pattern's gap paint in the panel frame, whether inherited from the theme
or supplied by a stroke or pattern edit. A simple connector with a second
paint uses its quantized vertices and width for both passes in live
drawing, picking and capture, with or without a path label.
An independently visible gap paint keeps a stroke visible even when the
main paint is transparent.

For a scientific overlay use the host panel's actual `MeasuredScientificDraw`
and its `SelectedMarkPlan`. The overlay registration supplies that panel's
filtered groups for font admission; the selected marks supply the retained
connectors under the effective shared or independent axes and breaks.
Within one measurement pass a preceding label may request that installation's
plan early. Reuse it for later labels and at the layer's draw position.
Only that position contributes the layer's geometry, paint and pick owners.
Never substitute another installation or the primary plan for an absent one.

When overlaying a labelled plot, preserve the relative draw order of the
retained layers. A primary line becomes an installed scientific layer.
Carry scientific edits in that layer and remap authored edits to the new
host declarations, including original-group selections on the label leaf
or layer. A selected source facet contributes its local edits over the
shared edits, never edits of another facet. Resolve a nested line's old
split against that source facet once, by original input slot. Intersect
it with the line's own source view and any applicable destination split;
never interpret an old split using the new host's keys.

An independent [`LayerXY` path label](05_LAYOUT_SYSTEM.md#path-labels)
stores only the carrier choice on the leaf. Its native layer owns the
original X and Y roles, fields, validity and binding revisions. Read either
the layer or the leaf with `read_element`; use `values(DataRole::X)` or
`values(DataRole::Y)` on the snapshot and the corresponding role reference
with `Plot::data`. An unqualified plot role still selects the primary layer.
Reattaching the closed snapshot carries its bindings; replacing a child
uses the destination layer's bindings. Neither stores a projected path.

Intersect the source view and panel split masks on original slots before
connecting retained rows in order, including repeated x. Missing or
non-finite pairs interrupt the contour. Resolve coordinates in the native
frame and project the source segments as for a layer-bound polyline.
The guide creates no Line declaration, stroke, pick owner or legend entry.
Coordinates used only for placement never train bounds or category levels;
other marks sharing those columns retain their own domain contributions.

An external path label uses the native path's effective layer and group
frames in the current panel. Apply the same occurrence edits, local
viewport fit, transform inheritance, group anchors and terminal offsets
as for drawing the path. Keep its source commands and project the selected
continuous parts in that frame. Group opacity, visibility and visual clips
affect carrier ink, not the default centreline or the label's paint scope.

Use one [signed crossing rule](05_LAYOUT_SYSTEM.md#native-path-ink) for
`Path2D::contains_point`, picking, clip coverage and frozen ink, including
glyphs and expanded stroke outlines. Apply NonZero or EvenOdd to the sum
over the whole compound fill. A hole excludes covered marks from visible
bounds, extraction and picking even when their bounding boxes overlap.
For frozen text glyphs and rules (including continuous decorations) cut by
straight-edged or curved geometric masks, measure the common filled interior
in page space under each mask's declared fill rule and active rectangular
clips. Include extrema, curve/edge and curve/curve intersections, and holes;
preserve true quadratic and cubic boundaries without polyline flattening and
verify post-rounding orientation, `{0, 1}` winding, and face nesting. A
tangent contact or a clip entirely within a counter contributes no ink; fatal
`f64` topology degradation fails closed as a query error. Straight-edged masks
apply to supported inline image fills; other curved boundary interactions may
still have unknown support.

Native `Element::line_xy` and layer-bound `Element::line()` connect in
**source space**. Take paired inline vertices when present, otherwise
resolve the owning layer's x and y columns in the effective frame. Preserve
input order, including repeated x and reversals. A missing or nonfinite
coordinate ends the run; begin a new contour at the next valid pair.
Use these same moves and straight source segments for the stroke and its
labels. Project them as [native paths](05_LAYOUT_SYSTEM.md#native-path-ink).
Scientific Line and LinePath instead connect their prepared screen vertices.

Each native segment is one independent directed endpoint pair. Use the
inline pairs of `Element::segment_xy` or `Element::segments`, the four
`Layer::endpoints` columns for `Element::segment_template()`, or the four
statistical coordinate expressions of `Element::segment(x0, y0, x1, y1)`.
`Element::segment_xy` retains finite scalar validation and explicit units;
`Element::segments` keeps sequence length checks. Python's `Element.segment`
accepts the same explicit scalar pair, sequence or template forms, or all four
`MappingExpression` arguments, and rejects mixing mappings with inline
coordinates or `start`/`end` pairs.

A native `Element::bracket(start, end)` retains both typed `DataPosition`s.
`Element::bracket_template()` reads one ordered pair per original
`Layer::endpoints` row. Project each endpoint independently into final
page CSS before constructing the arms. For a projected chord `(dx,dy)`
in top-down CSS, the left unit normal is `(dy,-dx)/hypot(dx,dy)`.
The right side negates only that normal. Reject coincident projections
with the original record identity. Missing pairs contribute no ink.
A present endpoint must match the selected axes: resolve raw category
keys and exact temporal units there. An internal category index or time
display coordinate is not a substitute for the original typed value.
The signed offset moves both tips; the positive depth locates the
central cusp or square crosspiece relative to those tips. The default
is a left curly bracket, zero offset and 15 CSS px depth. Neither the
arms nor their offset train a data domain or imply significance.

`bracket_text` supplies optional authored `Text`. When absent on a template,
use the original slot's `Layer::text` value if present. Clearing an override
reveals the underlying label; an explicit empty literal is still a request.
The label anchors at the centre on the outer side of the bracket and
defaults to an upright baseline parallel to the chord. Its normal text
layout, appearance and offset operate on this anchor. Record the selected
text once with the same row owner, clip and compositing as the stroke;
text metrics, outlines, picks and frozen extraction use that occurrence.

A native `Element::crossbar(x, lower, middle, upper)` (or the layer-bound
`Element::crossbar_template()`) draws supplied box bounds and a supplied
middle line without estimating medians, whiskers, or outliers. Each entity
emits a `BoxBody` polygon spanning `[lower, upper]` and an independent
`MiddleLine` segment at `middle`, with separate fill/stroke styling and
independent picking and editing. Optional paired notches (`notches(nlo, nhi)`,
with waist fraction `notch_width_ratio` in `(0, 1]` and toggleable
`notches_enabled`) indent the box body while keeping `MiddleLine` when
disabled. `body_width(MarkWidth)` controls entity full width in `slot`,
`data`, `duration`, or `px` units alongside `Position::dodge()` slots;
`orientation(Orientation::Horizontal)` swaps display axes while retaining
original measurement units and row keys. Misordered bounds (`lower > upper`,
`middle` outside `[lower, upper]`, `notch_lower > notch_upper`), half-set
notches, or widths incompatible with the axis or dodged slot fail with the
entity identity and role name. When `middle` falls outside the visible
window or inside an axis break, `MiddleLine` is omitted rather than moved
to the window edge. For a data width, apply each side and the notch waist
to the original position before projecting it, including on nonlinear axes.
A pixel width requires a projectable center. For a data width the visible
edges can survive a center inside a break. Clip the fill, the original
outline segments and the middle line separately. Never stroke a closing
edge introduced at a break. Every retained piece keeps the original row.

Each `Element::arc()` record is one directed `ArcSegment` in a source
`Path2D`. Read the centre, radius and angles together. In the declared
`AngleUnit`, `Layer::arc_stop` travels by stop minus start, whereas
`Layer::arc_sweep` travels by the supplied sweep. Preserve the sign and
all turns without angle wrapping. Equal endpoints imply neither closure
nor zero travel. A zero radius or sweep contributes no directed travel.

`CurveShape` defines an open quadratic spline. Its signed curvature,
angle, interior control count and square option determine the control
net. Interpolate the endpoints and join adjacent quadratic spans at the
midpoint of their controls. Inflection joins two lobes of opposite
curvature at the chord midpoint. Zero curvature gives just the directed
chord. `sample_points` samples each quadratic span in eight equal parameter
steps, sharing join vertices; these samples do not define the spline.

Each `Element::curve` or `Element::curves` pair, or `curve_template` row
from `Layer::endpoints`, defines one connector. In `LineSpace::Projected`
(default), project the effective endpoints first, construct in a y-up
mathematical screen and reflect the whole spline back to page CSS. In
`LineSpace::Data`, construct in the input metric and project the actual
line or quadratic spans. Diagnose coincident endpoints in the construction
metric by original pair. Orient arrows by the outward tangent at each
retained original end. A cut edge does not create a tip.

Project each segment, arc or Data curve in source space as a native path.
Never connect records across rows. Keep the original zero-based slot through
filtering and missing coordinates, radii or angles.
Only explicit `SourceRows` give a row ID; hits prefer that exact ID and
otherwise use the slot. Arrowheads and effect passes share the row owner.

For each native polyline partition retained input slots by the original
`group` key if bound, otherwise by `hue`, in first-retained order. With
neither column there is one anonymous route. Missing keys keep their
ordinary anonymous ink bucket, never a selectable key or a fallback hue.
Use the same single dimension for declaration metadata, group edits, hits
and frozen fragments. A line-only layer shares this domain through visual
groups. A mixed layer keeps its ordinary row domain: a composite row key
cannot select or edit a line, nor can a line key select a composite row.
Retire layer group edits when structural changes switch between domains.

Apply `split` or both original `split_grid` keys before grouping. An
excluded slot contributes no vertex or interruption. A retained missing
coordinate interrupts only its own route. Consume the native layer's
split when installing a selected source facet: keep the original slot
mask for bounds, mappings, ink and labels across subsequent placements.
Do not compact rows or match the old split against destination facet keys.

On the label side, descend through ordinary visual groups in sibling order.
Prepare a referenced scientific installation once even if a nested label
precedes it. Use the carrier's panel geometry once; the label's ancestors
contribute visual scopes, never a second coordinate placement.

Split straight source segments against the union of open break strips
before projection. Order crossings by their exact parameters for the
binary64 inputs. At a shared crossing use every triggering axis's
declared edge; round the other coordinate only once. Preserve original
vertices at segment ends. Isolated boundary points do not form runs;
travel along an edge remains connected. Distinct cuts can bound a real
run even when their parameters round to the same number. If its endpoints
cannot be distinguished in binary64 source coordinates, diagnose the
segment rather than dropping or merging it.

Only ordinary Line admits PointLayer. Each appended layer owns a nonempty
independent aligned numeric x/y dataset, not necessarily aligned with primary
data. Layers retain append order over primary bands/lines/markers. Optional
per-point labels and one layer guide label are different content.
BarPointLayer uses exact prepared category/series centers.

On a faceted host, both independent point types require a destination:
`facet(key)` selects one actual cell, `target(ViewTarget::each())` explicitly
broadcasts, `target(path)` or `target(ViewTarget::members(paths)?)` selects
actual panels, and `split(keys)` or `split((rows, columns))` partitions by
original keys in the layer's own observation order. Validate the entire
independent binding, including nulls, length and actual host combinations.
An empty subset adds no marks, range or key and leaves the host panel intact.
Resolve bar centers only after routing. Preserve the original independent
row slot for points, labels, edits and picks; never borrow a primary row ID.
A selected overlaid source uses its own cell. Reattaching the declaration
checks its original route against the receiving Line or ordinary bar host.
Exact paint, alpha, radius, accent and label-position ownership are specified in
[visual properties](04_VISUAL_PROPERTY_OWNERSHIP.md).

Horizontal and vertical numeric guides span their actual panel in the other
dimension. By default reference guides do not enlarge the data window.
With `range_effect="include"`, only the finite authored anchors can extend
the corresponding automatic domains. Explicit limits still win. Finite
off-window geometry is clipped in scientific coordinates before projecting;
wholly invisible guides produce no marks. Nonfinite coordinates, undefined log
coordinates and degenerate authored segments remain data errors. Each guide is
an authored `Element` (`ReferenceLine` or `ReferenceBand`) in an Added
single-element layer. It retains its `GuideSpec` geometry, optional paint/alpha/
range policy and original `FacetCell` address; it creates no observation, source row
or member key, and picking reports none. Readback preserves this declaration.
The [facet address](05_LAYOUT_SYSTEM.md#facet-addresses) is fixed at authorship:
a crossed pair and a single tuple never substitute for each other on remount.
`facet="all"` addresses a literal key; `target="all"` requests broadcast.
Reattaching or placing it resolves geometry and omitted paint against the
receiving axes and theme, rejects incompatible axes, and freezes that receiver's
projected ink for extraction. Default layer order paints bands before lines
after primary marks; `move_elements` changes the actual paint and pick order
without changing slots or identities. Apply a terminal CSS shift with
`offset` or a `placement_offset` edit. The guide itself already owns its
coordinates, so a second `at` or `anchor` is invalid on that leaf; an
outer Placement can still position the whole viewport.

Dumbbell atomically consumes both endpoints and explicit distinct validated labels/
complete Colors. Exact endpoint paint also supplies its literal key, independently
of neutral connector and point outline.

Waterfall consumes finite base/deltas and derives every span and terminal by one
ordered cumulative pass. Every intermediate endpoint must be finite. The final
cumulative endpoint is the only terminal used by ranges/guides/labels; never
substitute a differently associated detached delta sum. Preserve scientific zero
spans, source order and adjacent connector cardinality. Project the span
endpoints with the measurement axis's scale and direction. An open axis
break splits a crossing span into visible pieces with one stage identity
and one contribution to the running balance. The gap has no bar ink or
pick target. Suppress the connector at a hidden balance. Exclude a hidden
total from reference lines, label layout, font selection and numeric
explanations.

Heatmap and Beeswarm share complete continuous-color scale selection and one
final-domain mapping for marks/guides when the color source is numeric.
Omitted default gradients resolve by consumer role as defined in the Theme
system: Heatmap area cells and pixel grids retain original ColorScales ranges,
numeric point marks use the contrast-safe built-in point ranges, explicit
gradients and explicit ColorScales role settings bypass substitution, and each
mark agrees with its attached guide. Shared compatibility compares these
resolved selections; a mixed default point/area shared group resolves both
marks and its guide to the point-contrast mapping, while genuinely incompatible
explicit mappings reject. Beeswarm may bind just category and value, using the
theme's primary accent
and point appearance, or select a complete fixed Color. Neither mode trains a
continuous scale or contributes to a shared color domain. A continuous color
label or scale requires actual numeric color values.
Beeswarm packing retains the complete glyph placement independently of point
fill opacity, including a wholly transparent fixed Color. Pack points at
their projected measurement coordinates. Observations inside an open
break contribute no point, collision or minimum track height. Both endpoints
of the break remain eligible. Retain original slots and source rows for
the visible points.
Point/cell alpha is independent of the scale's own RGBA gradient. Required
labels are endpoints and an interior diverging center, or one constant,
not every gradient stop. Heatmap missing blocks and fully-null-row annotations
retain their distinct semantic owners. A highlighted heatmap cell keeps its fill
boundary and fill paint unchanged and paints the independent highlight outline as
one filled inner ring inside that rectangle. The ring uses the complete configured
width inward; when that width reaches half the shorter cell side it clamps to the
complete cell rectangle. It is not clipped per cell, does not overlap neighboring
cells, is painted once without translucent double compositing, remains present on
missing cells with their cross, and contributes no ink outside the cell. The
inner ring also applies to non-solid cell fills and vector-wrapped path-effect
passes: Normal and Shadow passes inherit the inward highlight outline, while an
explicit author Stroke or Paint pass keeps its own outward expansion as authored.
Semantic geometry, picking, frozen extraction, SVG and every other output device
consume that same ring geometry.

### Partial dependence and individual conditional expectation

`Plot::partial_dependence` consumes predictions. The caller supplies a nonempty
strictly increasing numeric, date, instant or duration `Grid` and one or both
of the following:

- `Individual`: a `LabeledMatrix` of shape `[n, k]`. Its row axis contains
  unique, non-null original individual keys, and its column axis is the grid.
  The ordered numeric columns retain field identity, validity and source slots.
  `Weights`, if present, are nonnegative case masses on the individual axis.
- `Mean`: a supplied vector of length `k` on a separate population domain.
  Its positions correspond to grid slots. It has no individual members, even
  when ICE is present or the two populations have equal sizes.

A population-only input defaults to `Average`. With ICE the default is `Both`,
except that explicitly disabling computation without a supplied mean selects
`Individual`. A requested average uses the supplied mean whenever present.
Otherwise the engine computes it from ICE. An explicit `average_from_individual`
must agree with whether this calculation takes place. A request for unavailable
paths fails. Weights require an actual reduction.

Strict validity is the default. `omit_null(true)` drops null responses and null
masses independently at each grid position. Nonfinite values and negative
masses remain errors. Computation returns the mean, valid record counts, raw
mass sums and original zero-based individual member slots in grid order.
Each valid record counts once, including a zero-mass record. Empty and
zero-mass columns have null means. An unweighted record has unit mass.
Nulls split paths. No computational counts, sums or member lists accompany a
supplied mean.

`centered(true)` subtracts the response at the zero-based `reference` grid
slot (default 0) separately for each displayed path. This includes the
population path after reduction. An absent reference on any displayed path
is an error. A reference requires centering. Subtraction precedes conversion
to the target difference unit, so an offset temperature point yields a
temperature interval. `DependenceResult` keeps the original grid, ICE and
population responses alongside `display_individual` and `display_average`
for the paths actually shown.

Optional `RugValues` form a separate sample in the feature domain. By default
each observation supplies a tick. `rug_quantiles` selects unweighted sample
quantiles at distinct finite probabilities strictly between zero and one,
in request order, on a numeric sample. The result exposes the original sample
and tick positions. ICE weights never enter this estimate.

The individual and population `Line` declarations have distinct names and
strokes. The individual declaration admits the original keys as path groups;
`line_alpha` controls its common opacity. `Rug` owns the feature ticks.
A path links the same individual to successive grid positions without
expanding source rows. A window clips geometry after scientific preparation.
`stat_result` and the same-frame `ScientificResult::PartialDependence`
use the same calculation.

Recipes use `kind = "partial_dependence"` and one input mode:
`input.individual` declares `grid`, `individual`, `individual_ids` and optional
`average` or `weights`; `input.average` declares `grid` and `average`.
The input table also carries `display_mode`, `average_from_individual`,
`missing`, `centered`, `reference`, `individual_name`, `average_name`,
`rug_values` and `rug_quantiles` when applicable. A replacement must satisfy
the ordered grid, matrix, keys, units and reference constraints again.

### Stackplot

`Stackplot` consumes supplied contributions. The declaration owns one long
table, ordered independent `(level, x, value)` series, or a common x axis and
a `[series, x]` thickness matrix. Independent series and matrix rows stack
in declaration order. A full recipe retains these
operands, their keys and the `alignment`, `normalization` and `stack_baseline`
options. The stack baseline selects the position of the entire stack.
Style transfer leaves all three options on the destination.

Within each panel, stack long-table series in local first-occurrence order.
Sort each series stably by x within each optional `group`. The group keys
partition one series into runs with disjoint interiors. An explicit missing
contribution breaks support. `Exact` connects adjacent observed columns,
`Interpolate` requires simultaneous support, and `UnionSupport` sweeps all
supported open intervals. In union mode a tied x uses the first record on
the left and the last on the right. Keep intermediate records. Split at internal zeros before
projection and stack positive and negative sides independently. An inactive
series contributes no observation, interpolation, denominator or area.
A span retains its original endpoint indices and each one-sided value retains
its interpolation fraction. Order, support, interpolation and zero crossings
use the source coordinate. Map finished nodes to the display unit; a decreasing
map preserves source order and both endpoint identities. Clip and subdivide
the original linear edges through the unit and axis projections.
An area hit belongs to the two endpoints of the
picked series. The area member is keyed by that series and the ordered
pair of original slots or IDs. A fixed element edit affects all visible
pieces of the source segment.

Apply the [additive-unit rule](10_SCIENTIFIC_UNITS.md) to the original
contributions before computing prefixes or denominators. Recheck replacement
inputs and follow the contribution axis through transposition. In raw mode
the displayed thickness must also be additive.

`StackNorm::None` preserves raw thickness. `Total` divides exact prefixes by
the positive total of nonnegative values. `Sign` divides by each side's
absolute total where present. A source declaration still checks the supplied
contributions. In either normalized mode the vertical axis represents a
dimensionless share. A positive ratio target such as `%` scales thickness,
baseline, start and end without changing `value` or its measurement unit.
Round only after division and display scaling. `Zero` admits signed
layers. For nonnegative layers `Sym` centers the total, `Wiggle` centers
the mean of layer midpoints, and `WeightedWiggle` integrates changes in
thickness weighted by the layer midpoint's displacement from the stack
center divided by total thickness. Restart after a gap and skip division
at zero total. Drawing clips the prepared faces to visible axis segments;
display windows leave the source observations and scientific spans intact.

### Facets And Composition

FacetSpec owns one complete row, column, grid or wrap layout plus axis sharing.
Wrap columns are positive; grid variable names differ. Facet Fixed numeric axes
share one domain. FreeX/FreeY/Free resolve selected dimensions per panel. A free
estimate axis with only NotEstimable rows requires explicit limits; it cannot
borrow a sibling range. Categorical shared axes require matching raw identity/order.

`Plot<K>::facet_shrink(bool)` selects position training independently of
`FacetSpec`. `get_facet_shrink()` returns `None` until declared, preserving
each family's existing range rules. A declared host policy applies to the
primary and participating scientific layers, each on its own selected rows;
otherwise a layer retains its own policy.

Train once per prepared occurrence, before display padding and range sharing.
`true` uses outputs, intervals and required geometry. `false` additionally
unions pre-statistic values of the **same quantity** on that axis. Neither
mode changes membership, grouping, resampling, statistics, non-position
scales or tick policy. Resolve explicit windows and sharing as below. Raw
training uses physical values before the display transform; reversing an
axis does not exchange roles. A scale must admit the required geometry.

- Ordinary sample bars use the selected estimates, both interval endpoints, zero and actual
  point layers. Stacks use signed segment spans. Raw mode includes the
  observations for built-in summaries and sums, on y for vertical bars
  and x for horizontal bars. Unpainted samples add no ink or pick targets.
- Histogram bin edges and KDE supports already enclose their measurement
  samples. Counts, probabilities and density amplitudes never take sample
  magnitudes. Q-Q observations train y, not theoretical x. Regression
  observations, fitted endpoints and any band all contribute.
- Whiskers and fliers cover the box sample. Sampled violin and raincloud
  supports contain the observations. Supplied geometry, estimates and bounds
  have no implicit sample. Waterfall positions are cumulative levels, not
  individual changes. Identity marks retain their native domains.

Matrix/Marginal do not support generic facets. Supplied Histogram/Raincloud
geometry rejects them at runtime. A Plot with `FacetSpec` can occupy a
Canvas anchor. Its domain coordination is local to the mounted partition;
a multi-panel anchor is not a single member of a Canvas range group.
A Matrix mount is one registered occurrence with its own variable axes.
Each occupied pair extends its declaring path with `matrix(x, y)` for
layout, projections, marks, picks and scientific results. Its envelope has
no single plot area or shareable axis pair. Repeated mounts retain separate
ancestor chains and edits, including under nested Canvas placements.
Canvas retains explicit row-major topology,
empty/trailing cells and spans, and does not compact scientific absence.

Canvas `range_group(axis, panels)` (Python
`range_group(axis, panels, *, mode="domain")`) shares scientific domains on
primary X/Y, independent secondary axes and compatible converted axes. A name
or cell selects a direct anchor of the declaring Canvas. A complete `PanelPath`
can descend through nested Grid, Split and Free anchors to a Plot in both Rust
and Python. Resolve names and cells to the same actual occurrence, separately
for each mount. Reject covered cells, unknown names, container endpoints,
duplicate members and overlapping groups on the same axis, including claims by
different levels. Direct coordinate groups may precede placement; final members
must be anchors. Python `mode="ticks"` selects `RangeShare::Ticks`. Resolve
effective declarations across all participating levels before local automatic
expansion or temporal conversion. Fully automatic continuous or
temporal members union their scale-aware automatic domains in raw scientific
units. Consistent explicit windows take priority over automatic members and
conflicting explicit windows reject with a clear diagnostic before callbacks.
Exact numeric or temporal ticks are validated against the resolved shared window
after window coordination. `RangeShare::Domain` shares one raw scientific window
while each member keeps
its own transform, direction, projection and ticks, and the shared window must
be valid and strictly ascending for every member scale. `RangeShare::Ticks`
additionally requires compatible scales, breaks, direction and applicable
units/display zones; explicitly authored exact or generated major/minor tick
policies and formats take priority over automatic members, complementary
declarations from different members combine, and conflicting explicit
declarations reject before callbacks. Shared ticks generate one plan per
effective view with a common NumericOwner at the tightest actual plot-area span.
Categorical groups share matching original ordered raw keys (and matching
categorical ticks for `Ticks`) rather than display text; temporal groups share
exact integer instants rather than formatted labels. Install the resolved
domain before child measurement and align applicable sibling gutters within each
Canvas. Each member keeps its own formatting and tick instructions where the
selected share mode does not merge them.

A converted secondary axis has no independent window. Members must use the
same conversion and have a guaranteed common numeric primary window: identical
effective explicit limits or one shared primary range group. Matching local
automatic estimates are insufficient. Reject incompatible windows before
locators or formatters run; never change primary limits to satisfy a converted
group. `Ticks` also requires compatible effective primary scales, directions
and breaks.

Geometric plot-area alignment (`Canvas::align`) constrains only sibling plot
geometry and never shares scientific domains, ticks, directions, transforms or
labels. Its canonical member/edit, equivalence-class feasibility, hard-limit
failure and recipe-rejection contract is specified in
[the layout system](05_LAYOUT_SYSTEM.md#canvas-align).

### Scientific Windows And Required Content

`x_limits`/`y_limits` are explicit data windows. Retain finite off-window marks and
crossing endpoints, project crossings and apply panel clipping; do not mutate
values, broaden exact domains or reject merely because scientific paint is clipped.
A marker stroke centered at an explicit boundary may clip there.

Automatic axes instead contain actual painted mark requirements through the
named intrinsic/reserve/domain rules. Mixed exact/automatic axes apply this
distinction per dimension. Nonfinite/unrepresentable geometry and nonzero source
geometry collapsed by transformation/quantization still reject, even when hidden
by clipping. True scientific zeros retain their defined family behavior.

Data windows do not themselves permit clipping required titles, axes/ticks, guides
or annotations outside assigned boxes. Text adaptation requires the actual owner's
explicit TextLayout policy; annotation visibility/window policy remains separate.
Otherwise required content fits complete uncut ink or fails. Exact image size does
not implicitly enable clipping layout content. Theme chrome absence does not remove
semantic content, and Heatmap's category-label policy does not authorize omitting
unrelated text.

### Function Curves (`Line` And `LinePath`)

`Plot::line_function(domain, function)` and
`Plot::line_path_function(parameter, function)` extend `PlotKind::Line` and
`PlotKind::LinePath` with mutually exclusive function-backed inputs that reuse
the standard `PreparedLine` rendering path. They reject observation-only
controls (`source_rows`, `hue`, `group`, `series`, `facet`, `line_band`,
mapped `line_width`, and observation-mapped alpha).

- **Evaluation domains**: `CurveDomain::Interval` evaluates uniformly under
  `CurveSampling::fixed` (closed `[a, b]` by default; half-open `[a, b)` with
  unique nodes and closed seam when `periodic(true)` on `LinePath`) or
  adaptively under `CurveSampling::adaptive` using 1/4, 1/2, and 3/4 probes
  against each chord with shared-node reuse (including periodic wrap reuse of
  `f(start)`), component-wise `atol_j + rtol * max(|actual|, |interp|)`
  tolerances, and optional `M * dt^2 / 8` second-derivative bounds.
  Fixed sampling admits 2–1,000,000 nodes. Adaptive sampling starts with
  1–1,000,000 segments. Check the initial evaluation budget before allocating
  the grid. Reject coincident generated nodes and unrepresentable probes.
  A sampled marker uses `MemberKey::index([i])` in the owning sample grid;
  `i` includes earlier gaps and carries no observation ID.
  `CurveDomain::Nodes` evaluates strictly in author order (strictly monotonic
  non-duplicate `x` for `Line`; arbitrary `t`-order preserving fold-back and
  self-intersection for `LinePath`) and exposes only `DataRole::EvaluationGrid`.
  `CurveDomain::HostAxis` (univariate `Line` only) adopts the host's independent
  x-window when overlaid and fails standalone when no independent window exists.
  Fixed x axes use the union of independent facet extents; free x axes use
  each panel's own extent. An explicit window takes precedence.
  Replacing the domain with `parameter(...)` replaces its periodicity and unit
  together with its coordinates. A bare pair is nonperiodic and unitless.
  The sampling policy is a separate setting.
- **Discontinuities, failures, and cancellation**: Returning `None` inserts an
  explicit curve gap without bridging across it (adaptive sampling refines
  straddling boundaries up to `max_depth`). Non-finite outputs (`NaN`, `±inf`)
  fail with `DiagnosticKind::InvalidValue` rather than becoming gaps. Exceeding
  `max_evals` (including `max_evals(0)`) fails with
  `DiagnosticKind::BudgetExceeded` on `BudgetResource::FunctionEvaluations`;
  failing to meet tolerance at `max_depth` fails with
  `DiagnosticKind::NonConvergence` (`adaptive_curve_sampling`,
  `NonConvergenceReason::IterationLimit`). Callback errors and `CancelToken`
  cancellations propagate immediately.
- **Lifecycle and identity**: Construction invokes zero callbacks. Standalone
  `sample_result*()` performs one fresh evaluation; `render_with_results()`
  evaluates once and shares the resulting `ScientificResult::Sample` across both
  `Output` and `results()`; frozen `Output` and device replays perform zero
  evaluations. `SampleResult::members*()` returns `Ok(None)` and picking never
  fabricates `SourceRows` or `SourceMembers`.
- **Portable recipes**: Arbitrary closures are rejected during export naming the
  offending `function` field. Native `Function::polynomial`, `Function::bspline`,
  `Function::sin`/`cos`, and composed `(x, y)` `ParametricFunction` declarations
  round-trip with zero data bindings on interval/`host_axis` domains and rebind
  explicit `nodes` via standard `Recipe` data bindings.

## Presentation Owners

Complete immutable appearance, inheritance, nineteen text roles, local spacing,
scales and contrast are defined in [Theme system](03_THEME_SYSTEM.md). Exact
styles/data-alpha use the [property contract](04_VISUAL_PROPERTY_OWNERSHIP.md).
Select the effective theme along the actual parent chain before validation,
font discovery and measurement. Retain that selection through drawing and
publication. Composing a frozen base prepares each new standalone Plot with
its own theme slots; it leaves the base and previously drawn pieces unchanged.
Generated tick choice and numeric spelling are separate policies in
[numeric presentation](06_NUMERIC_PRESENTATION.md). Exact tick lists stay
indivisible. Rust `x_ticks` and `y_ticks` accept either `Vec<AxisTick<P>>`
with literal labels or `Vec<(P, Text)>` with complete declarations. The
`AxisTick<P = f64>` fields remain `position: P` and `label: String`.
Neither numeric formatting nor alpha changes scientific
statistics, domains, source membership or categorical identity.

### Display Text

`Text::new` and plain strings are literal, including `$x_2$`. `Text::math`
declares a formula body; `Text::runs` takes ordered `TextRun` children. Only
explicit `Text::from_markup` imports parse mixed Mathtext, static Markdown,
HTML or Presentation MathML. This entry also accepts a single math body. Import checks syntax immediately. Native formulas
and MathML share a semantic tree; validating a declaration needs no host fonts.
An invalid formula remains an error even under an author description. Parse
diagnostics identify the syntax, half-open UTF-8 byte range and one-based line
and Unicode character column in the applicable source.

`parts()` is authoritative. `as_str()` borrows an intact markup input when
available and otherwise projects the current leaf sources in declaration order.
Use `semantic_text()` for logical reading order and structural descriptions,
including each explicit `alt` in place of the subtree it describes. Neither
string is a substitute for measuring the tree or comparing declarations.

`TextRun::formula(box_)` declares one `FormulaBox` leaf. `get_formula()`
borrows that box. The leaf contributes no source characters, syntax or markup
spans, even with `alt_text`. Its empty string projection does not suppress a
label. Asset identity and producer geometry participate in equality. Changing
the asset or a covered child description invalidates ancestor descriptions;
changing only placement or metrics of the same asset is an appearance edit.
An enclosing description supersedes child descriptions exactly once.
`semantic_text()` diagnoses a graphic without a covering description. SVG
keeps any readable siblings and marks the group `data-missing-semantics`
instead of inventing text. Preserving native text leaves the graphic an image.

Full Plot and Canvas prose uses the [structured Text grammar](09_DATA_ADAPTERS.md#full-text-declarations)
to preserve that distinction through capture and reconstruction. A
`formula` run carries a local asset and the producer's sizing declaration
or names a complete `FormulaBox` input. Its description belongs to the run.

`replace_run` addresses actual children by zero-based index. Paired scripts
enumerate base, left lower, left upper, right lower and right upper, skipping
absent slots. An edit inside an import drops its complete markup source and
source map, preserving independent leaf sources. A changed meaning, including
changed macros or a child description, clears ancestor descriptions. Appearance
edits retain them. No-op and block-only edits preserve the import. Copies and
previously borrowed declarations retain their original content.

Free-form display text shares one source-syntax validator in `crates/lichtung-plot/src/text.rs`.
Plot/Canvas prose, x/y titles, TextPanel title/body, Canvas headers/row titles,
panel notes, point labels, guide display text and aliases preserve caller bytes,
whitespace and mandatory breaks. LF, CRLF and the engine's mandatory separators
are accepted; CRLF is one break. Tabs and unsupported controls reject at a
fallible constructor or preflight, before shaping. There is no trimming or
single-line restriction on these display slots.

Present empty prose, titles and annotations retain one empty line's font metrics;
structural absence is `None` or an explicit owner visibility policy. Exact tick
empty labels deliberately suppress text/gap while keeping their positions.
PlotTextAnnotation stores one typed TextPosition, exposed by position(); new
retains a corner's semantic inset and at accepts independently typed x/y data,
panel-fraction or owning-output-fraction references. Raw category/series keys
resolve against actual axes and native track centers. Multiple notes may share
a corner if their actual footprints do not conflict or overlap is explicitly allowed.
On a faceted Plot, panel text and numeric guides require an explicit
destination: `facet(key)` selects the
original key (including a literal `"all"`), and `target(view)` selects local
panel paths or explicitly broadcasts with `ViewTarget::each()`. Guide range
contributions and paint use the same selection. A child plot’s own root path
continues to denote its own plotting area after mounting. Each selected
panel measures the note against its own axes and other notes. Unselected
panels have no text slot for that note; later notes keep their original
indices. Both layer and leaf snapshots retain the destination, checked
again on attachment or against the selected external projection. Selecting
an overlay source view consumes its routing before assigning the receiver.
Mounted panel notes are reusable authored text `Element` declarations in added
layers, not drawn snapshots or observations. `Element::get_at()` returns the
declaration's stored `TextPosition` exactly (including mixed data/panel/figure
references or a corner); it never infers a position from geometry, ink, a
bounding box or placement anchors, and returns `None` otherwise. Reading,
copying or re-adding the declaration does not measure or create source rows;
same-frame picks of a note report no source rows or member key. Each actual
render measures the declaration in its host, and one `Output` freezes that
measurement so `TextTarget::panel_annotation(i)`, `TextTarget::Element(ref)`
and an eligible unique-text layer ref address the same frozen occurrence for
metrics, picking and frozen extraction. `panel_annotation(i)` always uses the
original annotation declaration order, including across sparse Added slots and
later paint-order moves; it never indexes a layer slot or draw order. Earlier
outputs keep their own measured results.

Automatically sourced names still default to `Labels::humanized()`. Public
`Labels::resolve(&self, raw: &str) -> Result<String>` uses the same alias-first,
humanized/raw resolution as rendering; aliases preserve their explicit bytes.
One-name resolution does not replace complete-domain collision checks. Raw
category/series/field keys, endpoint identities, font-family names, significance
selectors, paths and NumericFormat grammar retain their own semantic validation.

Plot/Canvas title, subtitle and caption, Plot x/y and color-guide titles, TextPanel
title/body and Canvas column/row headers and row titles accept `impl Into<Text>`
through one source representation. String, &str and &String
carry no local instructions. Text optionally retains
one complete exact TextTheme and one whole TextLayout request. Its alignment edit
uses shared TextAlignment. TextLayout defaults leave alignment unspecified, while
an explicitly supplied default request remains distinguishable from omission.
TextPanel's `title()` and `body()` borrow the source projection as `&str`.
Use `get_title()` and `get_body()` to borrow the complete declarations.

Prose, x/y-title and color-guide-title setters replace source in call order. Omitted incoming
style/layout preserves the slot's earlier instructions; a present style replaces the complete appearance,
and a present layout replaces the complete request. An explicit default layout
resets alignment to owner defaults. Plot title/subtitle convenience alignment
edits write that same request, including before any content is supplied. Presence
remains separate from an empty source and from retained instructions.
X/y title styles resolve independently over the shared Theme axis-title role.
Their physical line alignment defaults to Center within each centered title block,
before its horizontal/vertical transform, including parent-owned facet titles.
Canvas headers retain declared span and overlap validation at insertion. Each
local style replaces the complete Canvas header role; line alignment defaults to
Center inside the centered block. Band padding uses each selected title size.

PlotTextAnnotation likewise accepts `impl Into<Text>` and preserves complete Eq;
its existing text reader returns `&str`. Local style replaces the Plot's panel-text
role before the census. Local line alignment is independent of corner ownership,
and the selected size determines the annotation's font-relative padding and fit.

TextLayout also owns block anchors (nine box presets, arbitrary finite fractions,
first/center measured baselines), finite Screen/TextLocal offsets, nonnegative
width/height/line maxima, Legal/NoSoftWrap and explicit overflow, overlap and
visibility. Anchors refer to the complete measured block, independently of physical
line alignment. Screen y offsets are positive down; panel/figure y fractions are
positive up. TextPanel anchors consume the assigned post-inset title/body regions.
Clip/Hide affect occupied/painted extent, not original source or scientific geometry.
Zero bounds are real constraints. Only spatial fit misses consume Error/Hide/Clip/
Visible; font, projection, allocation and arithmetic failures remain fatal.

Typed tick, facet, Matrix variable-title, guide Title/Entry/Number, point-label,
Heatmap value/null-row, estimate-detail, Waterfall-total and significance attachments
retain one whole role request. A present local Text request replaces that default.
Hidden/Every eligibility is resolved before font use; group reductions preserve
original occurrence indices and all marks/ticks/grids. Greedy/Parity use stable
geometric order and protected endpoints; optional signed boundary tolerance filters
first. Independent authored slots accept All/Hidden, not group reduction programs.
Explicit Allow removes collision weight, not physical containment or final-root checks.
Selected sources, requests, clips and placements are frozen before publication.

TextRotation presets and equal custom finite angles normalize identically to
[-180,180), without tenth-degree quantization. Angles are clockwise degrees from
physical horizontal in the top-down output frame; horizontal, tilt-up/down and
vertical-up/down presets are 0, -45/+45 and -90/+90. TextOrientation adds projected
typed data directions and caller-ordered automatic tick candidates. TextRotationMode
chooses rotation about the selected measured point or alignment of the rotated
bounds. Explicit orientation replaces the owner direction and its multiline order;
omission preserves current owner defaults. Glyphs rotate independently of marks,
bracket paths, ticks and raw scientific references. Fit/gutters/tracks consume
the same transformed logical/paint geometry used by every output.

TextOverflow::ellipsis derives Start/Middle/End or physical Left/Right views with
a caller marker (including empty), intersected line caps and optional distinctness.
An explicit TextEllipsis initially uses U+2026 and a one-line cap; both are
replaceable, including removal of its extra line cap. Distinctness follows the
actual owner default rather than becoming a universal requirement.
The original source and original/synthetic display spans remain retained. Views
cut only at complete graphemes, preserve retained mandatory breaks and paragraph
direction/embedding controls, and reshape the selected display before acceptance.
The complete source is admitted first; a marker is admitted only if abbreviation
is reached. Nonfit consumes the same explicit terminal action, never a font fallback.
Text SVG paints only the selected view and retains original text in nonpainting
accessibility metadata; outlines/PNG replay those same glyphs. Heatmap omission
retains its dense end-ellipsis/three-dot/distinct-view defaults; a present default
x/y TextLayout selects complete legal wrapping.

TextFit permits fixed preferred size, a positive finite shrink floor, or a closed
fractional range. Equal bounds fix that bound, even when it differs from the
preferred appearance. Explicit ranges never admit an out-of-range preference.
ContentFirst is the default and tries complete content over permitted sizes before
marked views; PreferredSizeFirst tries the marked view at the preferred permitted
size first.
The terminal action remains TextOverflow's single choice. Independent is the
factory default; Uniform selects a common permitted size in the actual eligible
role group, keeping independent authored slots, axes and contrast roles separate.
For native text rows and [repeated path labels](05_LAYOUT_SYSTEM.md#path-labels),
the owner is one installed label leaf in one actual panel. Group eligible
Uniform members by effective block font stack, weight, color and line height.
Different content, inline styling or preferred block size does not split
that role. A member hidden before the joint pass contributes no constraint.
Original appearance, request, assignment and membership survive beside selected
metrics. Actual parent rows/cells can constrain height; automatic-height preferences
do not invent a finite height to force shrink. Font trials never rerun formatters.

HeatmapNullRowAnnotation takes a semantic row-label string and displayed Text.
Local exact style replaces the selected missing-fill contrast role before fonts;
line alignment defaults to Center inside the merged row's centered block. Selected
size owns null-row padding, and complete Text participates in annotation Eq and
intrinsic identity. Existing fully-null/Cartesian/highlight restrictions remain.

WaterfallLabels accepts independent base/terminal Text and retains its name readers
as `&str`. Prepared total text appends one space and the selected formatted number
as a plain sibling of the name. Block appearance and layout apply to the complete
total. A name's scripts, run style and description cover only the name. The
authored declaration remains available separately. Ineligible totals are absent, independently
of name content. Text defaults to the waterfall_total role and Center line alignment
within the scientific endpoint's centered block. Shared shelf spacing uses the
maximum selected size of its eligible totals.

`Plot::waterfall_stages(category, value, measures)` extends the `Waterfall`
family with per-stage `WaterfallMeasure::{Relative, Absolute, Total}`, optional
`.series(...)` (via `kind::Series`), scalar `.base(f64)` or per-row
`.base_values(NumericValues)`, and explicit display toggles `.connectors(bool)`,
`.terminal_total(bool)` (default `false` in staged mode, `true` in legacy delta mode),
and `.direction_cues(bool)`. Each series maintains an independent exact running
balance `s` (via binary-rational accumulation) and unique baseline `b`:
`Relative` draws `[b + s, b + s + v]` and accumulates `s += v`; `Absolute` draws
`[b, b + v]` and resets `s = v` (resetting contributing `SourceMembers`); `Total`
draws `[b, b + s]` without requiring `v` and without adding to `s` or fabricating
member contributions. Distinct declared stages preserve first-appearance order and
original `RawKey`s; missing stages leave their series sub-band empty while duplicate
`(series, stage)` keys, unknown measures, missing `Relative`/`Absolute` values, or
conflicting baselines within one series fail with the real stage/series key. The
single `PreparedWaterfall` drives domains, geometry, labels, `StatResult`, picking,
edits, provenance, legend, accessibility, and finalization.

`Plot<kind::Scatter>::labels_at(values, PointLabels)` binds one optional label
per original observation. Check length before filtering, grouping or faceting.
Read the original `DataRole::Labels` through the layer or its `DataLabel`
child. String columns keep their original strings; `TextValues` keep the
native trees. Only an explicit syntax imports strings. Report invalid input
against the original record (stable row ID when supplied), retaining the
source span. A missing label leaves the point and scientific domain intact.

`Element::get_point_labels` reads the bound options. A display edit on a
label member does not rewrite its input column; clearing the edit restores
the bound text. Select and extract labels by the same original row slots and
IDs as their points, with each layer owning its own records. Neither a
label nor its style contributes a legend entry.

An entire Scatter `DataLabel` child read with `read_element` can be mounted
independently. Its `Element` closes over the original observation anchors,
source IDs, label binding and member edits. A direct Canvas installation
exposes the new `DataLabel` root. Its scientific preparation uses the new
panel and omits the sibling points, their obstacles and their guide keys.
The collection cannot be flattened into an ordinary authored text leaf or
represented by a recipe that would restore the omitted point marks.

`PointLayer::labels_at(values, PointLabels)` binds to the supplemental
layer's own x/y rows, even when the primary line has a different length or
order. It shares a single slot with `labels(CategoryValues)`; the last call
wins. The latter keeps its literal display and original category readback.
With `labels_at`, nulls suppress only their labels, and `get_point_labels`
returns the bound options. Reading and reattaching the whole layer preserves
the original column and local edits under a fresh layer identity.

`PointLabels::repel(LabelRepel)` opts a binding into display-space
placement. Clearing it with `None` restores the nominal placement. Both
Scatter and supplemental PointLayer retain the original data, training
domains, optional label values, source rows and local edits. Leader, arrow,
frame and text use a single observation selection for picking and frozen
extraction. Re-layout solves against the new projection; replay of an
Output or extracted member retains its actual CSS geometry. Full recipes
retain the declared repel policy and label source; Style retains only the
visual request without scientific values. Neither stores solved boxes,
displacements, conflicts or leader paths. The policy records direction,
finite nonnegative paddings and minimum leader length, positive iteration
limit, exact nonnegative seed and overlap threshold, failure policy,
inherited/disabled/complete Stroke leader and optional ArrowStyle. Capture
rejects callback or pathless tile leaders and malformed combinations instead
of dropping them.

PointLayer legend_label accepts Text. Its source tree identifies the layer
independently of block style and layout. For literal categorical names,
aliases/humanization replace only the display source, retaining exact style/layout.
Literal-series text stays verbatim; authored runs, markup and formulas keep their
own content. Content replacement preserves instructions.
Duplicate identities require equal complete displayed Text and full mark keys,
including before a Shared guide's font census. Line alignment defaults to Start
inside the existing left-positioned guide entry. Replacing point labels does
not change the guide entry.

### Guides

`Plot::series_key(LayerKey)` on Scatter and ordinary Line replaces the
primary series request. `get_series_key()` borrows it before composition.
This names a series without creating a grouping variable, changing observations
or setting a sibling name. Its symbol, overlay precedence and parent union
follow the [guide contract](08_GUIDE_SYSTEM.md#whole-series-keys).

LegendPolicy is one automatic/hidden/explicit-position choice; placement and
visibility are not independent switches. LegendComposition selects truthful
Combined/Separate explanations under the [guide contract](08_GUIDE_SYSTEM.md).
Scientific families and `Drawing` implement `kind::Legend`. `Any` and `Table`
exclude legend configuration. Source-owned key geometry,
complete final paints and mapping provenance feed one PreparedGuide. Native
Heatmap/Beeswarm right tracks and Matrix trailing track place their guides once;
transport for census/Shared identity must not create an outer duplicate.
`color_label(impl Into<Text>)` retains complete local style and line alignment over
the consuming Plot or Shared Canvas guide-title role for numeric, categorical and
multi-component color guides. Omitted slots derive automatic titles from meaningful
resolved source names and units, suppressing generated placeholders. Explicit empty
hidden-layout Text omits the heading and its row; explicit empty visible Text keeps
blank-line metrics. Shared contributors require
equal complete Text requests before fonts, even when different requests could
produce identical text or geometry. Guide titles default to Center over their
own section; selected title size owns its title gap.

## Significance

Significance<Attached> and Significance<Pairwise> are caller-owned display data,
constructed with `at` and `between`. SignificanceTarget retains the original
RawKey of a category; `category_series` identifies a positioned series by its
original key. Sealed placement
capabilities gate attachment. Bars/HorizontalBars/Coefficient admit attached
marks; bar variants/Boxplot/Violin/sampled Raincloud admit pairwise brackets.
Stacked series do not supply separate bracket anchors. Coefficient targets terms
and does not require drawable bounds merely for significance. Supplied Raincloud
geometry rejects significance during preflight.

SignificanceMark accepts ns, one-through-four stars or one caller-selected display
p-value. Values >=0.05 display ns; smaller values use conventional one/two/three/
four-star thresholds. All results display by default. Tests, adjustment,
familywise provenance and inferential interpretation remain caller-owned.

`elements::SignificanceLayout` applies to pairwise comparisons. The plot and
its captured primary layer expose the local request with
`get_significance_layout`. Clearing it restores the original anchor order and
theme geometry. `hide_ns` omits only a validated nonsignificant comparison's
bracket and label. The original comparison, batch, slot and facet identity
remain available. Attached marks are independent. Full and Style recipes
carry `significance_layout`; applying Style does not replace supplied results.

Facet annotations identify every configured dimension exactly once via
FacetCell::single/grid, without repeating variable names or silently replicating
annotations. A tuple-valued single facet key is distinct from a crossed pair.
Resolve original category/series/facet identities, including generated column
keys, rather than their rendered labels or matching tokens.
The owning `get_significance` query returns the original annotation sequence;
`binding` and `binding_row` retain the actual supplied batch and result slot.
Complete selected style, label, bracket and shelf fit remain mandatory.

## Root Sizing And Scene Lifecycle

Plot, Canvas and standalone Faceted each retain one complete sizing request: omitted is natural width
chosen once followed by measured height; `width(u32)` is exact width/automatic
height; `height(u32)` uses natural width and exact height;
`max_width(u32)` caps natural outer width with automatic height;
`size(u32,u32)` is an exact integral pair. Rust `size_with_unit(w,h,SizeUnit)`
and Python `size(w,h,unit="in"|"cm"|"mm"|"pt")` request an exact physical pair
of positive finite binary64 lengths; Python's default `unit="px"` retains
integer inputs. Each call replaces the complete request, so each single-axis
call clears the prior dimensions and physical provenance. `get_size()` reads
the authored request (absent for natural sizing); `clear_size()` restores
natural sizing. Publication lengths are independent of scientific axis units. Zero in integer requests rejects at owning-root preflight
before preparation, without setter panic; a superseded zero has no effect.
Canvas controls embedded dimensions and ignores child standalone requests,
including `max_width(0)`. The owning Plot request also controls all its facets.
Output alone exposes frozen canonical dimensions as binary64 CSS pixels;
`physical_size` returns the original physical pair and unit, or absence for an
ordinary CSS request. Physical units use exact ratios of the international inch
and 96 CSS px/in, with point = 1/72 in. The viewport is not rounded to integer
pixels. Layout consumes its inward 1/1024-pixel budget; residual subquantum
space belongs to the root surface. No pre-render Plot dimensions or public
generic constraints are provided.

Maximum width selects `min(natural_preference, cap)` before checked outward
conversion to integral CSS pixels. A nonbinding cap keeps natural dimensions;
a binding cap is never exceeded by rounding. A soft preference above u32 does
not reject an otherwise representable capped result. Real arithmetic failures
remain fatal. Width is locked once; height/guide/gutter feedback cannot widen it.
The cap includes root padding, prose, headers, tracks, axes and guides. It does
not repack topology, change scientific geometry or enable text reduction. Complete
fixed-size content that cannot fit fails before publication; text adaptation
requires its own explicit TextLayout policy.

[Layout](05_LAYOUT_SYSTEM.md) defines constraints-down, one immutable result-up,
parent positioning, bounded local choices and at most eight root feedback rounds.
Automatic placement must fit the entire affected body, axes, labels, annotations
and guide, not just guide chrome. Explicit choices stay fixed. A policy fit error
can occur despite an unimplemented feasible alternative; no shrink/elision or
exhaustive layout solver is implied.

An operation resolves/validates immutable inputs, prepares scientific sources and
parent domains/guide compatibility, establishes complete text requirements,
discovers/resolves installed fonts, obtains intrinsics, and measures the selected
root. Capture each selected producer once into immutable commands. Count canonical
serialization and reserve canonical scene/SVG/scratch storage before one balanced
final Null validation. Count/capture are not extra Null lifecycles. Preflight uses
the same preparation/planning/validation path without publishing an artifact.
Plot and Canvas also provide `render()`, which consumes the selected frozen plan
to return an owning Output without filesystem publication. All first-publication
methods use this same path; both Rust adapters forward render and preflight
without giving up their lookup source.

Resolved appearance contains no font environment, text memo or directional Plot
owner. Each operation owns one text service shared by root and child appearances.
Measurement borrows that service through short-lived requests carrying the current
projection and trial inputs. Existing appearance-copy boundaries, font admission
before memo lookup, trial memo bypass and guide measurement reuse remain unchanged.

Authored readers and canonical configuration validation borrow PlotDescription
directly. Source-only checks read the native typed columns without an operation
data view. They retain each caller's original diagnostic-row mapping and perform
complete strict reads before whitespace normalization.

Selected interior and chrome plans own their draw operands, layer names and paint;
they do not retain working Plot arrays or measurement contexts for capture. The
capture coordinator reads source/route checks at their original draw sites, then
draws marks and annotations directly from their selected payloads. It does not
reenter body measurement or find producer text by owner/source lookup. Standalone
and facet prose retain their interleaved source-check/draw order; Canvas prose
continues drawing its retained requests without a new whole-owner validation pass.

Frozen roots retain only their request, accepted size and final commands, not the
preparation owner. Selected text shares its immutable content and pure fit metadata
without retaining text analysis. SVG storage and publication share the complete
materialized candidate font file/face registry, not the discovery index, open
source locators, a font service or operation. Unmatched files have no retained
full-file snapshot. Glyph
identity, metrics and outline checks remain at outlining; freezing does not add an
earlier check or filter the registry to used faces. Final storage reservation stays
after sealing and before finalization, and preparation is released before final
Null validation.

Terminal Plot/Canvas calls borrow the owner, render one canonical scene through
one balanced concrete lifecycle, publish one file and return Output. Canvas uses
one begin/end for all panels. Scientific marks use their panel clip; required
layout ink remains separately contained. Each call is a new render operation, not
implicit reuse of an earlier Output, and failure does not consume configuration.
Frozen replay does not measure, shape,
format, prepare statistics, reread sources, change domains or choose layout again.

Output owns a shared immutable scene. Clone and borrowed publications retain that
same scene, returning a shared output handle for chaining; conversion/I/O failure
leaves the original Output usable. No SVG text mode or PNG option is stored.
Chained calls are independent same-scene publications, not one multi-file
transaction. A failed later publication leaves earlier successes.

`Output::text_metrics(impl Into<TextTarget>)` reads native text from this
same accepted scene. Capture binds each layout text slot to the exact owner
of its native paint batch, including slots with no paint. Root Plot (including
facets), Canvas and embedded Plot prose use their own title, subtitle and
caption slots. Canvas header and row-title commands bind to the declared
starting column or row. Layout reports retain their separate declaration
ordinals. A text panel has a body slot and, only for an authored title, a
separate title slot in the same panel node and paint batch. Direct `Text`
has no title occurrence, even a hidden one. Neither a descendant nor an
independently placed source supplies missing slots, even when borrowing a
reservation.
A native composition keeps the base's layout and declaration
identities, original viewport clip and actual page translation; a flat
image has no native text targets.

`Output::text_outline`, `text_outline_with`, `text_outline_in`,
`text_outline_in_with` and their `*_with_operation` counterparts share
this same target and panel resolution, returning one reusable `Path2D`
(`FillRule::NonZero`) directly from the frozen command, retained font
bytes, frozen path start frame and active clip scopes without reflow,
reprojection, font rediscovery, cmap lookup or full-scene SVG readback.
Each frozen glyph occurrence, math rule, continuous decoration and inline
vector image is intersected with the native viewport, rectangular and
path clip scopes (under each clip's actual fill rule), text clip, per-line
travel clip and per-unit clip, then unioned in one exact planar region pass to
preserve true quadratic/cubic Bézier curves, counters and outer
orientation with zero internal seams. Transparent paint and zero-opacity
ancestor groups still yield their repaintable outline; occluding objects
are not subtracted and auxiliary mask bounding boxes are never used as
hard clips. Font outlining and embedding permissions remain independent
contracts. Extraction never mutates or invalidates the frozen `Output`.
Hidden, whitespace-only, phantom or clipped-to-empty targets return an
empty `Path2D`.

Full Recipe [path inputs](09_DATA_ADAPTERS.md#path-commands) select these
same frozen layout slots or element occurrences. Resolve the optional panel and any scale owner
against the source's accepted layout, within the caller's operation.
There is no fallback to a matching string, another panel, a paint ordinal
or a newly evaluated label. A missing slot is an error, distinct from a
known empty outline.

For each selected `FormulaBox`, consume only the closed asset and its
retained outline result. Use the foreign SVG device's offline geometry,
including resolved `use` instances, groups, transforms and frozen foreign
glyphs. Expand dashes and strokes in SVG user space before nonuniform
scaling. Interpret each fill and clip child under its own winding rule;
union clip siblings and intersect nested clips and image viewports.
The resulting solid participates in the same final region union as
native glyphs. Paint opacity does not erase repaintable geometry.

Inspect the source before device normalization can discard unsupported
content. Raster sources (including embedded bitmaps), filters, masks,
unsupported paint servers or vector effects, and unavailable frozen
outlines fail with the offending line, fragment, asset kind and reason.
Never substitute the viewport, ink bounds, pixels or alt text.

`Text::outline()` and `Text::outline_with` freeze the standalone selection
defined in `05_LAYOUT_SYSTEM.md` and use the same glyph, rule, permission,
fragment diagnostic and region union logic. There is no page or clip scope.
Use `Output::text_outline` for a particular placed and clipped result.

Axis text belongs to the selected scientific axis and its actual panel.
Capture the effective title after local overrides, fitting and placement.
The facet grid owns its shared pair independently of any cell titles.
Secondary and floating axes bind to the final, possibly clamped command;
their other text and unrelated guides sharing the batch cannot supply a
missing title. Suppressed title text retains its slot without font admission.

Bind tick labels by source slot before filtering visible plans or shuffling
screen order. Keep the original temporal input slot through integer projection;
never match a rounded coordinate or a formatted string. Matrix axes belong to
the actual variable-pair cell. Numeric explanations and time context notes use
the selected set, never a probe. Queries reuse the frozen commands without
calling a locator, formatter or label callback, or changing pick owners.

Legend text binds the final translated operand to its descriptor section
and role within the consuming paint owner. Keep hidden slots without paint,
geometry or font admission. Local contributors do not own copies of shared
commands. Never derive membership from displayed aliases, column flow,
key paint count or the number of surviving labels.

`TextTarget::Element(reference)`, an owned `ElementRef` and `&ElementRef`
select the same declaration. Use the winning native element registry's
birth identity, occurrence and original member spans. A text leaf includes
an authored `Element::text` inside a group and a [path label](05_LAYOUT_SYSTEM.md#path-labels).
The `PathText` leaf owns one frozen text command per placement including the unit
placements defined in `05_LAYOUT_SYSTEM.md`. Freeze the selected size and
complete or explicitly abbreviated display before capture. Preserve
the original source and reading, including alt text. Place the selected
display's full advance, including spaces and any marker. For continuation
or explicit `line_parts` on either kind of guide, freeze all selected
lines at the member's selected size in that same command. Keep the logical
line order and actual part identities, including empty lines, even when
the assignments are out of order or repeated. An abbreviated label has
one original/synthetic display map across all its lines. For `line_parts`
retain each mandatory separator and the original base direction of each
paragraph, even when the first strong character was omitted. Only the
final display participates in distinctness and stroke gaps. A terminal
Hide retains the hidden occurrence but no prefix, placement or gap.
Per-line stroke gaps belong to the referenced member; they do not split
the label or duplicate its description. Index each run, object and
decoration by its own line and local frame relative
to the common pivot. End decorations at each break. Keep a single member,
source and description in reading order. For repeated labels this unit
of ownership is one original group in its actual panel and installation.
Repeated `line_parts` placements may share shaped text. Freeze each
group's own edited lines, part identities and directed frames together
under that group, including repeated visits to a part. One selected block
size governs every mandatory line of the member. A spatial Hide retains
one hidden occurrence and no prefix, command or stroke reservation.
Uniform selection shares a size, not the selected lines, placements or
stroke reservations. Metrics, bounds, picking,
extraction and publication consume those frames without reflow.

A terminal travel clip belongs to one line of the command, relative to
the common rounded pivot. For `line_parts` retain the full original pens
in logical order at the selected floor, including blank assignments.
Clip only overlong lines, even where a fitting line visits the same part
or page points. Freeze a strip for straight travel or
visit-local masks for rigid units on a bend, together with continuous
bands cut at their displaced stations.
For a clipped loop freeze the placements and cuts derived from both
one-sided frames of the alignment-selected turn. Replay does not wrap
overflow onto the guide.
The same mask follows each unit's glyphs, rules and images in visual
and logical order. Use those cuts for both SVG modes, raster replay,
picking, visible bounds and frozen extraction. An empty intersection
retains the placement and owner.
Reserve only the occupied travel plus padding. A fit-hidden occurrence retains hidden metrics
under the original selection and contributes no command. Its guide and glyphs do not
create observations or additional pick owners. Collision bounds, picking,
ink, replay and publication use those same placements. Selectable SVG
orders positioned tokens by logical source and emits the label description
once. A connected group split across styled text nodes cannot preserve
joining in that mode; reject that export alone. The same output can replay
its shaped outlines, rules and graphics without remeasuring the guide.
Retain each continuous prose decoration as a closed nonzero fill relative
to the command pivot. Both SVG modes and raster replay paint it once.
Clipping, extraction and picking consume that geometry; the hole in a
closed band has no ink. Rules within a math box retain the box transform.

Apply [path-label gaps](05_LAYOUT_SYSTEM.md#path-label-stroke-gaps) to the
carrier stroke before capturing draw operations. For offset labels use
the union mapped back to the original traversal `P` for both solid cuts
and dash windows. The offset baseline `Q` never replaces the stroke or
determines its dash phase. Keep the carrier fill on the original projected
path and arrows at the original tips, under the original clips and
compositing scopes. For independent records apply the effective member
paint and preserve row order. The uncut arc fill, every retained stroke
operation and both arrows belong to the original row for extraction and
picking. Even a fully reserved arm keeps its original arrow. On a Data
connector use the one-sided derivative at the original projected endpoint,
never a tessellation chord or gap edge.

Emit the placed label under its ordinary clip stack, including edited
`DataClip::Path` scopes on the leaf, enclosing Groups and layer. Intersect
them with active outer scopes, preserving each path's fill rule. These
clips do not transfer to the carrier. Use the same clipped marks for
SVG, PNG, picking, frozen extraction and placed text metrics. An empty
intersection leaves a placed command with no visible ink or pick hit.

Use the same effective `PathEffect` list as ordinary drawing. An empty
list acts as one `Normal`; an explicit list draws only its stated passes.
Resolve each pass against the **uncut** member. Preserve pass-major
collection order, the original scientific operation order, and the
placement of each member's fills and arrowheads. Do not apply an effect
to a retained fragment or to a stroke expanded into a fill.

For a live reservation, check the resolved pens of the entire effect list
on that member or connector. Require positive width and a nontransparent
main or complementary paint in at least one pass. Count a shadow only if
it strokes the original geometry. Neither an unused base stroke nor ink
from another row, arrowhead or installation qualifies. Make this check
before geometric suppression: the stroke need not leave any retained ink.

For `Normal` interrupt the base stroke. For `Stroke` and `Paint` interrupt
their own strokes, even when they replace an absent base pen. Keep each
fill on the complete shifted geometry, including when the entire stroke
is reserved. A `Shadow` uses its ordinary silhouette: the base stroke's
width, caps, joins and main dash clock in the shadow color, with no
second dash paint. Apply translucent shadow alpha once to a combined
fill and stroke. Preserve the outer clip and compositing scopes.

Map the same source occurrences and fractions onto every pass. Apply
its CSS offset to geometry before device rounding, preserving the
original start of each dash clock. Anchor object gradients to the full
shifted path; keep coordinate paints and pattern origins in their
ordinary frames. Apply stroke support and precision checks to the
actual pens used by that pass. Picking and frozen extraction consume
these same operations under the original member.

For solid native strokes keep each original butt, round or square cap
and the effective join and miter limit. A new endpoint is always flat.
When one cap suffices, retain a native stroke. Otherwise expand the
retained spans on the serialized vector coordinates, painting a single
nonzero fill per original stroke so that translucent crossings receive
its alpha once. Include untouched contours in that same operation,
even when absent from the visible text index. An isolated move has no
ink. A zero-length drawn contour keeps its original cap geometry;
duplicate vertices within a span add no caps. Never create a dot for a
fully covered contour.

For native polylines apply cuts in the original route's paint slot after
resolving representative color, width and group stroke edits. Every
fragment keeps that route's dash origin and pick and extraction owner.
Anonymous buckets retain their ordinary ink and declaration owner. Only
repetition assigns the carrier's group key to the label's own metrics,
pick target and frozen text. An explicit group selection still emits one
unselected label.

For primary and installed scientific Line and LinePath, merge cuts on
each continuous route before intersecting them with the original drawing
operations. Use vertex occurrence and edge fraction, preserving both
copies of a shared vertex. A cut exactly at an operation boundary also
removes the adjoining projecting cap. Use the original `draw_line`
coordinate and width quantization (including Y inversion order), or
the effective edited vector path when drawn as a vector. Retain the
effective cap, join and miter limit; use flat ends at cuts. Emit the
retained outlines together as one nonzero fill per paint per operation,
including for translucent paint. Keep its original order, group, clip,
compositing, pick and extraction owners. Omit fully covered strokes.
Do not cut markers, bands or observation labels, or change domains or
legends.

For native and scientific strokes, use the effective resolved paint of
the original operation for each pass. A solid color, a linear or radial
gradient, a hatch, or a tile may paint either pass. Preserve the resolved
coordinates, stops, spread, pattern origin, transform and prepared tile
contents. Do not repeat material preparation per label or dash. Edits
that leave the pattern inherited retain its gap paint and bind its
lengths and phase at the final width before reserving either pass.

Freeze an element tile as ordered local vector paths with their fills,
strokes and dash gaps. The cell supplies its own clip. Skip hidden branches.
If a visible child requires content the path list cannot represent (including
live text, embedded images or child clip scopes), fail rendering before
publication, even when other paths have already been collected. This applies
to nested paints and scientific marks as well as authored elements. A caller
may supply positioned text outlines as paths or use an image tile directly.

For an object gradient use the tight unstroked bounds of **all** contours
in the original serialized operation, including removed legs, Bézier
extrema and fully reserved contours. Exclude caps, joins, stroke width,
arrowheads and clips. Map the original gradient through its own matrix,
then scale by this box's width and height and translate by its top left.
Use that user-space matrix even for an expanded fill or a single surviving
dash. Do not change the radial circle or focal coordinates. Frozen placement
translates the resulting paint along with the geometry.

A zero width or height suppresses just that object-gradient pass, even
if the retained outline has area. Diagnose a single stop on such a box:
the rasterizer resolves it to a color before the box check, unlike picking.
Reject a noninvertible or unrepresentable frame and device collapse of a
positive box. Coordinate gradients, hatches and tiles need no object box.

For native and scientific strokes with `LinePattern::gap_paint`, resolve
the original dash cycle and phase at the final effective width. Rotate
that cycle left by one entry and subtract the first entry from the phase
modulo the period, exactly as for uncut output. Paint this complementary
pass with butt caps, the original join and miter limit, then paint the
main pass with its own caps. Intersect
each pass separately with the same retained travel. Never derive a
complement from a modified sequence or let the device add a second
gap paint to the result.

Apply each paint's alpha once across all contours of its original pass;
the paints may overlap under projecting caps or at crossings. Preserve
the surrounding clip, opacity and blend around both passes. Keep the
original fill before them and arrows after them, under the same member
identity. Skip invisible passes. Apply device phase and capacity checks
independently to each emitted dash plan.

For scientific dashes and outlined native dashes use the effective
pattern, width, units and initial phase of the uncut stroke. Walk
each original operation from its own first painted coordinate, consuming
the initial offset once. Continue through vertices, off-panel prefixes,
spaces and reservations. Intersect each on interval with the retained
travel. An original end exactly touching a cut becomes flat;
an on interval consumed up to its boundary leaves no dot. Preserve a
genuine zero-length on entry only outside the closed reservations and
before the end of the operation. Butt dots have no ink. Round dots are
disks. Reject oblique square dots when the device's upright square and
the original oriented pick disagree. A cut inside a space
creates no new ink. Compare contacts along the same traversal at vector
precision, never by coincident image position.

Before expansion check the uncut operation's dash-pair demand against
the raster device capacity, including its single-precision estimate.
Check cancellation even while traversing suppressed intervals. Reject
unrepresentable phases, lost device progress, conflicting terminal
on intervals or accumulated station disagreement beyond one CSS
coordinate quantum (1/1024 px). The retained outline is shared by
SVG, PNG, exact picks and frozen replay. Antialiasing at a round
boundary need not be byte-identical to stroking the original path.

Preserve joins within retained spans and reuse the original paint
commands on uncut runs. For solid strokes retain native
affine Bézier subcurves. Emit restricted directed arcs as tolerance-controlled
cubics on unbroken affine maps. Where native projection uses chords on
nonlinear or broken axes, retain the original interior vertices in source
parameter order and evaluate new cuts on the continuous branch, without
retessellating the rest of the run. For a proven straight image use the
exact CSS line station: its source parameter can have nonuniform speed.

`visible_only` changes the domain of placement, not the carrier operand.
An entry into the panel does not start a new pen. Keep the original ink
outside the panel, including the figure-bounded prefix of an infinite
arm. Map each cut to the corresponding one-sided trace before taking
the union. A panel run crossing the original seam can contribute two
intervals on the same closed pen.

When a closed solid's seam survives, emit the retained suffix
and prefix as one open run. Traverse the actual closing edge and turn
through the original join; neither insert a cap at the seam nor close
the run with a chord. Preserve `Close` on untouched contours.

Each native `MoveTo` starts at the original dash phase, including a
re-entry after an axis break. A retained tail and head joined through
an old closing seam share one origin at the tail's re-entry. Neither
the old seam nor a source subdivision resets the pattern. When emitting
separate open dashed polyline spans, use the original CSS dash offset
plus each span's start station `s` from that origin modulo the cycle.

For native polylines with projecting dash caps, spatial paint, two colors
or translucent paint, expand all surviving contours together, including
untouched siblings, into one nonzero fill per paint. Start each clock
at its own original move. Count
dash pairs across those contours before expansion, rounding the aggregate
up once. Zero-travel contours consume no dashes and paint no dots.
When the initial and terminal on spans meet through a real closing edge,
retain the original join and miter limit. A reservation touching either
copy of that seam also flattens the other copy. Coincident open ends
remain independent.

Require lines on the actual vector operand for this expansion. Locate
cuts on a projected chord mesh by original trace and knot parameter,
then walk the rounded vertices, including the off-panel prefix and
closing edge. Never run this clock on label arc length. For round or
square dash caps reject a partially reserved contour containing quadratic
or cubic commands, including expanded arcs. The native sequence applies
the same cap at every dash end, and geometric splitting changes device
flattening. Drop fully covered contours and keep unselected curved
siblings as native strokes at their original phase.

For spatial, translucent or two-color butt dashes containing actual curves,
keep each move's complete operand and apply the one-pass sequence below to each
partially reserved run. Untouched runs retain their original dash pattern.
If only one operand survives, use its original stroke alpha directly.
When multiple operands represent one translucent stroke (including a
native curve alongside an outlined polyline), paint them in the original
opaque colors inside one isolated normal group with the stroke alpha.
For a gradient with uniform stop alpha, make only the stops opaque and
keep their common alpha on that group. Reject varying stop alpha, hatches
and tiles when one pass needs multiple operands: group opacity cannot
express spatial coverage and repeated paints would compound at crossings.
Do not include fill, arrowheads or another member in this group. Preserve
outer opacity, blend and clipping independently. Record both group
boundaries with the same pick and extraction owner as its paths.

For a cut opaque butt-dashed run that is closed, contains curves or has panel
reservations, keep its original `MoveTo`, Béziers, arc expansion,
connectors and any `Close`.
This retains the join when the original terminal and initial dashes
meet across an unreserved seam. A source line under nonlinear projection
follows the curved rule unless its straight image is established. Keep
the complete native chord sequence for such curves, even if only a
single chord was needed.

Measure dash travel from the actual pen origin through any off-panel
prefix. This requires a length bound, not a text tangent. Near an
isolated stationary point bound the remaining contribution by interval
speed times parameter width. Reject an uncertifiable phase.

Use one dash sequence on that run alone. Intersect the original on
windows (including the initial offset) with the complement of the union
of measured CSS gaps on `P`, never cumulative chord lengths. Extend the
sequence past the control polygon and the measured part so it cannot
repeat within the traversal. A terminal gap stays off through the end;
omit a wholly reserved stroke.

Stations are CSS distances, not promises that a device will invert
distance to the same curve parameter as the text engine. Raster output
measures flattened chords at the requested scale. Even removing an exact
number of periods geometrically can shift every subsequent dash. Preserve
the device's original additions at uncut boundaries, including when a
gap ends within a dash. A blank may be divided by zero-width butt runs
without changing its CSS length. Require the original raster station
exactly after a split; fail explicitly if the native arithmetic cannot
preserve phase or make progress. Never remeasure a label per device.

Before expanding a one-pass dash plan, check the native dash capacity
(`BudgetResource::RasterDashes`, currently 1,000,000 estimated pairs per
stroke). Use `ceil(length × pairs / period)` with the measured CSS length
and resolved cycle, and check the emitted cycle in raster precision.
Keep generation cancellable. This is a local stroke limit, not a sum
across separate strokes, labels or panels.

The resulting fragments belong to the carrier in
SVG, raster output, picking and frozen extraction. No background patch or
new pick owner represents a gap. For frozen extents intersect retained
open linear runs with the clip before taking their union. For curves
and closed contours clip the same stroke outlines used by picking, run
by run for butt dashes. Include the closing edge and the join where
the final and initial runs meet. Clip compound fills under the original
winding rule so a rectangle inside a hole contributes no fill ink.
Zero-width butt runs have no ink; combine adjacent spaces
before curve inversion to avoid spurious tangents. A rectangular clip
entirely within the cleared span yields empty stroke ink; a terminal
off-dash does not extend the visible stroke.

For explicit group repetition, query the **label** leaf or its unambiguous
layer with `.group(key)`. Report the carrier's original connection dimensions
and keys on that declaration. Freeze each panel's actual members, including
hidden sizes and fully clipped placements. A visible member's command span
owns its metrics, pick reference and extracted ink under the original scopes.
Without a key, report competing groups; if a key occurs in multiple panels,
use `text_metrics_in` with the actual `PanelPath`. The member accepts local
visibility and fixed text edits (content, style and compatible layout);
the declaration owns clipping, compositing and path instructions. Repetition
introduces no observations, positional slots or scientific member kinds.

A layer is shorthand only for one text declaration across its whole Group
tree; even a hidden sibling counts. Only the repeated leaf and an eligible
layer shorthand own the label's connection keys. Neither a containing Group
nor an ordinary sibling acquires them. Recheck shorthand on the frozen layer
before extracting a member of a surviving child. Never infer identity
from draw order, name, spelling, position or an extracted fragment.
Foreign, removed or reattached declarations and non-text targets fail.
Only the native base of a composition supplies declaration identities.

For an element outline in a Recipe, first resolve the portable address
to one declaration in that base's winning registry. Retain its actual
installation, row revision and group domain. Occurrences of the same
declaration can be narrowed by the original member and panel; distinct
installations cannot substitute for each other. Use the native text
lookup even for metadata-only declarations and children that cannot be
extracted as independent painted fragments. Apply the base's clip and
composition origin exactly as for a direct `Output::text_outline` query.

Scatter `labels_at` binds the actual `DataLabel` child and its owning
layer to the same original row slots and optional source IDs. Ordinary
Line supplemental points own their `labels_at` and literal `labels` text
directly on the supplemental layer. Select by that layer's original slot;
the primary Line's IDs never identify supplemental observations. A point
without a label is not a text placement. Neither hue order nor facet or
window filtering renumbers rows. Visibility suppression retains the key
without emitting a label; excluded windows and null inputs have no label.

Heatmap `display_mask` is a strict, non-null Boolean column in original
record order. A true slot contributes no fill, outline, cross, text, local or
shared missing key, guide sample, automatic color training sample or pick.
Keep its original fill, ID, highlight, levels and cell position. Validate all
records, including duplicates, active triangles, finite numbers and the
normalization's input domain, before display filtering. A missing record
has no mask slot. An entirely hidden panel can use an exact or a shared
color domain; it cannot infer a local range from an empty population.

An optional `annotation_values` column supplies nullable numbers or literal
strings. Only visible cells with a valid fill and a non-null annotation
contribute labels. Apply the cell formatter to the complete set of eligible
numbers, preserving the annotation's own value and the cell's identity.
Literal strings bypass numeric formatting. Changing the source leaves
visibility and format unchanged. Clearing it restores fill labels.
A merged row must be entirely missing before display filtering, without
highlights. Draw its missing background in separate contiguous visible
runs; measure and place the text once in the widest run, breaking ties by
display order. A completely hidden row contributes no text requirement.

Heatmap `DataLabel` uses `MemberKey::cell(row, column)` or its original
observation slot / source ID. Explicit triangular reordering can transpose
a cell for display; the input pair still identifies its label and body.
A merged null row is one `MissingRow` text
member under `MemberKey::level(row)`, independent of its polygon and the
number of missing cells. Neither the merged row nor a missing cell supplies
a value label. Waterfall `DataLabel` uses `MemberKey::level("base")` and
`MemberKey::level("terminal")` (fixed total slots 0 and 1). Eligibility,
reversal, shelf assignment, visibility and authored names never renumber
them. Staged series have only terminal labels, each in slot 1 with its
own original series group key. The displayed series prefix is a plain
sibling of the authored terminal name. Reference lines use the same
slots and groups. An ineligible total has no placement. Estimate `DataLabel` and
`StatusLabel` select distinct occurrences by original observation.
Preserve scientific member keys even for hidden occurrences.

The `Significance` child selects both attached labels and pairwise bracket
labels by `MemberKey::index([i])`, the zero-based original position in
`get_significance()` before facet restriction and shelf assignment. A
Coefficient attachment also retains its observation slot and source ID.
Pairwise labels share the text operand of the final bracket command in its
own paint batch. They do not inherit the primary mark clip or create an
independently extractable fragment.

Capture shares the canonical text command used for publication, including a
command whose clip suppresses all paint. Hidden text retains its effective
size and identity without emitting a command. No second plan, shaping, font
discovery, source lookup, publication parsing or picking pass is involved.
A clip crossing a glyph may require its outline from the same frozen face.
Queries neither change publication nor add layout-report nodes or paint
boundaries. See
[placed text metrics](05_LAYOUT_SYSTEM.md#placed-text-metrics) for coordinates.

`save_with`, `encode` and `write_to` select the same actual device and options
as the named SVG, PNG and PDF terminals. A direct Plot or Canvas call freezes once
within the publication operation. Output and Composite calls reuse their
complete frozen scenes. File and stream success return the full Output;
encoding returns immutable owned bytes. Native SVG bytes and the successful
outline cache share their allocations across repeated encoded reads.

The omitted PNG sizing state belongs to Format until the receiver resolves
it. A flat-base Composite defaults to source sampling; a native-base
Composite, Plot, Canvas and ordinary Output default to 300 DPI. An explicit
PngOptions value, including its default constructor, retains its explicit
sizing and compression. Incompatible device options fail before publication.

Stream writes begin only after the complete artifact is derived. Short writes
advance by the actual accepted count. Interrupted Rust writes are retried;
a nonempty zero write or a nonblocking None result fails. The renderer does
not close, seek, truncate or flush an application-owned stream. Failures
before any transfer preserve the original cause. After a possible transfer,
OperationFailure records the confirmed byte prefix and whether the failed
host call may have written more. Original host exceptions remain the cause.
Retrying a frozen Output uses the same scene with a new or safely reset
destination.

## Fonts And Determinism

Native plot text uses only installed system fonts, through typed role stacks.
There is no download, bundled-font recovery or project asset cache.
Operation-local canonical discovery/matching, same immutable bytes, used-role
census, Unicode16 text behavior and base-plus-mark fallback are specified by
layout. Missing visible coverage, invalid selected metrics or selected-face
shaping failure is fatal; layout cannot select a different font to fit.
Each operation fixes its family metadata index once. Before a new font pair is
published, all files contributing matching candidates acquire complete immutable
bytes and SHA identities and undergo face capability admission. Observable source
or consumed-metadata changes between indexing and that first complete snapshot
are fatal, not permission to update the index or recover with another path.
This does not promise an operation-start snapshot of unconsumed glyph payloads.

Identical validated inputs/options/dependency versions and generation-font
environment give deterministic scene decisions. Do not promise bytes across
renderer revisions, hosts or font environments. Outlined SVG/PNG consume retained
generation glyphs; preserve-text SVG remains viewer-font/shaping-dependent.

## Output Conversion

Outlined SVG, preserve-text SVG and PNG are unconditional first-party capabilities.
`svg` converts every text element to vector paths using retained glyph identities
and same-byte face sources, then verifies no text remains. It needs no viewer
fonts but loses selectable/searchable/editable text. `svg_preserve_text` keeps
canonical accessible text, selected line structure and validated CSS stack,
without embedding fonts. Conversion never relayouts or changes the scene.

Plot and Canvas headings and captions, TextPanel titles and bodies, Canvas
headers, row titles, axis titles, guide titles, authored legend labels,
panel notes, fully-null heatmap row annotations, Waterfall totals,
numeric explanations, exact tick labels and authored text elements
freeze the selected runs, mathematical boxes, decorations and rules.
Preserve-text SVG emits positioned text in logical order for representable
tokens; fraction bars and other rules stay geometry. Each block carries its
logical reading once, with explicit descriptions replacing the corresponding
subtrees. A description is not selectable body text. A multi-part glyph
assembly cannot be replayed as repeated copies of its base character. Reject
that preserve-text request before publication, identifying the construction
and token. The same Output remains usable for outlined SVG and PNG.

Direct placement of a text element on an existing Output prepares its
declaration in the placement operation. A frozen fragment reuses its selected
fonts and geometry. Both retain the visible runs and rules under the effective
transform, clip and group opacity. Picking a painted rule identifies its owning
element and member. Only an empty literal template reads a layer text column;
an empty string projection of a structured declaration is not a template.

PNG normalizes the outlined native scene with usvg and samples geometric
coverage with tiny-skia. Its original binary64 opacity operands remain attached
to the normalized paint identities, independently of usvg's binary32 opacity
fields; the frozen outlined bytes are unchanged. Tile-local premultiplied
binary64 source-over compositing applies those operands before final straight RGBA8
sampling; no per-mark byte alpha is introduced. Isolated groups composite
their children first, then apply group opacity and clipping once. Final
channels use nearest/ties-to-even rounding. `png` uses 300 DPI and
Balanced compression; `png_preview` uses source sampling, Balanced and
no physical-density metadata; `png_with_options` uses its call's exact sizing/
compression. Output width/height remain canonical, not the raster target.
Source, Scale and DPI round each exact mathematical CSS length times the represented
binary64 requested scale or DPI/96 to nearest positive pixel, with half-pixel ties
rounded upward. DPI metadata uses the exact 127/5000-meter inch conversion.
Width and Height retain the specified integer axis and ceil the companion axis
using the exact original aspect ratio. Physical SVG roots retain authored unit
lengths and the binary64 CSS viewBox. Raster conversion uses the same frozen page
geometry, never an integer-rounded CSS root.
Python uses `svg(path, *, preserve_text=False)` and
`png(path, *, dpi=None, width=None, height=None, scale=None, compression="balanced")`
on Plot, Canvas and Output. Explicit sizing arguments are mutually exclusive;
omitting all of them selects 300 DPI, and `scale=1` selects canonical sampling
without density metadata. `png_preview(path)` remains the source-size shortcut.
Fixed local assets can contribute raster image elements to canonical SVG.
They use sealed source resources and the fixed sizing rules in the layout contract.
### Vector publication and print sheets

SVG, SVGZ, PDF, PGF and PGF bundles accept `graphics="mixed"` or `"vector_only"` and a positive
finite `raster_dpi`. Strict vector delivery rejects a painted bitmap with
the page and layer before writing any bytes. Explicit local DPI implies
mixed graphics and conflicts with strict delivery. For a deferred pixel
field, sample the frozen field at the final lengths of its two local axes.
A 96 by 48 CSS pixel field at 192 DPI yields 192 by 96 samples, independent
of the surrounding paper. Supplied photographs keep their original sample
dimensions. SVG, SVGZ, PDF, PGF and PGF bundles default to mixed delivery at 300 DPI. A preview
retained for layout does not determine the publication resolution. Changing
the sampling of a deferred field leaves the rest of the drawing unchanged.

The PDF device consumes the native paint sequence, with outlined glyphs by
default and an independent graphics state for each isolated group. It keeps axial
and radial gradients as native shadings. Object-relative gradients derive
from the unstroked bounds; user-space gradients retain the original axes.
A colour jump uses adjacent intervals with distinct limits at a shared stop.
Keep every stop boundary and jump, including single trailing intervals and
reflected periods. Dense stop sequences use nested Type 3 stitching functions
with at most 256 sub-functions per function; every `/Functions`, `/Bounds` and
`/Encode` array stays within the 8191-entry PDF limit. Each `/Encode` pair
maps to the exact raw domain endpoints of its sub-function at binary64
precision, and the colour and alpha shadings keep identical groupings and
boundaries. Reject genuinely unrepresentable operands and unsupported
spread-period ranges before writing bytes.
Variable opacity uses a separate grayscale soft mask. Hatches and tile paints
use a native repeating pattern with its own resources and cell clip.
Element opacity applies once to the union of its fill and stroke. Group
opacity applies once to its assembled children. The same nested scopes
govern vector replay and hit testing. A hidden branch contributes no ink.
A tile
containing an effective bitmap is subject to the same strict checks as a
standalone placement. For a patterned stroke, test the painted dash runs
against the export region and clips, preserving the device's pen transform.
If a deferred field could become visible between transparent preview samples,
strict admission uses its frozen samples and colour scale. An external sealed
SVG asset currently requires local sampling in PDF. Strict PDF delivery
rejects such a visible placement before writing the document.

PDF `MediaBox` and
`CropBox`, the CSS-to-point transform, and the effective clip derive from
one `PointFrame`. One inch is 72 points. Compute physical page dimensions
from the original measured length and unit before rounding. Keep binary64
precision when writing PDF operands, including in Form XObjects. Reject
unrepresentable pages before delivery. The PDF 1.7 device uses a default
user unit of one point with sides between 3 and 14,400 points.

`Pages` takes a snapshot when each figure is added. An existing Output
retains its prepared scene. Occurrences keep order, repetitions and
individual dimensions. The same PDF job is available as owned bytes, one
stream, or one file. An application device can inspect every occurrence
through `PublicationJob` before `begin`. `PageInfo` offers the same point
frame during preflight and page drawing. A device that owns only a
borrowed current page does not accept a book, including a one-page book.

### PDF text and navigation

`PdfText::Outline` draws each glyph as a path. `PdfText::Embedded` emits
visible text operators at the frozen glyph positions, with an embedded
font program and a Unicode map. No auxiliary text layer is added.
A subset is shared only for the same file digest, collection index and
frozen variation coordinates. Family, style and weight ranking still
select the physical face. On a face with a `wght` axis, freeze the
requested weight (400, 600 or 700) clamped to its range. Other axes use
their defaults in that file. `PublicationFont::weight_axis()` reports
the selected coordinate. Shaping, metrics, outlines and PDF use this
same instance. Publication never discovers a replacement or reshapes
the text.

Variable TrueType and variable CFF2 faces with complete instance data
produce static TrueType subsets, including at the default location.
The retained `fvar` axes must be readable. Variable TrueType needs
`gvar` for its outlines. CFF2 needs `HVAR` for horizontal advances.
Font permissions apply to the retained file and selected face before
conversion. Only a permitted standalone static TrueType face can be
embedded whole when subsetting is forbidden.

Use the actual UTF-8 shaping buffer, byte span, monotone clusters and
resolved level of each selected run. Within one line and compatible
paint scope, publish runs in logical order at their frozen positions.
Keep the source scalars of each cluster in logical order in `ToUnicode`
and `ActualText`, including ligatures, combining marks and explicit
directional isolates. Never reverse replacement text to compensate for
a reader's bidi pass. Publication does not insert directional controls
or change the visible order of signs, numbers or units.

`ReversedChars` reverses character codes within each show string, not
the order of strings (ISO 32000-1 §14.8.2.3.3). A simple RTL word may
use one reversed string when each code represents one scalar and
nominal advances reproduce the frozen origins exactly. Keep word
boundaries outside the word. In a mixed `TJ` array under this tag,
other strings must be single codes for single scalars. Each adjustment
uses the font width and the difference between frozen origins. Use
logical cluster order with explicit positioning when the word needs
other adjustments, multiple encodings or a complex cluster.

Use `ActualText` once for a multi-glyph cluster. An LTR cluster's
replacement may include its following source space to preserve the word
boundary after combining marks. A displaced sign or trailing degree
sign painted with its digits may use a single replacement for that
value in source order. Do not replace the surrounding phrase or nest
replacement spans. Compatible multi-word LTR text and an RTL label
can share a positioned array to preserve individual selection bounds.
A separated LTR prefix before a final RTL embedding can use a Form
XObject with a local baseline origin. Its invocation inherits the
paint and clip and stays in reading order. Consumers must honor
replacement spans and the per-string direction when extracting text.
Readers that infer bidi order or line breaks from geometry can return
different text.

A substitution need not have a one-to-one character map.
A cluster without independently mapped components owns its text once.
A complete OpenType MATH assembly retains every visible part and maps
once to its original scalar, including when the selected display glyph
was mirrored. Neither accessibility descriptions nor source markup
supply extra selectable characters.

Invalid or incomplete source spans, broken assemblies, reordering across
incompatible paint scopes, missing or inconsistent variation data,
unsupported outlines and prohibited embedding fail before delivery.
The diagnostic identifies the page and affected text. No font substitution
or fallback to outlines is implicit. A tagged document retains semantic
labels as structure titles where replacing embedded text would repeat a
label for each marked span. Reader support for marked content, bidi and
geometry-based word or line breaks varies.

A `Pages` bookmark has a zero-based page index and an authored `Text`.
The index selects an occurrence even if the same frozen figure appears
more than once. The PDF outline preserves insertion order and can have
several entries with the same destination. Its Unicode titles use the
current logical text, including applicable mathematical descriptions.
A bookmark does not require embedded fonts or document properties.
A device must explicitly support bookmarks to receive a book with entries.
In Rust, `book.clone().clear_bookmarks()` keeps the original book intact.
Python's `book.clear_bookmarks()` mutates and returns that book.

### Reading order and labelled graphics

A plot, overlay or canvas can carry an authored `alt_text` declaration.
It has no ink and takes no layout space. `Output::accessibility()` and
`PublicationPage::accessibility()` expose one frozen `AccessibilityReport`.
Indices identify occurrences within this report. Starting at `root()`,
follow `children()` for reading order. Repeated panels or placements have
separate subtrees. For a table, `cell_headers()` resolves the real row and
column headers, including spans.

Each `PublicationPage::item_node(i)` associates an actual painted mark
with its owner, when it has one. Scopes and decorative paint may have none.
Read `issue()` for known gaps, such as a picture without a description.
Series can represent many scatter markers with one node. Their summaries
describe requested statistics and result domains; they do not reconstruct
individual observations.

For SVG and SVGZ, logical headings and descriptions become escaped
`title` and `desc` elements with matching ARIA references. These identifiers
are independent of `emit_element_ids`. An empty report adds no label.

`PdfOptions::tagged(true)` or `Format::pdf().tagged(true)` requests a
structure tree in reading order. Each page or Form that has marked content
uses its own `StructParents` key. Within that stream the marked content IDs
start at zero; the document's parent tree maps them back to structure
elements. Each table row contains its headers and cells with the applicable
scope and spans. The same request works with outlined or embedded glyphs.
Document properties, bookmarks and structure tags can be chosen separately.
This option alone provides no PDF/UA or PDF/A conformance claim.

### Publication width presets and final-size preflight

`output::PublicationSpec` defines target publication widths independently of
`Theme`, reading context, and recipes:

- `PublicationSpec::nature(columns)`: 1 column (89 mm) or 2 columns (183 mm),
  with a documented 170 mm height limit.
- `PublicationSpec::science(columns)`: 1 (57 mm), 2 (121 mm), or 3 (184 mm)
  columns.
- `PublicationSpec::chi(columns)`: ACM `sigconf` 1 column (3.42 in / 86.868 mm)
  or 2 columns (7 in / 177.8 mm).
- `PublicationSpec::custom(width_mm)`: caller-supplied finite, positive,
  representable target width in millimeters.

Invalid column counts and non-finite, non-positive, or unrepresentable widths
fail with a data error. `PublicationSpec::width_mm()` supplies the target
width directly for `size_with_unit(..., SizeUnit::Millimeter)`.
`PublicationSpec::preset()` returns an `output::PublicationPreset`; its
`as_str()` and Python `spec.preset` expose `nature`, `science`, `chi` or `custom`.

`Output::publication_report(spec)` (and `publication_report_with_operation`)
inspects the frozen `PublicationPage` and its retained resources without
repeating layout, shaping or scientific callbacks. It returns
a typed `PublicationReport` containing proportional final height, linear scale
factor, final-size text point bounds (overall, classified ordinary text, and
panel tags), stroke point bounds, effective PPI of fixed embedded rasters where
determinable, reliable native scatter marker point bounds, native font
embedding and subsetting counts, and structured `PublicationFinding` records
classified as `Warning`, `Advisory`, or `Limitation`.

Reports default to one full-page sample at the final physical width, keeping
native paper and applying no matte. `PublicationSpec` alone selects the initial
DPI: 450 for Nature main figures and CHI, 300 for Science and custom widths.
These defaults do not affect `Theme`, ordinary exports or mixed `raster_dpi`. `dpi(f64)` accepts a
positive finite density and `raster_width_px(u32)` accepts a positive device
width; either replaces the previous request. `without_sampling()` skips
raster conversion and its device limits. `transparent(bool)` removes native
structural paper when true; `matte(Option<OpaqueColor>)` composites the
result over the supplied opaque sRGB color. Read these four options with
their `get_` methods. The specification retains one sampling mode, with
equality and hashing based on the represented DPI or fixed width and the
canonical RGB bytes of the matte. These settings affect inspection only.

Python exposes read-only `dpi`, `raster_width_px`, `transparent` and `matte`
and a keyword-only `copy_with`. Omitted fields retain their settings. A new
density or width replaces the current mode; two non-`None` requests conflict.
`None` clears the named mode if active, so passing both as `None` always
disables sampling. Matte input follows `pixels`, with readback as `OpaqueColor`
or `None`. Report measurements exposed in Python use the names of their Rust accessors.

DPI sampling uses the exact represented target length (inches for CHI,
millimeters otherwise), DPI and source aspect ratio before rounding each
axis to nearest pixel, ties upward. Fixed width rounds the proportional
height up. Thus a 178 by 114 mm page at 89 mm yields 1577 by 1010
at the Nature default, 1051 by 673 at explicit 300 DPI or the custom default,
and 1051 by 674 for an explicit width of 1051 pixels. Neither mode changes
embedded raster PPI measurements. The raster device converts the frozen
scene once within the report's operation. Cancellation, parser limits,
invalid device dimensions and other conversion failures propagate normally.

`sample_width_px`, `sample_height_px` and `non_opaque_pixel_count` are absent
when sampling is disabled. Otherwise inspect the entire straight RGBA8 grid.
If any alpha is below 255, report a whole-page `mark_contrast` limitation and
leave `max_pixel_contrast` absent. For an opaque grid the upper bound is
`(max(Y) + 0.05) / (min(Y) + 0.05)` over all pixels using linear sRGB relative
luminance Y. A bound below 3:1 raises a whole-page advisory with unit `ratio`.
The bound cannot establish local contrast, visibility or pixel ownership.
A locally proven opaque background may support local readings despite
transparency elsewhere on the page.

Rust reports local `text_contrast`, `mark_contrast`, and `mark_visibility`
using the same frozen paint order and one finished RGBA8 buffer. Evaluate
native glyph runs and mark paint occurrences (including paired native marker
fill and outline) at bounded device sites. A compact native point uses a
central stripe rather than treating its antialiased tips as weak core ink.
Structural paper and standalone rectangular backdrops are not contrast
subjects; they can be evidence of ground or overpaint. At a measured site,
the stripe and neighboring pixel must share a proven flat ground, with no
unresolved paint contribution. An opaque fill or a matte can provide that
ground. Earlier translucent solid fills, including straight-edged bands,
can preserve that proof when they cover the entire site. The strongest
available ratio within the stripe describes that site, including partial
pixel coverage. A solid pen on a straight-segment path uses its local
envelope at each sampled stripe, regardless of the number of segments.
A large solid rectangle can be measured at a local edge without a claim
about its middle. A good site does not clear a weak site
elsewhere on the same occurrence. Use 4.5:1 for text
and 3:1 for other marks as engineering review screens, separately from
publication presets and without certifying legibility or compliance.

Geometrically disjoint clips and independently opaque overpaint can prove
invisibility even without sampling. Optical separation can be absent or weak
at sampled sites without implying geometric invisibility. Equal foreground
and ground samples justify a 1:1 local reading only when geometry also
establishes ink at that site, for example in the proven interior of a
solid fill. A blank sample within a bounding box is not evidence of ink.
Group effects, unresolved overlaps, external assets, unsupported geometry,
unknown backgrounds and exhausted local query budgets limit attribution. Neither
a nominal ink color nor RGB equality proves ownership. Local coverage
partitions occurrences into measured, unknown, disabled and geometrically
invisible, with a partial subset of measured occurrences having at least
one unattributed attempted site. It also counts attempted, measured and
weak sites. Local findings aggregate by accessibility owner occurrence and
condition; each has affected and checked occurrence counts and a
representative paint item and CSS position. Panel, layer, role and nearest
placement come from the frozen accessibility tree. An unknown owner does
not imply a panel or layer. Counts cover paint occurrences and measured
sites, not source rows or full mark areas. Empty findings and incomplete
coverage are not a pass.

`color_scale`, `color_separation` and `guide_match` are static scope checks
that also run without sampling. Accepted native panels retain a callback-free,
scope-level (`O(scopes + categories/bins)`) color summary per active mapping
scope without retaining raw row data or user callbacks. Repeated placements
share the frozen summary and count separately with independent placement
ordinals and figure owners. `color_scale` checks the one-sided source RGBA
limits of a periodic mapping and exact source RGBA equality of adjacent
resolved bins. `color_separation` evaluates composited sRGB RGB8 pairs in
OKLab across normal vision, six Machado CVD observers (`protan`/`deutan`/`tritan`
at `0.5` and `1.0`) and grayscale for discrete categorical, binned, diverging
and bounded component scopes; bound distinguishing auxiliary cues suppress
hard collision warnings on pairs whose assigned auxiliary cue slots differ
(`slot_a % cue_count != slot_b % cue_count`, covering 11 scatter shapes, 4
line patterns, and 6 area hatches), while colliding same-cue pairs remain
flagged. `transparent` pages without an explicit `matte`
and external assets without source mappings report explicit limitations
(`unknown_backdrop`, `external_asset_without_source`) instead of assuming a
white backdrop. `guide_match` compares composited mark appearance against bound
visible guide/colorbar keys in OKLab, flagging visible appearance mismatches
(`mark_guide_appearance_mismatch`) and reporting explicit limitations for
independent data-mapped opacity (`independent_alpha_ambiguity`), unknown
backdrops or external assets; per-row original data values (`source_values`)
are not retained or inferred from pixels. Findings identify the actual panel,
layer, channel and placement where known via `scale_scope`, with `affected`
and `checked` counts referring to evaluated pairs/samples or missing scopes
and zero pixel site counts.
Native scatter markers retain their identity when emitted as vector paths.
Each marker, including an outline-only marker, contributes the larger of its
two unoutlined bounding-box dimensions once. Use the original non-transparent
normal pass, otherwise the first non-transparent replacement at the original
position or, failing that, the first non-transparent offset replacement. Apply
clipping to that contour. Additional passes and shadows do not add markers.

Size and resource inspection respects nested transforms and active clipping:
invisible and completely clipped-out marks are excluded, while non-uniform or sheared
transforms, partial clipping, mathematical runs and assembled glyph
constructions, hollow or compound filled paths (excluding native inset
rectangle borders emitted via `FillStyle.stroke_inside`, which are observed
directly by their inset stroke width), stroked-only closed series
contours, pattern tiles, unknown semantic text roles, deferred pixel fields,
and embedded external SVG assets surface explicit advisories or limitations
rather than hard-classifying uncertain geometry. Absent measurements (`None`)
and zero measured mark counts distinguish missing evidence from passing checks. Preset
heuristics cover Nature (170 mm max height, 5-7 pt ordinary text with 8 pt bold
lowercase panel-tag exceptions, 0.25-1 pt strokes) and Science (5 pt minimum
text, ~7 pt ordinary text guidance, 10 pt bold uppercase panel tags, 0.5 pt
minimum stroke, 6 pt symbol guidance, 300 PPI embedded raster guidance). CHI
and `custom` apply no mandatory figure font thresholds. Preflight findings
assist manual review and never certify publisher, typographic, or font-licence
compliance.

A whole-page sampling grid never contributes to `min_raster_dpi`. Apply the
following rules to unrounded effective pixels per inch of fixed assets at
final placement, even without sampling. For example, 3242 pixels across
183 mm give about 449.9825 PPI and 673 across 57 mm give about 299.8982 PPI.
Unit conversion, placement transforms and scaling can give slightly different
binary64 results for equivalent geometry. For comparisons only, treat a value
within `8 × f64::EPSILON × target` of 300 or 450 PPI as equal to that target
(about 9 or 14 ULP, respectively). Messages may show the equal target. Keep
the original values in `min_raster_dpi`, `max_raster_dpi` and the finding's
`measured` (unit `ppi`). Show enough precision to distinguish measurements
outside this tolerance from the threshold.

- Nature main figures: below 300 PPI advise checking the photographic minimum
  if applicable. From 300 up to 450 PPI (exclusive), advise checking the
  [image export checklist](https://research-figure-guide.nature.com/figures/preparing-figures-our-specifications/).
  The [photograph guidance](https://www.nature.com/nature/for-authors/final-submission)
  gives 300–600 DPI. Prefer editable vectors; [Extended Data](https://research-figure-guide.nature.com/figures/building-and-exporting-figure-panels/)
  has separate rules outside this preset.
- [Science](https://www.science.org/content/page/instructions-preparing-revised-manuscript):
  warn below 300 PPI at final size.
- [CHI](https://chi2027.acm.org/publication-ready-author-instructions/) asks
  for vector diagrams. If a vector diagram is impractical, the bitmap
  alternative must have at least 300 PPI. Fixed assets carry no verified
  content type; do not infer diagrams or photographs from MIME type, pixel
  data or drawing primitives. Below 300 PPI, issue one advisory explaining
  that the resolution falls below the CHI minimum **if this is a bitmap
  diagram**, and include the [ACM TAPS](https://authors.acm.org/proceedings/production-information/taps-image-specifications)
  recommendation of more than 300 PPI. At 300 PPI within the comparison
  tolerance, advise only on TAPS. Above 300 PPI, omit this finding.
  The library chooses 450 DPI for sampling; CHI imposes no such threshold.
  Custom widths have no preset raster threshold.

### Photoshop pixel layers

`Format::psd()` and `PsdOptions::merged()` deliver a source-sized PSD v1
with one pixel layer. `PsdOptions::native_layers()` retains independently
switchable pixel layers and normal groups from the frozen scene. A group
mask and opacity affect the combined children once. Native delivery
rejects a flat image alone, filters, unsupported masks and non-normal
blending. Labels become pixels. Both modes include an sRGB profile,
straight layer samples, merged transparency and white-matted preview
RGB. Each edge must be 1 to 30,000 pixels. A requested DPI must fit
positive 16.16 fixed point. Both uncompressed and PackBits planes are
lossless; PackBits is the default.

### SVG identifiers, compressed SVG and raw samples

`emit_element_ids` on SVG and SVGZ opts into named drawing groups.
Each ID includes a reversible encoding of the panel, layer, declaration
position and explicit name, scoped for each repeated placement. Read the
literal authored name from `data-lichtung-name`. Later fragments of a
split declaration refer to the main group via `data-lichtung-fragment-of`.
Text labels alone do not create anchors. With this option off, no semantic
groups are added.

SVGZ wraps the selected SVG bytes in one gzip member with no source filename
and a zero timestamp. `compression_level` accepts 0 through 9. The usual
extension is `.svgz`; `.svg.gz` is also complete. For HTTP, use
`image/svg+xml` with `Content-Encoding: gzip`.

RGBA writes exactly the bytes returned by `pixels()` in its default straight
RGBA8 representation, with the same region, paper, matte and sampling.
It has no header, row padding, dimensions or physical density. Record the
dimensions separately. Source size is the default; a width, height or scale
can change it. The usual extension is `.rgba`; `.raw` is also complete.

### Independent images and ZIP archives

`Pages.write_sequence` takes one explicit path per occurrence and a single
image format. Percent signs are literal. Check the count and all destinations
after suffix completion, resolving parent aliases before installing anything.
Preserve all accepted filename aliases, including compound suffixes.
Use single-image validation and each occurrence's original sampling policy.
PNG, GIF, JPEG, WebP and TIFF default to 300 DPI sampling for ordinary
figures and source sampling for composites with flat bases. Other raster
devices default to source sampling. Explicit sizing overrides the default.
Install each converted image atomically in order. A later failure leaves the
installed prefix in place. `OperationEffect::SequencePartial` carries those
completed paths, the zero-based failed index and its completed path. Preserve
the original cause. Separate files carry no playback timing.

`ArchiveOptions::images(format)` selects the same images for a single ZIP.
The default is `Format::png()`. `Pages.archive`, `archive_with_options` and
`save_with` complete `.zip` and replace the destination only after the central
directory is finished. `encode` owns the whole archive; `write_to` uses the
same bytes and reports any confirmed stream prefix. A single figure rejects
archive options. Both independent-image terminals reject document bookmarks.

The archive contains `manifest.json` with integer `version` 1 and an `items`
array in occurrence order. Read by this array regardless of directory order.
Each occurrence has:

- `name`: unique relative `images/` member with a one-based decimal number
  padded to at least six digits and the selected device suffix. No caller
  path or label contributes to a member name.
- `width`, `height` and `unit`: dimensions after region and sizing options,
  in raster pixels (`px`), SVG/SVGZ/HTML CSS pixels (`css_px`), PDF/PS/EPS
  points (`pt`), TeX big points (`bp`), PICT integer `quickdraw` units,
  EMF hundredths of a millimetre (`0.01mm`), or placeable WMF logical
  units (`wmf`, with `units_per_inch`).
- `mime` and `sha256`: the device media type and lowercase hexadecimal
  SHA-256 of the exact member bytes after ZIP extraction. SVGZ uses
  `mime: image/svg+xml` and `content_encoding: gzip`; hash the gzip bytes.
- For timed images only, `duration_seconds`: a reduced positive rational
  string such as `"7/20"`, preserving the exact input seconds. Omit it for pages.

Repeated images retain separate occurrences. The manifest describes delivery;
it contains no scientific recipe.

### Finite timed frames

`animation::Frames` captures the same owned native inputs as `Pages` at
insertion. Each occurrence has a strictly positive `animation::FrameDuration`.
Accept `std::time::Duration` directly, or construct exact seconds with
`FrameDuration::from_ratio(n, d)`. Store a reduced `u128` numerator and
`u64` denominator. Check each sum against `std::time::Duration::MAX` and
check that its denominator fits `u64` after reducing the sum to lowest terms.
Collection, selection and replacement perform no rendering. `frame` takes a
zero-based index or an exact local name through `output::ItemSelector`;
`"1"` is a name. `replace` preserves the duration and name; `replace_frame`
takes an already timed item. The original owners, including adapter data
views, may be released. A `ConfiguredFrame` keeps the actual plot, canvas
or faceted declaration. A `TimedOutput` keeps the original frozen scene.

`Frames::render() -> Result<Vec<TimedOutput>>` returns one item per
occurrence in input order, including repetitions, with direct cuts.
`TimedOutput::output()` borrows the `Output` and `duration()` returns the
exact `FrameDuration` before device quantization. Read `numerator()` and
`denominator()` on configured and frozen holds. `as_nanos()` and
`to_duration()` fail if any fractional nanosecond would be lost. Rendering
requires at least one frame and a representable total. These checks
precede scientific callbacks. Diagnostics for a particular frame record
its zero-based index in `ErrorContext::frame`.

Configured frames default to `FrameDomains::Shared` and `FrameLayout::Fixed`.
Corresponding primary axes use native panel paths and preserve existing
Canvas range groups. Automatic numeric domains include each occurrence's
scientific extent and any expansion needed to fit mark ink. Resolve these
domains before measuring text and panels. Consistent explicit windows take
priority; conflicting windows, units or categorical key order require
separate domains. Pool temporal observations in integer coordinates before
projection. Train corresponding aesthetic mappings by panel, layer slot and concrete channel
using the native scale-group rules, including original categorical keys
and explicit color domains. Joint mapping training includes each configured
frame's native shared colorbar relationships. Independent facet series keep
their original panel keys. Row partitions use their parent plot's mapping policy. Each
snapshot retains its own theme.

Independent secondary axes match by panel path, physical side and index
on that side. Preserve their own windows, integer time coordinates and
Canvas sharing groups. Matrix measurements match by mount and original
variable key across both directions. A diagonal density retains its own
statistical axis. Fixed Matrix layout aligns the occupied cells and their
inner plotting areas; it requires compatible variable order and diagonal
geometry. To compare reordered matrices while sharing measurement ranges,
select per-frame layout.

Fixed layout respects exact root requests and allocates space for the
measured titles, labels and guides of every occurrence. Align corresponding
plot areas within that root using additional parent reserves. An impossible
fit is an error. Keep the original scientific preparation and callback
caches alive through measurement, then seal and capture only the selected
plan. `FrameDomains::PerFrame` and `FrameLayout::PerFrame` opt out
independently. Frozen-only sequences reuse every scene directly. Mixing
configured and frozen inputs requires both per-frame policies; authors
can render configurations jointly before assembling a frozen sequence.

Shared physical axes choose one target across the full set of original
observations and the applicable Canvas range groups before training the
display domain. Automatic policies include all members; explicit windows
are compared in the common representation. An equivalency applies only to
the axis that explicitly selected it, even when frames share a target.
Per-frame domains retain each figure's own unit selection. Frozen
occurrences retain the units of their original projections.

### Timed image and video export

`Frames` accepts a `FrameFormat` through `encode`, `write_to` and `save_with`.
The receiver determines whether `.png` means APNG, whether `.avif` contains a
timed sequence or an untimed collection, and whether `.zip` is a sequence
archive or a PGF resource bundle. Named encoders and `*_with_options` methods
use the same path. Every timed image and video samples one common screen,
at the source size by default. `write_sequence` and `archive` instead publish
each occurrence as an independent still. In a ZIP, read the manifest in order;
a repeated occurrence is a separate member with its own duration.

`ApngOptions`, `GifAnimationOptions`, `WebpAnimationOptions` and
`AvifAnimationOptions` extend the corresponding still-image settings with
`loop_count`: total passes, including the first, default one, zero for infinite.
GIF omits the loop extension for a single pass. AVIF collection selection
(`primary`) has no meaning on a timeline. Preserve positive durations exactly:

- APNG uses a reduced fraction in seconds with 16-bit numerator and denominator.
  Each frame replaces the previous full canvas, including transparent pixels.
- GIF requires 1–65535 whole centiseconds per frame and at most 65536 passes.
- WebP requires 1–16777215 whole milliseconds per frame and at most 65535 passes.
- AVIF prefers milliseconds when exact and in range, otherwise uses the
  least common multiple of the reduced denominators. Check the 32-bit track
  timescale and sample deltas, repeated movie duration and the limit of
  2147483648 passes.

Silent video uses `Mp4Options::h264()`, `WebmOptions::vp9()`,
`MkvOptions::ffv1()`, `MovOptions::prores_422_hq()` or
`MovOptions::prores_4444()`. H.264 requires opaque even-sized pictures.
VP9 offers an explicit auxiliary alpha stream; FFV1 preserves straight BGRA8
losslessly. ProRes 422 HQ requires opacity and 4444 supports straight alpha.
A matte supplies an opaque background and conflicts with explicit alpha
preservation. Video files have no `loop_count`.

`VideoOptions::timing` reports the source duration and encoded timeline.
By default WebM and MKV require whole milliseconds. MP4 and MOV choose an
exact integer timescale using the least common multiple of all denominators.
Explicit `fps` accepts whole rates or `FrameRate::from_ratio(n, d)` with
positive `u32` components. `VideoOptions::fps()` returns the reduced rate.
Sample at `k / fps` while that time is less than the source duration; a
boundary belongs to the next frame. MP4 and MOV use `n` ticks per second
and `d` ticks per sample after reduction. WebM and MKV round each absolute
boundary `k * 1000 * d / n` to milliseconds (ties up), including the final
end. Only their nominal `DefaultDuration` hint uses rounded nanoseconds.
Cap requested rates at 1000 fps for WebM/MKV and 10⁹ fps for MP4/MOV.
At 20 fps two holds of 200 ms and 350 ms become four and seven samples.
A hold can be skipped if no sample falls inside it, and the last sample
extends to the next boundary. Reject a timeline that exceeds device capacity.

### PDF document properties

A PDF may carry an explicit `DocumentMetadata` value for the document.
A plot title, user account or current clock never fills in missing fields.
The PDF 1.7 information dictionary uses PDF text strings, with UTF-16BE
and a byte-order mark for non-ASCII text. The matching UTF-8 XMP packet
stores title, author, subject, creator and creation time when supplied.
For keywords, the human-readable list in `Keywords` uses comma-space
separators. The individual entries in `dc:subject` preserve the original
boundaries, order and repetitions. A `creation_time` must represent a whole
second in UTC years 0001 through 9999. Reject unrepresentable properties
before writing; publication does not alter the frozen scene.

### PostScript and encapsulated figures

`Format::ps()` (`.ps`) and `Format::eps()` (`.eps`) emit Level 3
PostScript (`application/postscript`). PS sets the page size for each
sheet in order. EPS writes a single EPSF-3.0 figure without setting the
printer page size. At 72 points per 96 CSS pixels, the high-resolution
bounding box retains fractional dimensions; the integer box rounds
the upper bounds up.

Text defaults to outlines. `PrintText::Embedded` uses Type 3 glyph
programs and requires printable subset permission. A run requiring
rasterized glyphs fails in embedded mode.

Mixed output composites affected regions with preceding marks at
`raster_dpi` (default 300). Partial alpha or blending over an unknown
background requires an opaque matte. Vector-only output rejects local
compositing.

### AVIF and JPEG 2000

`Format::avif()` (`.avif`, `image/avif`) and `Format::jp2()` (`.jp2`,
`image/jp2`) default to source size, including for native figures. Both
sample the selected region as straight 8-bit sRGB with alpha. `transparent`
removes structural paper before sampling. An opaque `matte` composites the
result. With `alpha(false)`, any remaining transparency fails publication.
An optional complete RGB ICC profile describes the samples without
converting them. Profiles declaring PQ or HLG through CICP are rejected.

AVIF signals BT.709 primaries and the sRGB transfer function. `AvifOptions`
defaults to lossy color at quality 75, speed 6, full range and 4:2:0
sampling with the BT.601 matrix. Quality spans 0–100 and speed 0–10.
4:2:2 and 4:4:4 retain more chroma detail; 4:0:0 discards color. Alpha
uses lossless coding. Lossless RGB requires full-range 4:4:4 with the
identity matrix and excludes explicit quality, even 100.

AVIF `pasp` records positive horizontal and vertical pixel spacings
independently of sampling density. Explicit DPI writes both resolutions
in Exif in dots per inch and conflicts with supplied Exif. A supplied
TIFF block may start with `Exif\0\0`. Its first directory and field data
must fit the payload; orientation, if present, must be 1. XMP must be
well-formed UTF-8 XML.

`Pages` writes an untimed AVIF collection even for one occurrence. Each
occurrence has its own image item and dimensions. The `slid` group lists
them in publication order, including repetitions. `AvifCollectionOptions`
selects the cover (`pitm`) by zero-based `primary` index, default 0,
without changing that order. Sampling and metadata settings apply to
every occurrence. Bookmarks, an out-of-range index and more than 65,535
occurrences fail. Alpha and metadata items also consume the container's
16-bit item IDs. A single figure rejects collection options.

JP2 accepts one image. `Jp2Options::lossless()` uses the reversible 5/3
transform and preserves RGB and straight opacity exactly. `lossy_ratio`
selects the irreversible 9/7 transform with a finite target compression
ratio greater than one. Lossy coding can also change opacity. JP2 uses
enumerated sRGB unless an ICC profile is supplied. Explicit DPI sets both
the sampling grid and the intended display size. Record equal horizontal
and vertical resolution in the JP2 header's `res ` box, in both `resc`
(capture) and `resd` (default display). Each axis records samples per
metre as a positive 16-bit numerator and denominator times a signed
8-bit power of ten. Conversion back to DPI using 127/5000 metres per inch
must round to the requested binary64 value. Reject an unrepresentable
density before publication. Other sizing modes omit the resolution box.

### Windows metafiles

`Format::emf()` writes Enhanced Metafile (`.emf`, `image/emf`) on a
0.01 mm grid with signed 32-bit coordinates. `Format::wmf()` writes
placeable WMF (`.wmf`, `image/wmf`). Both map 96 CSS pixels to one inch
and outline glyphs. EMF can retain Bézier curves and geometric pens.
WMF expands strokes into filled outlines and approximates curves with
line segments.

WMF rounds coordinates to signed 16-bit logical units. The frame must
span 1–32767 units per axis. Lowering `WmfOptions::units_per_inch`
from 1440 accommodates larger pages at reduced precision. Coordinates
outside the grid fail publication.

Mixed output uses local bitmaps for images and sampled paint. Background-
dependent paint includes the underlying marks. Partial alpha over an
unknown background requires an opaque matte. Local sampling defaults to
300 DPI. Vector-only output rejects marks requiring bitmaps.

### PGF pictures and resource bundles

`Format::pgf()` writes a single UTF-8 `pgfpicture` for LaTeX `\input`
(`.pgf`, `application/x-tex`). `Format::pgf_bundle()` writes one ZIP
(`.zip`, `application/zip`) containing `figure.pgf` and any required
image resources. Both use the same frozen page, paint order, clip,
padding, transparency and matte. A width of 96 CSS px occupies 72 bp
(one inch). Generating the source runs no TeX process.

Use `PgfOptions::default()` for frozen outlines. With
`.text(PgfText::Document)` or `Format::pgf().pgf_text(PgfText::Document)`,
the document typesets retained runs at their frozen positions, baselines
and rotations. Its fonts determine the resulting glyphs and metrics.
Literal text escapes TeX syntax. Only declared math contributes math
fragments; constructed symbol parts keep their outlines. Unsupported
document runs report the text mode. Use outlines for exact glyph geometry.

Both devices default to `Graphics::Mixed` with 300 DPI for local sampling.
`Graphics::VectorOnly` rejects effective bitmap paint and conflicts with
explicit `raster_dpi`. A visible image that requires a separate resource
fails single-file delivery before writing. Select the bundle explicitly;
a destination name never authorizes creating sibling files. Supplied
PNG and JPEG resources retain their bytes. Sample deferred fields at
their final placement and keep unrelated paths and text independent.

Bundle references use generated relative names under `resources/`.
Identical resource bytes share one member. Entries have fixed timestamps;
paths cannot escape the bundle or overwrite another entry. Complete the
central directory before handing the ZIP to the writer or atomically
installing the named file. A PGF bundle describes one figure. Ordered
image archives have their own owners and manifest.

### QuickDraw pictures

`Format::pict()` writes a standalone PICT v2 file (`.pict`, `image/x-pict`).
The 512-byte file prefix precedes the QuickDraw frame. One coordinate unit
is one CSS pixel, with a positive 16-bit frame size up to 32767 per side.
Lines, filled regions and outlined text use QuickDraw's integer grid.
A positive pen narrower than one unit along both transformed axes expands
to one unit on the larger axis. Intersect clips before recording the marks.
Record each shape as disjoint `FillRect` rectangles in the foreground
colour so holes and clipped outlines survive Apple ImageIO playback.
Strict vector output contains no bitmap records.

Mixed mode samples local paint at `raster_dpi` (default 300 DPI). Average
opaque image samples by area on the destination grid before clipping and
tiling. `DirectBitsRect` records copy at 1:1 with up to 4095 columns each.
For tiles starting to the right of x=0 and reaching the frame bottom,
encode the last row as solid colour runs with `FillRect` to keep ImageIO
from stopping playback.

When paint depends on its background, the device samples the affected
region with the underlying drawing. Supply an opaque `matte` when that
region would otherwise remain translucent. Strict vector publication
rejects marks that need local sampling.

### Static GIF

A `.gif` contains one GIF89a image with no loop extension. Default sampling
is 300 DPI on native figures or the base resolution of a flat composite.
Use scale or pixel dimensions for other sizes. GIF has no physical DPI
field. Each side must fit an unsigned 16-bit integer.

`GifPalette::Auto` uses the exact visible colors when they fit, otherwise
NeuQuant. `Exact` fails if they cannot all fit. `Supplied` uses the given
order. Transparency consumes one of the 256 indices. Partial alpha needs
an explicit opaque matte or a threshold: alpha strictly below the threshold
becomes transparent, the rest opaque. The two policies cannot be combined.
Dithering is off by default. Floyd–Steinberg diffusion is optional.

### JPEG, static WebP and TIFF

These devices share PNG's sizing rules. Native figures default to 300 DPI;
a flat composite defaults to its original dimensions. Each occurrence in
a TIFF uses its own page geometry. Specifying DPI records physical density:
JPEG uses JFIF for integer densities through 65535, otherwise Exif; WebP
uses Exif; TIFF records both resolution tags and the inch unit in each IFD.
A scale or pixel dimension by itself does not supply a physical density.

* JPEG accepts `quality` from 0 through 100, default 75. It requires opaque
  final samples. Use an explicit opaque `matte` when transparency remains.
  The encoder accepts both 0 and 1 for the lowest quality setting.
* Static WebP preserves alpha and uses quality 80 by default. `lossless`
  retains exact RGBA samples and excludes `quality`. Each dimension is at
  most 16383 pixels, including after region expansion and scaling.
* TIFF stores straight RGBA8, explicitly marking unassociated alpha
  (`ExtraSamples=2`). Choose `none`, `deflate` (default) or `lzw`.
  Multiple pages share a document and retain order, repeats and independent
  sizes. The destination stream need not be seekable. Clear bookmarks
  before saving a book as TIFF.

WebP and TIFF preserve alpha by default. An explicit opaque `matte`
composites the completed samples before encoding, after any structural
paper removal. This applies to every animated WebP frame and TIFF page.
The full extensions are
`.jpeg`, `.webp` and `.tiff`; `.jpg` and `.tif` are complete alternatives.

### PiCTeX document fragments

`Format::pictex()` (`.tex`, `application/x-tex`) writes one boxed
`\beginpicture` environment per frozen page in paint order. `Pages` keeps
occurrence order, repetitions and each physical frame, without separators,
bookmarks or a document preamble. A 96 CSS px width occupies one inch.
The receiving LaTeX document loads PiCTeX (for example `pictexwd`).

`PictexOptions::default().text(PictexText::Document)` uses printable ASCII
as literal text at the frozen baseline and size with the document font.
Pure mode assumes black ink and white paper. Initial white is supplied by
paper; white overpaint and other colours require
`.mode(PictexMode::ColorPackage)` and `xcolor`. Colour changes stay
inside each placed object, including the reset at shipout.

Solid fills and pen outlines use TeX rules under rectangular clips.
A zero-length subpath with an explicit drawing command retains its round
or square cap when the initial dash phase is on. A move alone or a butt
cap contributes no ink at that point.
Axis-aligned edges retain their dimensions; curves and slopes use narrow
bands. A strip that rounds to zero at the six-decimal bp output precision
is omitted during subdivision. A visible mark cannot disappear in its
entirety this way: an unrepresentable mark fails publication. A picture
is limited to 100,000 rules and TeX's dimension range.
Visible unsupported paint (including images, gradients, partial alpha,
non-normal blending and complex or clipped text) fails with page and
item context before publication. No TeX process runs in the renderer.

### BMP, PPM and SGI files

These encoders use the same final samples, paper, region and matte rules
as `pixels()`. The default is source size. Select a width, height or scale
to change the sampling. Only BMP can also record an explicit DPI, as
signed pixels per metre on both axes. PPM and SGI reject explicit DPI.

- BMP selects RGB24 for opaque samples and straight RGBA32 when alpha
  remains. Forced RGB24 needs an opaque result. Positive-height rows run
  bottom to top, padded to four bytes. RGBA32 uses a Windows V5 header,
  BGRA bitfields, sRGB and the images rendering intent.
- PPM requires opaque RGB. Convert sRGB to BT.709 unless `srgb` is selected,
  then quantize to `maxval` (default 255) with nearest, ties-to-even rounding.
  Binary P6 is the default, with two-byte big-endian samples above 255.
  P3 writes decimal samples on lines of at most 70 characters.
- SGI stores four straight RGBA8 planes, bottom row first, with a big-endian
  header. The default is uncompressed. RLE records a start offset and length
  per scanline and per channel.

### Owned pixel samples and borrowed targets

`pixels()` reads source-sized, top-down, interleaved straight RGBA8 sRGB
samples directly from the same binary64 compositing pass as PNG. The
immutable PixelBuffer carries dimensions, stride, color representation,
row order, and an explicit requested DPI when present. Other supported
representations are RGB8, straight BGRA8, premultiplied RGBA8 and premultiplied BGRA8, with
optional bottom-up rows. RGB8 requires an opaque result or an explicit
opaque matte. Matte is composed before final byte rounding; alpha is linear.
The pixels can become an ImageAsset without scientific interpretation.
In Python an immutable bytes owner supports a shaped read-only memoryview,
independent of the originating figure and pixel wrapper.

`pixels_into` validates the actual target's dimensions, sample representation,
nonoverlapping rows, signed byte stride and storage extent before writing.
If only the target pair is given, it must be attainable by proportional
sampling with the existing pixel rounding rules. An explicit sizing request
must yield that exact pair. Supported shaped Python buffers supply their
actual row strides and channel layout. The active row bytes alone are written.
Sampling and validation failures leave the target untouched. After writes
begin, an interrupt or host failure reports PixelTargetIndeterminate;
all active pixels may require replacement. Row padding and storage beyond
the logical target are never used for working space. The caller excludes
concurrent mutation or reallocation of the borrowed storage.

### Publication regions and background

Publication framing is call-local. `Format::region(ExportRegion)` and
`PixelOptions::region(ExportRegion)` use the same resolved rectangle and
device sizing; the returned Output always retains its complete original
viewport and physical size. A rectangular region can extend beyond the frozen
viewport. `Rect` uses current output CSS coordinates; `RectRef` resolves the
accepted native allocation (or original base viewport) and applies a Composite's
base-origin translation exactly once. The original object clips and previous
composition viewports remain effective.

`ExportRegion::tight()` establishes continuous visible content support from
the frozen path geometry and glyph outlines, stroke geometry, original clips,
fixed image data and actual placement transforms. Structural root/panel surfaces
do not enlarge the search. The actual surfaces remain in the publication unless
transparent output is requested. A stable paint-batch exclusion affects only
the tight boundary computation, and an included rectangle may retain an actual
empty reservation. `within` restricts the search. Known-empty searches use their
viewport; a genuinely unknown contribution that could enlarge the result
requires another region selection. Complex foreign SVG effects and unproved
path interactions can be unknown. Explicit `pixel_coverage` instead uses the
actual nonzero output-alpha samples at the requested independent resolution.
Continuous bounds are accepted at the outward 1/1024 CSS-pixel quantum, not
from layout report boxes or a pixel scan. The same primitive geometry supports
continuous extent proofs for composition expansion.

For a finite frame sequence, resolve one logical screen from the frozen outputs
actually delivered, including intermediate frames. Reuse their projections
and painted content without retraining scales or calling a generator again.
Use the current top-left CSS origin throughout. A tight screen encloses the
union of the frames' ink in that coordinate system. Known-empty frames
contribute nothing. If every search is empty, use the common original
viewport. Report the frame number for unknown ink and apply padding once
to the common rectangle. For example,
marks spanning `[10,20)` and `[80,90)` share an unpadded width of 80 and
remain 70 CSS pixels apart. Never recenter individual frames.

Require matching frozen viewports unless an absolute `Rect` defines a common
screen. Each frame retains its own viewport clip, including when the rectangle
extends beyond it. A selected `RectRef` must resolve to the same rectangle
on every frame, and layout padding must agree on all four edges. Preserve
exact physical sizing for full-viewport selections. Reject inconsistent
exact screen sizes even when the rounded CSS dimensions coincide.

The selected picture is clipped before adding padding. Ordinary rectangles
default to zero padding; tight regions default to 9.6 CSS pixels on each edge.
Explicit padding is finite, nonnegative, absolute CSS pixels. An Insets value
uses `Length::px` for nonzero edges; it does not reinterpret a font-relative
length. `pad_layout` uses the actual resolved root's padding captured separately
from titles and scientific decorations. A flat base cannot supply that policy.
Padding contains no paint from a neighboring rectangle or content previously
clipped by a viewport.

`transparent(true)` suppresses only the actual native root and panel paper
buffers, recursively for fixed native outputs. Authored data marks, legend
content, text and flat material keep their original paint. Empty padding uses
the frozen root paper when present and requested; otherwise it is transparent.
An opaque matte is the final background under the entire picture. The native
raster path applies it before byte rounding. SVG retains the vector content
and its clipping, and uses an opaque underlay for the same policy.

Python exposes `region=None|Rect|RectRef|ExportRegion|"tight"`, `pad` (CSS-pixel
number, absolute Insets, or `"layout"`), `transparent` and `matte` on both
named and generic SVG, PNG and PDF terminals and pixel reads/writes. A region with its
own padding rejects a second `pad` keyword. Bare four-tuples are not regions.
### Standalone playback of frozen frames

`FrameHtmlOptions::frames()` embeds each occurrence as a PNG at source
resolution by default. `FrameHtmlOptions::video(VideoFormat::Webm)` embeds
one silent VP9 stream, including a separate alpha stream when samples
contain transparency. `VideoFormat::Mp4` selects H.264 and requires opaque,
even-sized frames. Both paths sample the same frozen outputs with one
publication region, sizing, paper policy and optional matte. An incompatible
frame, codec or duration fails conversion; there is no implicit flattening,
padding, frame omission or switch of format. WebM requires exact integral
milliseconds. Playback needs a browser with support for the selected codec
and, when applicable, VP9 alpha.

Each standalone document includes the media, controls, styles and script.
Only fixed markup, integer timing and count values, and base64 payloads
enter the document. The content security policy permits the embedded
script and style by hash, and only data URLs for media. Each encoded
payload must fit a 512 MiB URL with space for the prefix. Opening the file
does not require a server, network access, fonts from the renderer or a
live figure. The player provides no scientific selection or axis editing.

The player starts paused. `loop_count` counts total passes (default one,
zero unlimited). Replay resets the counter. A seek uses milliseconds within
one pass; exact cumulative rational seconds define half-open intervals.
At the end the final image stays visible. With 200 and 350 ms frames, 199 ms
shows the first, 200 ms the second, and three passes span 1650 ms of media
time. PNG playback uses elapsed monotonic time, so delayed callbacks can
skip expired displays. Video uses the browser media clock, and repeats
the embedded stream on completion. Decode, refresh and timer resolution
limit presentation precision; pauses preserve the remaining hold.

### Fixed sources and device-local conversion

Import from a file resolves its local SVG drawing resources at the referring
document's actual base, including nested CSS imports and image references.
An explicit SVG byte source has no filesystem base. Network drawing
dependencies, scripts and animated SVG elements are refused; ordinary links
are not loaded. Independent asset documents retain their own CSS and identifiers.
Supported external local definition references are sealed with namespaced
identifiers and their static style declarations. Conditional CSS or effects
which cannot be faithfully isolated or rendered are diagnosed at the relevant
operation. This is static SVG support, not a browser execution environment.

SVG publication preserves original encoded PNG bytes and their color
metadata. Direct raster sampling interprets cICP, iCCP, sRGB, then cHRM/gAMA
in that order, with untagged images treated as sRGB. Preserve alpha independently
of RGB conversion; unsupported source color models are errors for a device
that needs decoded colors. Direct crisp-edges PNG sampling is nearest-neighbor;
auto uses premultiplied interpolation. Static JPEG, GIF and WebP resources
inside SVG use the embedded-image device path; unsupported animation, color
models or orientation transformations require a different source or compatible
terminal. Foreign SVG's internal sampling/effects use resvg, with its image
region rendered once before native tile compositing.

External SVG text retains its source and styles in preserve-text SVG.
Provided local font files are sealed with the asset and embedded only when
their declared permissions allow the requested publication. For outlining,
ordinary CSS font selection uses the provided face or the canonical host
discovery and fallback, independently of the native plot's font environment.
Missing visible glyphs fail the outline terminal; a preserve-text terminal can
still retain authored family preferences. Output.image_font_substitutions()
reports actual substitutions selected during preparation. Outlined SVG and PNG
share the retained foreign-text outlines. Native frozen panels inline their
actual text or glyph geometry with independent resource identities and source
viewports. Neither device publication re-prepares the native scientific scene.

### Raster-Local Limits And Ordering

Actual raster target axes are at most 32,768 and target area at most
100,000,000 pixels; the outlined parser input is at most 67,108,864 bytes,
all inclusive. Decoded raster source resources separately obey the limits
of their real sample storage. A vector viewport is not a source-sized
raster allocation: a 12000×9000 SVG scene may be sampled at 800×600.
Validate positive finite sizing and rounded target dimensions, PNG density
metadata if requested, actual outlined payload bytes, parser/dimension
agreement, sample allocation, rendering and encoding. Check known limits
before their corresponding allocations/work. Canonical text-byte count is
not the expanded outlined parser count; check the actual payload before
parsing too.

These are local raster limits in every root sizing mode. SVG has no hypothetical
default-PNG viability test, automatic-only 64 MiB gate or replacement scene-byte
quota. Checked representation/lengths and fallible first-party buffers still
apply. Valid SVG can fail a later PNG conversion without invalidating SVG or
mutating retained scene/font/path sources. No retry at another layout/width.

## Errors And Storage

Public operations return the crate Result: Error::Io retains the original OS
failure; Error::Data and Error::Render own immutable errors::Diagnostic values
for invalid data/data-bound options and preparation/layout/backend/publication
failures. A diagnostic has a typed kind, actual available context and a human
message. A caller-authored string is a Message diagnostic. Original member
addresses, raw keys, role/value types, domain shapes, stale references and
measured fit reasons remain typed through adapter and callback-context boundaries.
No alternate renderer or output path is attempted after failure. Fit misses
are typed layout outcomes; arithmetic, allocation, I/O, font and invariant
errors are immediately fatal. Layout exhaustion and observed cycles are
distinct from known fit conflicts.

Python DataError and RenderError retain the diagnostic, and original key/index
and typed-value queries use KeyError, IndexError and TypeError with the same
typed details. Index diagnostics retain the full original integer tuple and
report a domain shape only when a domain is known; standalone address factories
cannot invent one. Ambiguous complete pandas keys report the actual matching
column positions. Application callback and external lookup exceptions are
returned unchanged.
The error chain of OperationFailure includes the actual effect when an
operation has crossed an externally observable boundary.

Project-owned lengths/products/indices/capacities/spatial conversions are checked;
known first-party extents reserve fallibly, unknown input grows fallibly from
actual demand. Real serializer counts and parser lengths are retained.

### Scientific results from the accepted preparation

`Plot::render_with_results` and `Canvas::render_with_results` freeze the same
ordinary Output and retain ordered scientific entries from their actual
preparation. Each entry identifies its panel, consuming declaration and actual
group, if one is present. Scientific fields have producer-specific identities,
owned native values and explicit domains. Field lookup is typed; equal lengths
do not join independent domains. The result domain belongs to that result,
whereas SourceMembers reference the original captured sources and member slots.
Scientific summary domains retain their actual complete category and group
keys in preparation order. Explicitly supplied estimate status is retained
as an original scientific field (DataRole::EstimateStatus/ESTIMATE_STATUS),
aligned with the admitted estimate tuple. Absence of a status declaration
does not manufacture an input field.

An exact producer's `stat_result` prepares the scientific values without
font discovery, layout negotiation, scene capture or publication. Shared row
facets require an actual selected panel. Both Rust adapters forward these
operations, and Python exposes the actual result types with the same operation
options. Ordinary rendering does not retain scientific result collections or
extra member indices. Reading results and publishing the Output do not prepare
the science again.

A process-local `Stat::function` declares its outputs before evaluation.
Each custom `StatField` has an immutable identity, native column type and
optional physical unit. Cloning shares the identity; declaring another field
of the same name or adding a unit creates a new identity. A producer rejects
repeated names, built-in fields in a custom schema, undeclared outputs and
type mismatches. A measured numeric column converts to the declared unit;
bare numbers in that field are already in the declared unit. Field labels
are independent of declaration identity.

For an independently bound authored `Layer`, `Stat::compute(layer)` partitions
the actual source rows by observed keys in first-occurrence order and returns
one result per nonempty group in that order. Statistical layers use (group,
hue) in this order for results, selection and drawing, omitting unbound roles.
Two roles bound to one original field must agree on all selected rows and
contribute one group key. Ordinary line connection keys retain their own order.
It calls the function once per nonempty group, preserving input order,
validity, native measurements and optional record IDs. Missing partition keys
fail before any invocation. An authored layer may bind weights as numeric case
weights or as explicit exact frequencies (`Layer::weights(IntegerValues)` ->
`FitWeights::Frequency`), and independent sampling units with
`Layer::sampling_units(CategoryValues)`. Both roles retain original keys,
validity, slots, IDs, source identity and units through cloning, faceting,
rebinding and `data_roles`/`values` readback. The group view exposes exact
integer weights separately from numeric values (`StatGroup::integer`;
Python `g.values(DataRole.WEIGHTS)` returns the native `IntegerValues`),
sampling units as their original categorical/raw keys, and `StatGroup::axis`
never packs integers into `AxisValues`. Invalid frequency rows (missing or
negative counts) and missing or unavailable sampling-unit keys fail before
the callback with the role, original slot and bound row ID when available.
Column lengths must match. Numeric case weights keep their original
validity; the generic function does not silently drop or reinterpret them.
The callback builds its result through
`StatGroup::result`. It supplies each declared field once and one explicit
member relation per output row. `take` selects group-local positions and
retains the underlying source addresses and record IDs. Reading a field
through several roles contributes its original member once per selected
observation. Repeated positions in `take` preserve their order and multiplicity.
A pick reports `source_rows` only for a unique, aligned sequence of IDs;
the complete member relations remain available independently. A known empty
selection differs from an unavailable relation. A custom function returns one
fresh domain, even for a zero-row result. Stale selections or results from
another invocation fail. Errors and cancellation discard the operation's results.
Reading a declaration or an already computed result never invokes the function.

`Layer::stat` binds a producer to the input layer. `Layer::stat_result` and
`stat_result_with_operation` start a new computation and return one
`StatResult` for the unique observed group or the entire panel for a rank
or point reduction. For a per-group producer, several distinct groups fail
before invoking a callback and require selecting an original complete group
key with `Layer::stat_result_group(&GroupKey)` or
`stat_result_group_with_operation`. Selection validates all partition keys and
same-source roles before matching the exact group key: ambiguous, unknown and
no observed groups never invoke the callback, while an explicit selection
invokes only that group. A selected group's result may contain one or more
actual scientific domains; selection uses the group key, never the domain
count, and never mixes domains or defaults to another group. In a plot,
`after_stat` maps the producer's actual fields to point and line coordinates,
the abscissa and bounds of a ribbon, or the four ordered endpoints of a
segment template (`DataRole::{X0, Y0, X1, Y1}`). A segment template requires
all four coordinate mappings; `x0`/`x1` are horizontal positions and
`y0`/`y1` are vertical. Numeric, integer, category, raw-key, date, instant and
duration outputs are accepted for ordinary axis roles; interval fields may be
mapped to a ribbon band or a segment spanning interval endpoints, all from
that one domain. Every mapped coordinate of one element must belong to the
same actual result domain, even when two endpoints repeat one field or two
domains have equal lengths. A field belonging to another declaration fails
during binding, including when a setter changes a previously bound element.
Each plotted coordinate of a custom reduction needs an explicit mapping.
Source row numbers cannot be inferred by matching the lengths of an input and
a result.

The same segment template and a point marker can consume a summary table
through one shared `Stat::summary` preparation, preserving its original row
members and unit conversion for the endpoints and center. Supplied ranges use
one `Layer` with point `x`/`y` columns and endpoint `x0`/`y0`/`x1`/`y1` columns
together with `Element::segment_template()` and a marker; they compute no
statistic and expose no synthetic source members. An author range-strip
library composes these public primitives without registering a plot family.

### Recursive staged mappings and paint properties

`ElementMapping::target()` is a `MappingTarget::Data(DataRole)` for
coordinates and non-visual slots or `MappingTarget::Property(AestheticProperty)`
for a base visual property. `AestheticProperty` names the 23 declared visual
properties, including complete `StrokePaint`/`FillPaint` materials,
`PointColor`, line width/pattern/alpha, fill pattern/alpha, independent edge
and text properties. `Element::get_mappings()` returns the owned ordered
mapping declarations; editing a target replaces it in place.
`MappingExpression` is one immutable recursive value shared by Rust and Python:
direct `Input`, `Stat(StatField)`, `Literal`, `Property(AestheticProperty)`,
`Binary`, `Function`, `NormalizeMax`, `WithAlpha` replacements of the material
role coefficient (preserving gradient and texture spatial structure), `Mix`
interpolation of usable solid colors, and `Stage` with optional start input,
`after_stat`, and `after_scale` branches. Paint data branches accept the same
arithmetic, normalization and row-function subexpressions as coordinate
mappings; their projection runs once over every contributing group and panel,
preserves exact values, keys, units and declared partitions, and invokes each
callback once per result row with operation cancellation, retry and GC rules.
Simple mappings project `stat_field`, `scale_property`, `scale_alpha`, and
single start input without flattening the complete expression; simple getters
return `None` for branches they cannot describe losslessly.

Paint mappings cover point, line, segment, ribbon and crossbar elements.
An independent segment evaluates `stroke_paint` at its own source or result
row, including when the endpoints are statistical expressions. Its arrowheads
share the resolved stroke and its guide uses the line color channel.
`line_color` writes the
main stroke paint slot (including color-valued mappings); `fill_color` and
`point_color` accept color values only and reject non-solid paint materials;
`fill` accepts a complete paint expression, so
`fill=after_scale(AestheticProperty::StrokePaint).with_alpha(0.4)` derives a
complete material without converting gradients or textures to a solid color.
`after_scale` reads the same element's mapped baseline snapshot: fixed, theme,
level-of-member explicit overrides and earlier start/stat property mappings
participate, while an explicit member or local override of the same target
field wins over an older derivation. Reading a property whose material is
disabled or absent fails before drawing; reading another element's or a
name-matching property is never substituted. `stage` resolves every declared
branch at its own stage: original input references must resolve against the
layer's actual aligned bindings even when a later branch overrides them,
statistical branches produce the data-stage paint baseline, and `after_scale`
derivations read the same frozen baseline without overwriting one another.
Each branch accepts only references allowed at that stage, and nested stages
or wrong-stage references reject while the original categories, statistical
output fields, and base properties remain distinct types. Categorical and
continuous paint color scales are prepared once from each mapping's complete
actual domain across statistical groups, using exact raw keys and aligned panel
row masks; guides and materials bind the same keys and domains. Explicit Group
or Hue paint mappings prepare their own categorical legend from the actual
mapping keys, colors, material and effective alpha; continuous paint domains use
the existing native continuous guide path rather than substituting a repeated
`point_color` channel. A layer with no paint mapping adds no extra legend.
Reading the elements of an authored layer preserves each mark's source
bindings and statistical producer. `get_mappings()` marks each inherited
coordinate, connection key, size, width and single-column paint mapping with
`inherited=true` on the receiving mark. This includes the default count
mass-to-area mapping and the ordinary line's fallback to Hue when Group is
absent. Rank connects by Group and uses Hue for paint only on request.
Fixed properties have no mapping entry. An explicit selection of the same
field remains local. Readback does not turn inferred defaults into overrides.
A bound start names a specific binding revision; replacing that column or
importing its reference into a different layer requires rebinding. A directly
supplied vector retains its own values and identity. Portable recipes require
a layer binding for this input; a namesake column cannot stand in for it.
A bare string selects an unambiguous input name. `col[key]` preserves its
original selector, including the type of a table key or the signed index of
an array. Matching selectors by display text is forbidden.
Paint and staged mappings are retained in
full recipes with producer families, property names, alpha fractions, and
stage branches; readback restores the same native expression and reinstalling
it through the same element setter is valid. Mapped base properties never
retrain data scales or feed back into statistical inputs.

An element selects its row domain through the mapped coordinate fields.
All its coordinates and any mapped marker size must belong to the same
actual domain, even when two domains have equal lengths. Separate elements
may use separate domains of one result. An empty domain suppresses only
its own marks. Row IDs, member relations and picking use the selected
domain. All domains of a layer result share the producing layer and group.

After applying the visible layer's row selection in each panel, the drawing
pipeline prepares one result per observed group or one for the entire panel,
according to the producer. Each element reads the same
owning result in its own coordinate mapping. Automatic ranges and drawn marks
use these coordinates; display conversion leaves the callback's observations
and scientific outputs in their declared units. `render_with_results` retains
each result with its actual layer, panel and optional group. Exporting a process-local
producer to a portable recipe fails without executing it. Frozen output can
be reused after the producer is dropped.

**Arithmetic on statistical outputs.**

`MappingExpression` is an immutable tree. `Stat` selects the declared
field by identity. `Literal` broadcasts a typed scalar on the mark's
actual domain, which must be supplied by at least one output field.
All leaves of all expressions on a mark participate in domain checking.
`Binary` applies add, subtract, multiply or divide to aligned operands.
Missing operands propagate; an undefined point share is an error.
Numeric operands and results must be finite. A zero divisor fails.

Integer addition, subtraction and multiplication in the same representation
are exact. Ratios and mixed arithmetic use the exact integer operands.
An integer reaching a numeric coordinate must have an exact binary64
representation. Addition and subtraction require compatible units, or
two unmeasured operands. An affine conversion and the following sum or
difference round together. Differences between temperature readings or
between logarithmic positions have the matching interval unit. Products
and ratios require linear quantities. Time differences and shifts use
integer nanoseconds, with whole-day shifts required for calendar dates.

`NormalizeMax` divides by the maximum defined value on each selected
`DistributionScope` partition of this layer's actual results. It accepts
linear numbers and durations, requires a defined nonzero maximum and
produces a number with unit `1`. An occurrence of a plot has its own
partitions. Display conversion follows evaluation. Original fields, keys,
members and validity remain available on the unmodified result.

A `Function` names its `MappingTarget` and one or more ordered input
expressions. A data target must match the installed role, including for
a function nested in arithmetic. The callback receives a slice of
`MappingValue` in Rust and a tuple in Python. Keys retain their original
types. Counts and logical values retain integer and boolean types.
Measured real inputs carry their statistical units. A missing operand
propagates a gap without calling the function.

The producer's default field for the target supplies the coordinate
type and measurement unit. Where no such field exists, the first operand
supplies the numeric unit or axis type. On a categorical axis, a callback
returns original keys, including tuples and exact integers. Numeric keys
do not convert the axis to a continuous one. Other operands may provide
context such as a group key. Numeric output may be integer or real, with
a consistent type across rows. Return compatible quantities for measured
real coordinates. Conversion to the declared representation precedes
display conversion. A nonfinite value, a wrong target or an incompatible
type or unit fails preparation. Reading or copying the expression retains
the original callable without invoking it. A function is process-local:
full recipe export rejects it and frozen replay does not call it.

Portable mappings use one of `after_stat`, `literal`, `binary` or
`normalize_max`. Binary operands `left` and `right` and the normalization
operand `value` are recursive expressions. Full recipes retain the operator,
scope, original scalar type and any unit definition. Rebinding computes
the mapped values on the replacement results.

`Stat::rank` requires X, numeric Y scores and Group. One result per actual
panel compares every observed group at each X. A separate Hue is retained
as `DataRole::Hue` for explicit selection. It never partitions the comparison
or the paths. An explicit group query, weights, sampling units and comparison
keys are invalid. Each `(X, Group)` identifies one record; duplicates fail
with both source locations. Numeric signed zeros compare equal and instants
compare by exact time across display zones. Physical positions sort in
ascending order; categories and groups follow first appearance in the panel.

The default order is descending. For a tie occupying positions i through j
(one-based), `RankTies::Min` assigns i, `Dense` counts distinct scores
through the tie, `Average` assigns (i+j)/2, and `Ordinal` assigns i through
j in panel group order. Only `Average` uses a numeric column; the other rules
return exact integers. A missing score fails by default. Explicit `omit_null`
keeps its record with null score and rank, excludes it from the comparison
and breaks the corresponding path. Present nonfinite scores always fail.

`RankField::X` and `Group` form the key. `Score` retains the original unit
and validity, and `Rank` has unit `1`. The ordered table carries the actual
source slots, IDs and members. Marks default to X and Rank; a line connects
by Group, also selectable through `LineGrouping::group`. Display reversal
and member edits leave the computed order and ranks intact. Full recipes
record the tie rule, direction, missing policy and typed selections.

`Stat::bin` reduces the layer's numeric X observations and optional mass
weights by the same edge, closure, width, unit and population policies as
a sample Histogram. A row is identified within its group by the pair
`[BinField::Lower, BinField::Upper]` in statistical coordinates. The default
coordinates are `Center` and `Mass`, or `Center` and `CumulativeMass` when
accumulation is enabled. All marks consume the same table. An integer
field retains its declared unit when mapped to a coordinate or point size.

Each bin cites its own X and weight contributors in input order, including
zero-weight records. Frozen and picked points use `MemberKey::bin` with
the statistical edges and the actual group, independent of the fields
mapped to X and Y. An empty bin has a known empty membership. `Count` is
always an exact record count. `Mass` and `CumulativeMass` are exact integers
without weights; otherwise they use the original mass unit. Normalized
fields are missing for a zero denominator. A cumulative field leaves the
local fields and their memberships intact. The optional `Group` and `Hue`
fields retain the input key representation.

Split layers train edge populations and denominators on routed observations
within one plot occurrence. A selected group may need other edge populations
to determine admission to its denominator. The selection itself precedes
all callbacks. Full recipes use `kind="bin"` and retain the bin rule,
analysis space, rate measure, closure, cumulative direction, scope and
normalization. Width and edge callbacks are process-local.

`Stat::density` estimates a one-dimensional distribution from the layer's
finite numeric X observations and optional nonnegative relative weights.
The density and any cumulative probabilities use the same estimator,
bandwidth, kernel, support, evaluation grid and mass rules as sample Density.
Group and hue partition observations within actual panels. Grid sharing and
normalization are independent. A split layer pools only its own routed rows
within one plot occurrence. Sharing coordinates across panels fits each
participating group once. A single-group read resolves the key before fitting;
other groups need fitting only when they determine the chosen grid.

`DensityField::X` is the unique key of the non-null evaluation rows. Density
is per unit difference in X. `cumulative(true)` adds the dimensionless
`DensityField::Cumulative` and selects it as the default y coordinate.
Explicit mappings may still select `DensityField::Density`. Every node cites
the group's original X and weight members, including records with zero weight.
An explicit `DataRole::EvaluationGrid` has its own positional domain without
observation IDs. Full recipes encode `kind="density"` and bind `grid.points`
independently of the layer's observation columns. Custom bandwidths and
kernels are process-local.

`Stat::summary` reduces the finite y observations of each observed x in
each actual group, preserving input order within cells. Numeric and temporal
positions are ordered by their original values, using exact instant or duration
ticks. Category positions retain first-observed order. A null numeric input is
omitted jointly only under `omit_null`. Non-finite inputs and missing category
or sampling-unit keys are errors; unavailable sampling keys are rejected at
their original slot. The layer's own exact frequency or numeric case weights
and independent `sampling_units` keys are read without secondary lookup, and
are preserved on original slots, IDs, members and bootstrap draws. Built-in
summary recipes are portable together with those bindings. The `SampleView`
exposes the original position, dimensions, measurement unit, aligned weights,
units of resampling, slots and optional IDs. An interval callback also sees the
observed estimate. Only built-in estimates inherit the input unit; a custom
output unit is explicit.

Before computing, `StatFieldInfo::key_fields()` describes the row key
within a group: `[SummaryField::X]` or `[IntervalField::X,IntervalField::Level]`.
`nullable()` reports whether the producer permits missing values. An empty
key description or absent nullability means the producer does not declare it.
Only evaluation creates a real domain identity. Position equality and
bootstrap streams use one numeric zero and exact UTC timestamps; the first
observation retains its original sign or zone in the output.

The summary domain contains `SummaryField::{X,Estimate,N}`, the actual
`Group` and `Hue` fields when present, and `WeightSum` when weighted. N counts
retained records, including records with zero weight. Frequency sums are exact
integers. A single interval adds nullable absolute `Lower` and `Upper` columns.
SD and SE follow the sample bar rules. Bootstrap draws rerun the estimator
with their aligned observations. Percentile endpoints use numbers in `[0,100]`.
A weighted percentile interval endpoint shares the 0–100 lookup of
`Stat::percentiles(at)`, targeting the exact declared endpoint divided by 100;
unweighted endpoints retain type-7 binary64 interpolation.
A single retained observation supplies equal percentile endpoints at its value.

`DisplayInterval::levels` instead produces a second domain, in requested
level order and then position order. `IntervalField::{X,Level,Lower,Upper}`
and any actual `Group` and `Hue` fields describe this domain. Members at each
level are those of the corresponding cell. Each level must be distinct and
in `(0,1]`. Quantile endpoints use `(1-level)/2` and `(1+level)/2`, with type 7
on unweighted observations and the generalized inverse of the empirical CDF
on weighted observations. `Hdi` selects one shortest closed interval with at
least the requested empirical mass, resolving equal widths by the smaller
lower endpoint. Zero mass cannot supply a bound. Bands connect positions
only within one actual group, hue and level, drawing higher coverage first.
Independent intervals need not nest; the result reports the method and
whether the bounds nest at every position. `Element::ribbon(lower, upper)`
accepts two mapped bounds, `Element::ribbon_xy(x, lower, upper)` takes supplied
coordinates, and `Element::ribbon_template()` inherits layer roles.
A band level is addressed with `MemberKey::level` and the actual group if
present. Its membership covers the observed cells in position order.
Full recipes preserve the group qualifier on a member key as a nested
`group` array of original keys, separate from a whole-group selection.
The same preparation supplies the line,
the bands and the returned tables. Portable recipes preserve built-in choices
and the distinct summary and interval field families.

`Stat::percentiles(at)` and `Stat::percentiles_count(count)` request finite
unique probabilities in `[0, 100]` in declaration order, or `count >= 2`
equally spaced percentiles including both endpoints. `at` and `count` are
mutually exclusive declarations; `get_at()` and `get_count()` read back which
form was supplied. Rust constructors return `Result` and reject invalid
requests before binding. Both forms accept at most 1,000,000
nodes. Validate an explicit sequence as it is read and check the count before
allocating equally spaced nodes.

Each actual panel facet, explicit group and hue is one reduction unit over the
bound numeric `Y`; `x` is not required. A group's observations are ordered once
for all requested percentiles. The declaration fixes the actual lookup; the
0–100 output field is never read back to form a probability. Bound numeric case
weights or exact frequency weights use the empirical inverse CDF of the exact
cumulative mass, with no conversion of frequencies through binary64. For `at`,
each weighted target is the exact ratio of the declared binary64 percentile to
exact 100. For `count`, each node index has exact ratio `index/(count-1)`.
Unweighted explicit `at` retains the existing type-7 binary64 interpolation on
the declared value divided by 100. Unweighted `count` uses the type-7 rank
`(n-1)*index/(count-1)` directly as an integer quotient and remainder:
a zero remainder returns that order statistic, and a nonzero remainder
interpolates the adjacent order statistics through the numeric kernel using the
exact remainder ratio, without first forming a rounded 0–100 probability.
Missing or non-finite observations and weights are errors by default. Weights must be dimensionless, finite, nonnegative and have
positive total mass in the selected group; percentiles reject `sampling_units`
and `compare_key`. The result fields are
`PercentileField::{Percentile, Y, Group, Hue}`; `Percentile` is the requested
0–100 value, `Y` inherits the response unit, and `Group` / `Hue` appear when
those roles are bound. Every output row's `key_fields()` is the percentile
field and `nullable()` is false. The result domain keys are the requested
percentiles; every row preserves membership of the actual response and bound
weights, including zero-weight observations, without creating new observation
IDs or including unrelated display columns. Point and line elements can consume
the result through `after_stat`, defaulting their coordinates to the
percentile and response; multiple marks on one layer share one result per group.
Portable recipes preserve `at` and `count` declarations separately and the
percentiles field family.

`Stat::count_points()` and `Stat::unique_rows()` each produce one ordered
domain of observed cells per panel. Equality uses the bound input columns
in their original representations, before coordinate conversion, scales,
clipping or projection. A column with the same display label or paint can
still have a different original key. Row identity never joins the key
implicitly. Finite numbers compare exactly, signed zero compares equal,
and instants compare by UTC nanosecond. The first occurrence determines
cell order. Both operations retain each cell's source relations in input
order and return one whole scientific table from `Layer::stat_result`; an
explicit group query fails because these tables have no per-group split. A
`Drawing` with one unambiguous statistical result can compute it through
`stat_result` without a rendering operation. Point reductions accept numeric
mass. Explicit frequency weights and sampling units produce an error naming
the unsupported role. The output declarations omit those columns.

A count excludes the weight role from the key. `CountPointsField::Count`
is an exact integer including zero-weight rows. `WeightSum` adds finite
nonnegative weights in their additive unit, defaulting to one per row.
`Prop` divides by the weight in the same panel and explicit group, falling
back to hue and then the whole panel. Hue always contributes to cell identity.
For a zero denominator `Prop` is null and mapping that field to a size or
coordinate reports the group. An empty selection yields typed columns of
length zero, with no markers or size guide.
Explicit `omit_null` excludes missing observations and their weights together.
Non-finite values and missing grouping keys remain errors. Default point area
is proportional to mass with zero area at zero mass. An explicit statistical
point size selects its own field and scale. The guide uses the prepared
scale and domain. Distinct per-element size mappings have separate guides;
repeated uses of the same mapping share one guide.

Unique rows compare all bound columns, including weights and the optional
`CompareKey`. Nulls compare equal regardless of their physical contents.
Present NaNs form a distinct class. Each first representative retains its
original values, validity, logical slot and optional ID. The result exposes
`representative_slots` only for operations that retain actual rows. A point
picked from a statistical layer exposes the contributing `source_members`
and available original IDs. An aggregate has a result index, with no
editable source-row reference. A unique row can address its representative.

Full recipes preserve these built-in producers, the source selectors and
ordered element mappings. Each `after_stat` selection names its producer
family and exactly one dedicated `field` or retained input `role`. A size
mapping includes its scale. Rebinding computes fresh cells and membership.
Full recipes preserve authored-layer weights and independent sampling units:
`weights` uses the sample-bar `weight_kind` choice (`case` default, or exact
`frequency` integers with no floating-point conversion), and `sampling_units`
retains original category/raw keys. Reading and source replacement restore the
selectors and recompute results and memberships from the replacement rows.
Omitting `weight_kind` selects case weights. Style application
leaves the receiver's data bindings untouched. Process-local function
producers still fail export.

Fixed histogram edges are finite, strictly increasing coordinates in the
sample unit. The default intervals are left-closed and right-open, with the
final right endpoint included. `BinClosure::Right` assigns interior ties
to the preceding bin. Both outer edges are always included. This rule
applies in the original coordinate, before display conversion or reversal.
Validate the full sample first. Only admitted rows
contribute to bins, their denominator, the internal KDE and the sampled rug.
Omitting a row from these domains preserves every other original slot and
ID. Automatic edges must still cover all observations. A panel with zero
admitted observations has zero counts and undefined normalized fields;
requesting a normalized statistic requires positive mass. Display windows
do not alter membership or mass. Full recipes store the ordered coordinates
as `histogram_bins = { edges = [...] }`, mutually exclusive with `count`
and `width`. Rebinding recomputes the partition.

`HistogramBins::integers()` requires whole observations and covers every
integer from the minimum to the maximum, including gaps. Its edges are
half-integers. A fixed positive width w can be aligned by one finite
`boundary(b)` or `center(c)`. The edges are b + kw or c + (k − 1/2)w
for integer k, rounded once to binary64. Start at the greatest edge at
or below the minimum and continue through the first edge that covers
the maximum, with at least one bin. Reject nonfinite or indistinguishable
edges and requests above 1,000,000 bins. All observations in the chosen
edge population participate, including zero weights. Recipes declare
`histogram_bins = "integers"` or `{ width = 2.0, center = 1.0 }` (or
`boundary` in place of `center`), and `histogram_bin_closure = "right"`
for right-closed bins. Supplied geometry accepts no bin training rule.

`HistogramBins::width_function` and `HistogramBins::edges_function` are
process-local bin selectors evaluated with a short-lived `SampleView` of the
actual `bin_scope` population. The view keeps original observation order,
source slots, explicit row IDs, aligned optional masses including zero-weight
rows, the source measurement unit, and the selected partition keys via
`dimension`. Each required scope range is invoked once in first-seen source
order, including across facets, groups, shared normalization pools and
selected results; static rules and supplied geometry never invoke them. A
width function returns a finite positive width in the source unit in data
space. Under `BinSpace::Log10` it follows static fixed-width semantics and
returns a finite positive width in decades. An edge function returns finite
strictly increasing original-unit edges with length in `2..=1,000,001`;
under `BinSpace::Log10` the edges must be positive and remain distinct in
both coordinates. Returned edges behave as explicit fixed edges for the
scope: observations outside them do not enter masses, members, denominator
pools (including cross-group pools), the internal KDE or the rug, while
`BinClosure` still assigns admitted interior ties and both outer endpoints
remain included. Callback errors propagate unchanged. Width functions always
enclose all admitted observations; functions are not evaluated by recipe
capture, which rejects live functions in `histogram_bins`. Frozen results
and repeated publication reuse prepared edges without invoking callbacks.

Histogram binning uses the original coordinate by default. Selecting
`BinSpace::Log10 { reference }` specifies z = log10(x/reference), with a
positive finite reference in the source unit. Validate every source x,
including zero-weight and out-of-support rows, before grouping. Log
coordinates require a meaningful ratio scale and positive values. Integer
centers require data space. For a nonpositive logarithmic sample, fractional
integer-bin sample or unrepresentable half-edge, identify the original
observation slot and its row ID when supplied, including in grouped and
projected inputs. Train automatic, count, width and aligned
rules on z. Explicit edges remain in x. Use the original x intervals to
assign observations; report Lower, Upper, Center and Width on z, retaining
row correspondence when a decreasing physical conversion reverses the
geometry. Edges must be finite and distinct in both spaces. Changing the
reference translates the reported log positions and leaves unanchored
physical boundaries, membership and rates unchanged. An explicit anchor
denotes a coordinate relative to the specified reference.

`BinMeasure::Data` uses the width in the displayed physical variable for
density and frequency. `BinMeasure::Transformed` uses the width in z and
requires a transformed bin space. KDEs on the same axis are estimated
or supplied in x, and converted by multiplying by x ln(10) for rates per
decade. Changing the display scale alone never changes the statistic.
Per-decade rate geometry carries its own aligned positive `decade_widths`
for replay and integration, including after nonlinear display conversion.
The widths declare the rate measure even without a bin training rule.
Their unit is Δdecade. Keep a missing position unit distinct from an
explicit dimensionless position, including the KDE, bandwidth and rug.
Recipes retain `histogram_bin_space = { log10_reference = 1.0 }` and
`histogram_bin_measure = "transformed"`; supplied rate widths are an
optional numeric binding in the supplied bin domain.

Histogram weights are finite, nonnegative, aligned sample masses. Validate
every row and any additive weight unit before selecting a support. The
automatic edge estimator uses the original sample, including zero-weight
observations. Each admitted row contributes one record to `BinField::Count`
and its weight to `Mass`. Unweighted mass is an exact integer. Weighted mass
and its denominator use the original weight unit. For bin mass m, total D
and bin width d, the heights `count`, `frequency`, `probability`, `percent`
and `density` are m, m/d, m/D, 100m/D and m/(D d), respectively. Only the
last three require D > 0. Under a change of position units, frequency and
density preserve the mass or probability in the bin. Sampled rugs retain
zero-weight observations. The internal KDE uses the admitted positive
weights for both bandwidth and density, with the same estimator as Density.
The supplied KDE keeps its own domain, values and membership.

Sample histograms produce one bin table per observed combination of
`group` and `hue`, in first appearance order. Each group retains its own
sample slots and optional IDs. Hue controls bin color and the categorical
guide; a graphical group alone does not select a different color.
Select one result by its original key, or by the ordered pair (group,
hue). Two channels referring to the same field contribute one key.
`BinField::Group` and `BinField::Hue` contain the original bound keys
when present. Bin, KDE and rug domains all identify the same group.
A query for one group fits only that group's KDE. The binning and mass
populations still include every eligible observation. Supplied bin
geometry is self-contained and accepts neither grouping channel.

Sample histograms share automatic bin edges within a panel by default.
`bin_scope` may select individual groups, the entire plot, or the groups
that agree on chosen facet and grouping keys. Train the edges once from
the original values in that population. Explicit edges take precedence.
`normalization` independently selects the mass D of the current group
(default), the panel, the plot, or groups matching chosen dimensions.
Exclude observations outside explicit edges from every denominator. The
unscaled count and frequency fields are independent of the normalization.
An internal KDE uses the same population share W/D as the histogram, with
W the local admitted mass. A zero contribution to a positive population
requires no fit. Each supplied KDE retains its original ordinate.
Supplied bin geometry cannot train shared bins or denominators.

Histogram positions operate within a panel on completed heights, including
any cumulative scan and conversion of the position unit. `stack`, `fill`
and `dodge` require matching original edges. Diagnose the two groups and
the first differing edge before arranging the bars. A missing series
reserves its dodge slot unless `compact` is set. Use the declaration's
observed series order for both stacking and slot allocation, even when a
panel encounters the same series in another order.

`stack` starts at zero and adds each group's height at the same bin.
`fill` divides each prefix by the sum of the heights in that stack. A
zero total produces no ink. Compute each endpoint from the exact prefix of
the finite heights. Reject overflow or indistinguishable endpoints of a
positive contribution. The share axis defaults to unit `1` and accepts
positive ratio conversions such as `%`. The bin result retains its
statistical unit. A KDE or rug with statistical ordinates cannot use this
share axis. `stack` and `dodge` leave any such overlays at their original
coordinates.

`dodge` divides the actual bin on the displayed position scale. Its width
is the fraction of the bin occupied by the whole set of slots, in `(0, 1]`
(default 1). A `stack` or `fill` followed by `dodge` accumulates separately
within each selected dodge key. Draw and pick from the adjusted rectangles;
the scientific result, member key, group key and original rows still refer
to the entire source bin of that series.

`HistogramElement` selects how prepared bins are rendered: `Bars` (default,
filled rectangles), `Step` (stepped outline), or `FrequencyPolygon` (polyline
through bin centers). Changing `element` never alters bin edges, statistical
heights, normalization denominators, observation membership, `HistogramResult`,
accessibility summaries, or KDE/rug overlays. Both line elements use the theme
distribution line role (`marks.data_lines.density_line`) colored by the series
hue/accent and emit line legend keys for both discrete hue legends and mapped
per-bin `fill_alpha` explanatory legends, keeping the bin `AlphaTarget::Fill`
(`AlphaUnitKind::Bin`) channel independent of the KDE curve's `AlphaTarget::Line`
(`AlphaUnitKind::Single`) channel.

For `Step` and `FrequencyPolygon`, defined bins (excluding zero-denominator
`fill` bins where no share exists) are partitioned into contiguous runs where
consecutive bins share an exact finite positioned edge (`prev.x.1 == curr.x.0`,
treating `-0.0` and `+0.0` as the same edge without any epsilon). `Step`
traces each contiguous run along its positioned bin edges and displayed top
heights without redundant vertical drops to zero between adjacent shared-edge
bins; it rises from the displayed baseline at the start of a run and drops to
the baseline at the end of a run whenever `y_top != y_base`, while a zero-height
bin stays on the baseline. `FrequencyPolygon` connects consecutive bin centers
computed with the overflow-safe `f64::midpoint` of `(x0, x1)` (matching
`BinField::Center`) at their displayed top heights within each contiguous
run without fabricating outer bins or synthetic zero tails (for example,
non-uniform edges `[0, 1, 4]` have centers `0.5` and `2.5`). Disconnected
dodged subslots, single-bin histograms, and bins separated by zero-denominator
`fill` bins never connect across another group's slot or an undefined bin; an
isolated defined bin renders a horizontal segment spanning only its own
`(x0, x1)` at `y_top`. Within a multi-bin contiguous frequency polygon run, each
bin owns the sub-polyline between adjacent segment midpoints around its center,
so the union reproduces the exact center-to-center polyline while every emitted
bin retains `ElementRole::Bin`, its original `MemberKey::bin(lower, upper)`
(with group key when grouped), its `SourceRows` membership for picking, per-bin
`fill_alpha` (`AlphaUnitKind::Bin`), and manual `edit_elements` overrides.
`element_info` reports `GeometryKind::Line` for `ElementRole::Bin` under `Step`
and `FrequencyPolygon` (and `GeometryKind::Rectangle` under `Bars`). Horizontal
orientation, reversed axes, clipping, faceting, supplied `HistogramGeometry`,
KDE/rug overlays, and post-aggregation `position` apply identically. Both full
and style recipes preserve `histogram_element`.

For all three elements the member bounds are the edges in the original
histogram position unit, before conversion, dodging, or clipping. A decreasing
conversion reverses the **order** of the members with the displayed bins.
It does not rewrite the keys. For example, the bin `[1, 2]` kg keeps the
member key `(1, 2)` when the displayed bounds are `[1000, 2000]` g.
Floating bin edges identify signed zeros as the same boundary. Other raw
keys, including group keys, keep their existing exact identity. The result's coordinate columns describe the displayed unit.

Histogram accumulation is opt-in. `Cumulative::Forward` includes the current
bin and all preceding bins in the original coordinate. `Reverse` includes
the current bin and all following bins. Both directions leave bin members,
counts and individual masses unchanged. Accumulate the exact contributions
before division, display conversion, axis reversal or clipping. With
accumulation enabled, sample results add `CumulativeMass`,
`CumulativeProbability` and `CumulativePercent`. They hold C, C/D and 100C/D;
the last two are null for zero D. Frequency integrates to mass, density to
probability. Without a KDE overlay, the result geometry describes the
integrated ordinate and can be used directly without repeating the scan.
Supplied heights retain their original field and contribute only the
corresponding cumulative field.
Integrate supplied rates over actual widths. No denominator is inferred
from supplied values. Without a KDE overlay, a raw density KDE cannot share a
cumulative axis and supplied KDE heights require density bins; an explicit
overlay permits count, probability, percent and frequency axes and both
cumulative directions using the rules below.

`Histogram::kde_overlay` selects `KdeOverlay::MatchArea` or
`KdeOverlay::ExpectedBinMass`; the default is absent and preserves the legacy
`HistogramComposite::KdeAndRug` density triple plot and raw supplied KDE
behavior. A sample histogram with no composite fits its internal KDE for the
overlay without adding a rug; `HistogramComposite::KdeAndRug` retains its rug
and both internal and precomputed curve branches. A supplied geometry must
already carry its own KDE curve; its values and membership are never
re-estimated, normalized or replaced, and nondefault sample kernel or bandwidth
options remain rejected. Sample weights, admitted bin ranges, shared bin
scopes, normalization denominators, grouping and facets retain the ordinary
histogram policies. The raw KDE uses the histogram's positive admitted
weights and W/D share for internal estimates; supplied KDE keeps its own
ordinate. The `kde_raw` columns independently convert the raw density to the
target position coordinate and its natural inverse-position or Δdecade⁻¹ unit,
rounding that raw readback once; a nonzero raw conversion that rounds to zero
is rejected as underflow rather than zeroed. The displayed overlay is a
`DENSITY_CURVE` element with the curve's normal editable stroke and picking, not
sample observations.

`KdeOverlay::MatchArea` keeps the continuous curve. For a non-cumulative
histogram its actual display multiplier is `Σ(displayed bin height × measure
width)` on the final displayed axes, where the measure width is the displayed
physical bin width for `BinMeasure::Data` and the actual per-bin Δdecade width
for `BinMeasure::Transformed`; the raw KDE multiplied by the factor has the
area of the displayed bars (for equal width 2 and count total 10 the factor is
20). The displayed non-cumulative density combines the original source-unit
density, this exact multiplier and the absolute inverse display position
Jacobian `|dx_source/dx_target|`, including affine, nonlinear and decreasing
unit conversions, before one final displayed-value rounding; decreasing
conversions reverse the displayed nodes. For a cumulative histogram the
displayed line is the forward CDF or reverse survival integral, scaled by the
highest displayed cumulative bin height and reversed with decreasing display
coordinates; the direction follows the authored original-coordinate scan
independent of display axis reversal. When an internal estimate already carries
the W/D population share, the exposed multiplier is the quotient applied to that
raw curve so the displayed result still matches the bars. Transformation of the
displayed curve does not alter bin counts, members, denominators or supplied
KDE rows.

`KdeOverlay::ExpectedBinMass` integrates the KDE probability over each original
bin in its measure (physical source/display interval for data rates, log10
interval for transformed per-decade rates) and multiplies by the population.
For sample histograms the local positive sample mass is split by the
conditional bin probabilities; normalized statistics divide by the actual
normalization denominator D, using the displayed physical or decade width for
frequency and density. For supplied geometry, where no sample denominator
exists, the represented population is inferred from the supplied raw,
pre-cumulative heights: count, probability and percent use their raw height
sum, while frequency and density use `Σ(raw height × measure width)`. The
resulting expected bin values are converted with the same bin statistic and
target-unit rules as the bars. In a cumulative histogram, expected increments
are scanned inclusively in the authored direction; an axis reversal keeps the
values attached to their bins. The displayed overlay is one derived polyline
node per displayed bin center in the displayed statistic unit; these nodes are
prepared expectations, not source records, and for supplied curves integrate
the supplied density values without re-estimating them. A supplied curve is
integrated piecewise-linearly and is not rescaled to unit area.

Exact rational arithmetic preserves supplied piecewise-linear bin and cumulative
integrals from the binary64 node/value operands; a bin needs at most two partial
endpoint node segments plus middle whole segments, bounding its denominator
growth. Do not round a segment, bin fraction, population product, width quotient
or cumulative prefix before the final displayed ordinate. Expected-bin values
keep the exact fraction through population/denominator and width division and
through affine/ratio display conversion, rounding each displayed height once.
Match-area accumulates `Σ(displayed height × width)` from exact products and
combines the exact multiplier, original density and position Jacobian before
final displayed node rounding for non-cumulative curves, or exact cumulative
values and multiplier for cumulative curves; `kde_raw` remains the separately
rounded natural-unit raw columns. The exposed `kde_scale` is the binary64
rounding of that exact multiplier, so an unrepresentable nonzero multiplier can
round to zero while a representable final displayed node remains nonzero.
Numeric scaling rounds a nonzero final value that underflows binary64 to zero;
an overflowing final value fails instead of claiming a finite result. A unit
conversion of a nonzero raw or displayed density whose final conversion rounds
to zero is rejected under `10_SCIENTIFIC_UNITS.md` instead of being zeroed.

Histogram sample preparation retains exact integer counts, bin membership and
the denominator only when scientific results are requested. Its HistogramResult
shares bin fields and the native geometry, retains the actual KDE bandwidth
when computed, and distinguishes bin, curve and rug domains. A supplied bin
height retains its actual declared statistic; missing sample counts, sample
denominators and estimated bandwidths are not inferred. Its source membership
identifies the supplied rows. Without an overlay, a returned HistogramGeometry
can itself be supplied to another histogram without re-binning. With an overlay,
geometry contains the actual displayed overlay curve and displayed bin heights
as display readback, not raw density input; supplying that geometry directly is
rejected rather than treating the curve as raw density or scaling it twice. To
re-supply raw KDE data, construct fresh geometry from the bin columns and
`HistogramResult::kde_raw()` density columns in displayed coordinates and natural
density units, preserving any explicit dimensions, decade widths or rug. The
result also exposes `kde_overlay`, the actual `kde_scale` for match-area
scaling, and `kde_raw`. The KDE result domain retains the raw KDE nodes and
original members, not the derived expected-bin centers. Full recipes store
`histogram_kde_overlay = "match_area"` or `"expected_bin_mass"`; overriding
the geometry component or statistic changes the scientific inputs without
synthesizing samples. Overlay scaling does not stack or fill histogram bars;
those are shared position operations.

Standalone one-dimensional ECDF consumes finite numeric samples and an optional
row-aligned finite nonnegative mass column. Additive weight units are retained
for count values; proportion and percent are dimensionless or percentage
values. Sorting is stable and merges equal finite values (including signed
zeros) into one jump while retaining every original member, including
zero-weight rows. `EcdfTail::AtOrBelow` is the ordinary right-continuous
`X <= x` cumulative share, `Above` is the strict `X > x` complement, and
`AtOrAbove` is the inclusive `X >= x` reverse tail. `complementary` and an
explicit `tail` are mutually exclusive declarations. A full recipe preserves
even an explicit `false` or `at_or_below` so rebinding keeps the same
validation for later edits. Normalization uses the
declared `DistributionNormalization` population; the shared-denominator
complement is always computed exactly as `(W - C) / D` from the group's own
total `W`, never by subtracting a group share from one. A zero-mass observed
group contributes zero under a positive pooled denominator; a required
nonpositive denominator fails with the group and option. An `EcdfResult`
carries the actual display `x`, each jump's original mass,
selected tail values, tail, statistic, denominator, Group/Hue keys and member
relations in `EcdfField::{X,Mass,Values,Group,Hue}`; a frozen output and its
result are not recomputed. Coordinates convert to display targets without
swapping the inequality or changing members; a strictly decreasing target
reverses the displayed jump order and flips the step continuity, while
collapsing distinct jump coordinates fails. Every actual jump is drawn from
its preceding baseline: ordinary curves begin at zero, strict reverse curves
begin at the group's total statistic, and the inclusive reverse curve drops to
zero after its final jump; automatic ordinate ranges include those baselines.
In original coordinate order the drawn line has no jitter, uses
right-continuous steps for ordinary and strict reverse tails and
left-continuous steps for the inclusive reverse tail, and records its original
source members for picking.

### Two-Dimensional Stem (`Plot::stem`)

`Plot::stem(position, value)` constructs a native two-dimensional stem
(lollipop) plot with authored `DataRole::Position` (`AxisValues`: categorical,
raw-key, numeric, Gregorian date, exact UTC instant, or exact duration),
`DataRole::Value` (`NumericValues`), and optional per-observation
`DataRole::Baseline` when bound via `Baseline::values(...)`. Constant baselines
(`Baseline::constant(...)`) and the default zero baseline are configuration
rather than a bound data role.

- **Orientation & Head.** `Orientation::Vertical` (default) maps `position` to
  the horizontal axis and `value` to the vertical axis; `Orientation::Horizontal`
  swaps displayed axes without altering data roles. `StemHead::Circle` (default)
  draws each stem segment (`ElementRole::Stem`, `GeometryKind::Segment`) and
  scientific circular endpoint (`ElementRole::StemHead`, `GeometryKind::Point`);
  `StemHead::None` draws only stems and emits no `ElementRole::StemHead`.
  Open axis breaks cut the stem and reference line into visible pieces.
  The head belongs only to the actual endpoint, including a retained boundary;
  cuts never manufacture heads. All retained pieces keep the observation ID.
- **True Baseline & Nonlinear Domains.** The default baseline is true zero in
  the value axis's source unit, converted to the effective display unit when a
  unit transform is active. Automatic value-axis ranges include both values and
  resolved baselines. Nonlinear value scales (such as `Log10`, `Log`, `Logit`,
  or custom functions) reject out-of-domain baselines (including default zero on
  logarithmic axes) rather than silently substituting an axis minimum.
- **Identity & Shared Capabilities.** Duplicate positions are preserved without
  aggregation or deduplication. Stems and heads carry exact original
  `(row_slot, row_id)` and group/hue keys with no pseudo members, and connect to
  shared picking, local edits, clipping, freezing, faceting, cross-layer
  overlays, and full recipe roundtrip / source rebinding.

### Two-Dimensional Errorbar (`Plot::errorbar`)

`Plot::errorbar(x, y, arms)` constructs a standalone two-dimensional Cartesian
errorbar plot with authored `DataRole::X`, `DataRole::Y` (`AxisValues`: numeric,
Gregorian date, exact UTC instant, exact duration, categorical, or raw-key), and
one composite `DataRole::ErrorArms` (`ErrorArms` / `RangeErrors` /
`BooleanBinding`, distinct from `stats::ErrorBar`). At least one error axis (`X`
or `Y`) is required, and each axis selects exactly one of `RangeErrors::symmetric`,
`RangeErrors::offsets(minus, plus)`, or `RangeErrors::endpoints(lower, upper)`,
plus optional `BooleanBinding` censoring flags (`lower_only`, `upper_only`) and
optional fallback physical unit. Only explicit scalar magnitudes broadcast;
aligned vector and Boolean inputs must match the observation count. Composite
readback preserves actual axes, branches, scalar/column forms, Boolean flags,
source domains/members, and units without flattening into synthetic roles or
presenting computed endpoints as original inputs.

- **Center, Caps, Order & Styling.** `ErrorbarCenter` defaults to `Point` and
  also supports `Line`, `LinePoints`, and `None`; `ErrorbarCenter::None` retains
  all parent source records and validates every row before interval selection.
  `ErrorbarCaps` selects `Theme`, `None`, or `Px(width)` in CSS pixels.
  `ErrorbarArmOrder` selects `BelowCenter` (default) or `AboveCenter`. Explicit
  `arm_color`, `arm_width` (CSS px), `arm_pattern`, and `cap_width` (CSS px)
  configure arms, caps, and limit markers with full getter readback.
- **Validation, Per-Axis Interval Selection & Domains.** Every parent row's
  error values, limit flags, units, temporal arithmetic, precision-collapse
  checks (rejecting any nonzero error or distinct endpoint pair that collapses
  to the center in source space or display conversion while allowing true zero),
  and nonlinear endpoints validate prior to `IntervalSelection` (so a negative
  offset or collapsed arm on an unselected row is rejected even when
  `center = None`). Bare numeric scalar operands capture their physical
  `reference_unit` from the axis's source unit (`U.difference()` for offsets,
  `U` for endpoints) without governing bound columns, preserving scalar units
  across recipe round-trip and compatible source replacement. Shared
  `interval_selection` and per-axis `interval_selection_on`
  (`AxisRef::X` / `AxisRef::Y`) select arms by original observation slot, ID,
  mask, or coordinate rule, with `IntervalDomain::Full` vs
  `IntervalDomain::Drawn` controlling whether omitted arm extents contribute to
  automatic axis limits.
  Shared `center` and `intersects` rules apply in each armed axis's source
  coordinates. When the references differ, recipes retain each axis's own
  unit for rebinding. A scientific overlay that contributes to an automatic
  temporal axis includes its eligible arm endpoints in the exact time domain.
- **Clipping, Censoring Limits & Reversed / Decreasing Axes.** Window bounds and
  open axis breaks clip arm segments through the shared break-splitting engine;
  a visible arm spanning a window emits only the clipped interval segment with
  no fabricated center mark, cap, or limit arrow at clip boundaries. `lower_only`
  and `upper_only` choose their active arm half, one-sided automatic domain,
  limit identity (`ElementSide::Lower` / `Upper`), and directional
  `ElementRole::LimitMarker` arrowhead in the original source quantity
  direction (reversing screen direction on reversed axes and reversing display
  direction under decreasing unit conversions via `Converter::is_decreasing()`;
  two-sided `ElementRole::ErrorCap` retains original source-lower / source-upper
  sides; when both limit flags are true, both halves carry limit markers).
- **Elements, Position, Facets & Recipes.** `ElementRole::Point`,
  `ElementRole::Line`, `ElementRole::ErrorBar`, `ElementRole::ErrorCap`
  (`ElementSide::Lower` / `Upper`), and `ElementRole::LimitMarker`
  (`ElementSide::Lower` / `Upper`) carry distinct `axis` (`AxisRef::X` /
  `AxisRef::Y`), `side`, `(row_slot, row_id)`, and group/hue keys across
  `elements()`, `edit_element()`, `render_for_picking()`, `Position` (dodge /
  nudge / jitter), row/column/wrap facets (including non-contiguous facets),
  overlays, `Canvas`, frozen replay, and full recipe round-trip / source
  replacement.

### Standalone Rugplot (`Plot::rugplot`)

`Plot::rugplot(value)` constructs a standalone one-dimensional marginal rugplot
with authored `DataRole::Value` (`AxisValues`: numeric, Gregorian date, exact
UTC instant, exact duration, categorical, or raw-key). Each admitted
observation owns one tick (`ElementRole::Rug`,
`GeometryKind::Segment`) at its original value in declaration order (color
mapping by `hue` never reorders drawn ticks), preserving duplicates,
`(row_slot, row_id)`, `StatisticalGroups` `(group, hue)` keys (folding when one
field serves both roles and keeping distinct fields independent), and
`SourceMembers` pointing to the installed `DataRole::Value` domain and original
slot (retaining explicit `SourceRows` without fabricating missing IDs or a
second data coordinate). Tick length is a panel-span fraction and never encodes
a data weight.

- **Edge, Length & Baseline.** `side` (`AxisSide::Bottom` default, `Top`,
  `Left`, `Right`) selects the hosting panel edge and assigns the value axis
  (`X` for `Bottom`/`Top`, `Y` for `Left`/`Right`). `length` defaults to the
  active theme's `marks.extents.sampled_rug_height` (`RelativeSpacing`) or an
  explicit `RelativeSpacing` in `[0, 1]`; zero length emits no segments, and
  values outside `[0, 1]` are rejected. `baseline` defaults to
  `RugBaseline::Edge` (anchored on the physical panel edge, extending inward by
  `length`), or accepts `RugBaseline::Coordinate(f64)` (finite coordinate on the
  perpendicular axis, validated against that axis's scale). A coordinate
  baseline keeps the same inward direction. Clip the resulting segment to
  the panel and remove the open gaps in the perpendicular axis before
  recording picks. All retained pieces share the observation; a fully
  excluded tick has no pick.
  An edge tick contributes only its observed value to axis training. A
  coordinate baseline also contributes its perpendicular coordinate. Tick
  length and the local display fallback cannot extend a shared domain.
- **Scales, Breaks, Facets & Editing.** Numeric observations follow the value
  axis's unit conversion and scale domain (`Log10` rejects non-positive values).
  Observations strictly inside an open axis break are omitted while surviving
  observations retain their original `row_slot` and `SourceRows` IDs. Non-
  contiguous facets preserve original row IDs and shared hue/group ordering.
  `ElementRole::Rug` supports stroke/line edits (`line_color`, `line_width`,
  `line_pattern`, `line_alpha`, `visible`, etc.) independently of `length`, and
  participates in recipes (`rug_side`, `rug_length`, `rug_baseline`), style
  transfer, scientific overlays, freezing, and all output devices.

### Observation Strip (`Plot::strip`)

`Plot::strip(category, value)` constructs a native individual-observation strip
plot with authored `DataRole::Category` (`AxisValues`: categorical, raw-key,
numeric, Gregorian date, exact UTC instant, or exact duration) and
`DataRole::Value` (`NumericValues`).

- **Projection, Orientation & Native Scale.** `Orientation::Vertical` (default)
  maps `category` to the horizontal axis and `value` to the vertical axis;
  `Orientation::Horizontal` swaps displayed axes without altering data meaning.
  With `native_scale(false)` (default), `category` maps into discrete category
  slots; with `native_scale(true)`, numeric or temporal `category` values
  project at their true physical coordinates and units while pure string or
  raw-key categories remain discrete.
- **Shared Position & Scatter Pipeline.** `Plot::strip` reuses the shared
  `Position` and scatter point projection, color, size, outline, alpha, label,
  editing (`ElementRole::Point`), and picking pipelines. Default placement is
  `Position::identity()`. Default
  `Position::jitter()`, `Position::dodge()`, and `Position::jitter_dodge()`
  displace along the category axis (`X` when vertical, `Y` when horizontal)
  using each observation's stable `row_id` (or source slot) and bound
  `group`/`hue` keys. `PositionOffset::Data` is rejected on categorical axes.
- **Identity & Composition.** Every observation retains its exact original
  row slot and any supplied row ID. Picked points report the original category
  and value sources, including after placement, filtering and faceting. The
  plot supports overlays, Canvas layout and recipe capture and rebinding.

### Eventplot (`Plot::eventplot`, `Plot::eventplot_sets`)

`Plot::eventplot(time)` constructs a flat eventplot (`DataRole::Time`, with
optional `.lane(lanes)` exposing `DataRole::Lane`; single-lane inputs never
synthesize a fake `DataRole::Lane` column). `Plot::eventplot_sets(sets)`
constructs an eventplot from independent ragged keyed lanes, preserving empty
lanes, original `RawKey` order, duplicate timestamps, and per-lane
`DataRole::Time` domains. Each admitted event owns one tick
(`ElementRole::Event`, `GeometryKind::Segment`) in original observation order,
retaining `(row_slot, row_id)`, optional `hue`/`group` keys, and exact
`SourceMembers` for picking.

- **Orientation, Style Length & Per-Lane Raw Extents.** `orientation` defaults
  to `Orientation::Horizontal` (time on X, lanes on Y) and also supports
  `Orientation::Vertical` (time on Y, lanes on X). Fixed `.length(...)`
  (`RelativeSpacing` in `[0, 1]`, or default when omitted) is style-only.
  Independent per-lane `.line_offsets(offsets)` (`DataRole::LineOffsets`,
  position coordinates aligned to lane count `k`, not event count `n`) and
  `.line_lengths(lengths)` (`DataRole::LineLengths`, nonnegative numeric or
  duration delta lengths aligned to `k`) place lane `i` at `[center_i -
  length_i / 2, center_i + length_i / 2]` in raw source units before converting
  endpoints to the lane axis display unit. Empty lanes remain present in the
  lane axis domain and categorical labels.
- **Scales, Breaks, Facets, Overlays & Recipes.** Numeric and exact temporal
  inputs follow their axis scale and unit contracts; events inside open axis
  breaks are omitted without disturbing surviving observation IDs. Clip
  both fixed-length and data-length ticks at the lane window and open breaks.
  All visible pieces retain the same event identity and source members.
  For both Eventplot and Rugplot, a fixed categorical observation axis
  uses first appearance across the input; a free axis uses the panel rows.
  `ElementRole::Event` supports stroke/line edits (`line_color`, `line_width`,
  `line_pattern`, `line_alpha`, `visible`, etc.) and participates in facets,
  scientific overlays, freezing, all output devices, and recipe capture/rebind
  (`events` and `sets` input modes, `orientation`, `event_length`).

### Dotplot and Equal-Probability Quantile Dotplot (`Plot::dotplot`, `Plot::dotplot_bins`, `Plot::dotplot_bin_edges`, `Plot::dotplot_quantiles`)

`PlotKind::Dotplot` (`kind::Dotplot`) covers binned observation/count dotplots
and equal-probability quantile dotplots in one standalone family with mutually
exclusive input and statistical modes, emitting `ElementRole::Point` marks
without introducing a second renderer or duplicating statistical kernels:

- **Sample Binned Dotplot (`Plot::dotplot(v)`):** Defaults to per-group
  Wilkinson dot-density (`DotplotBinning::dotdensity()`, `DistributionScope::Group`,
  `StackDirection::Up`) scanning sorted raw sample values (`x >= bin_start +
  bin_width`, bin center = midpoint of bin extremes; automatic width `span / 30`
  rejects zero-span scopes). Fixed-edge `DotplotBinning::histodot(...)` reuses
  the shared histogram edge engine with `BinClosure::Left` / `BinClosure::Right`.
  Shared binning (`bin_scope(Panel | Plot | By)`) is independent of mark
  stacking (`Position::Identity`, `Position::Stack`, `Position::Dodge`).
  Unweighted sample dots retain original `(row_slot, row_id)` identity; exact
  nonnegative integer frequency weights emit `MemberKey::repeat(row_id | slot,
  ordinal)` while preserving `row_id` lineage (non-integer, negative, or
  budget-exceeding counts fail before allocation). `render_with_results()`
  produces `ScientificResult::Dotplot(DotplotResult)`.
- **Supplied Bins (`Plot::dotplot_bins(centers, counts)`, `Plot::dotplot_bin_edges(edges, counts)`):**
  Accept only exact nonnegative integer counts and expose only the real roles
  (`DataRole::Center` + `DataRole::Count` or `DataRole::Edges` + `DataRole::Count`,
  never fabricating `Center` for edge inputs or observation `Value` rows). Dots
  carry `MemberKey::repeat(Index([bin]) | Bin(lo, hi), ordinal)` and trace to
  supplied bin slots; `source_rows` is rejected. For edge inputs, bin `i`
  cites count `i` and both edge slots `i` and `i+1` in their own domains.
  A zero-count bin retains this relation in the result and emits no mark.
- **Equal-Probability Quantile Dotplot (`Plot::dotplot(samples).quantiles(k)?`, `Plot::dotplot_quantiles(probs, q)?`):**
  Represents `k` equal-probability midpoints `(i + 0.5) / k` (each dot carries
  probability mass `1 / k`, never an observation count) and is mutually
  exclusive with binning (`binning`, `bin_scope`) and supplied count modes.
  Sample mode reuses `OrderedSample` (exact unweighted type-7 interpolation or
  weighted mass generalized inverse with case/frequency weights); supplied mode
  validates the exact midpoint set `{(i + 0.5) / k}` (rejecting duplicates,
  arbitrary quantiles, or scaled percentages). Supports
  `QuantileDotLayout::{Stack, Weave, Swarm}` (`Swarm` reuses beeswarm packing),
  preserving `ElementRole::Point`, original group keys, `MemberKey::level(p)`,
  and `QuantileDotResult` (`sample_count = Some(n)` vs `None`).
- **Geometry, Breaks, Units, Edits & Recipes:** `dot_size`, `stack_direction`
  (`Up`, `Down`, `Center`, `CenterWhole`), `stack_ratio`, and `orientation`
  (`Horizontal` default or `Vertical`) adjust display geometry only without
  altering underlying bin assignments, counts, quantile values, or member keys.
  Binning and quantile computation execute in author units before display unit
  conversion; dots falling inside open axis breaks are clipped without altering
  scientific results. Supports point styling, `edit_elements` (by `row_id`,
  `group`, `MemberKey::repeat`, and `MemberKey::level`), non-contiguous facets,
  overlays, Canvas composition, and recipe capture/rebind (`samples`, `bins`,
  `bin_edges`, `quantiles` input modes).

### Area, Ribbon, and FillBetween (`Plot::area`, `Plot::ribbon`, `Plot::fill_between`)

`Plot::area(x, value)`, `Plot::ribbon(x, lower, upper)`, and
`Plot::fill_between(x, first, second)` are three distinct exact plot families
backed by one shared single native filled-region preparation and geometry
engine. Each family accepts numeric, exact temporal (`DateValues`, `TimeValues`,
`DurationValues`), or categorical/raw-key predictor `x` and numeric response
columns (no synthetic center or hidden wrapper around another family), groups
by observed `(group, hue)` pairs in first-observed order, sorts each group by
original predictor order, and rejects duplicate `x` within the same group and
panel.

- **Data Roles, Element Roles & Options.**
  - `Area`: `DataRole::X`, `DataRole::Value`, optional per-observation
    `DataRole::Baseline` (`Baseline::constant(0.0)` default, `Baseline::constant(c)`,
    or `Baseline::values(col)`), `FillInterpolate::{Linear, StepPre, StepPost, StepMid}`
    (default `Linear`), `Orientation::{Vertical, Horizontal}` (default `Vertical`),
    emits `ElementRole::Area` (`FillRole::DensityArea`). Nonlinear response axes
    (such as `Log10`) reject the implicit `0.0` baseline and require an explicit
    in-domain baseline.
  - `Ribbon`: `DataRole::X`, `DataRole::Lower`, `DataRole::Upper`, optional
    aligned boolean `DataRole::Where` via `.where_true(mask)`, `FillInterpolate`
    (default `Linear`), `Orientation` (default `Vertical`), emits
    `ElementRole::Band` (`FillRole::LineBand`). Requires `lower <= upper` at
    every present observation in original source units; `lower > upper` is an
    `Error::Data` citing the offending source row.
  - `FillBetween`: `DataRole::X`, `DataRole::First`, `DataRole::Second`,
    optional `FillCondition::{Above, Below, Mask(BooleanValues)}` (default
    unconditioned full fill; `DataRole::Where` is exposed only for `Mask`;
    Python `condition=` and `where=` are mutually exclusive), `FillInterpolate`
    (default `Linear`), `Orientation` (default `Vertical`), emits
    `ElementRole::Area` (`FillRole::DensityArea`).
- **Crossings, Step Boundaries, Masks, Missing Values & Empty Results.**
  - Nonfinite `±inf` coordinates or baselines fail with `Error::Data` naming
    the source row. Missing (`None` or `NaN`) response or baseline entries break
    contiguous runs without interpolating across gaps; isolated singletons
    retain axis training without emitting polygons.
  - `FillInterpolate::Linear` computes exact curve crossings `(x*, y*)` in
    original source coordinates (`BigInt` binary64 arithmetic for numeric axes
    and exact `i128` clocks for temporal axes) before display unit conversion or
    axis projection, splitting every sign-changing linear span into simple
    non-self-intersecting polygons (and selecting the exact sub-span for
    `FillCondition::Above`/`Below`).
  - `StepPre`, `StepPost`, and `StepMid` switch strictly at the horizontal step
    boundary (`x0`, `x1`, or exact source midpoint) without fabricating diagonal
    crossings. `StepMid` requires an interpolable numeric or temporal predictor
    axis and is rejected on categorical predictors.
  - Boolean masks (`Ribbon::where_true`, `FillCondition::Mask`) fill an adjacent
    pair `(a, b)` if and only if both endpoints evaluate to `Some(true)` (`false`
    and `None` do not fill, and no zero crossing is extrapolated).
  - Completely empty or all-missing inputs fail with `Error::Data`, whereas
    valid observations that yield zero filled spans (such as an all-false mask,
    alternating `[true, false, true]` mask, unsatisfied `Above`/`Below`, or
    isolated singletons) train axes normally and render zero faces cleanly.
- **Clipping, Styling, Picking, Composition & Recipes.** Physical windows and
  simultaneous X/Y open axis breaks clip polygons in display-data space
  (re-subdividing curved edges on nonlinear scales or nonlinear unit maps).
  Post-clip polygons are retained only when their exact signed twice-area
  (`BinarySum`) is nonzero, so spans touching a window or break boundary only
  along a line or at a point emit no degenerate fill, pickable member, or
  synthetic boundary edge (while preserving real shapes under large
  translations and extreme magnitudes). Each emitted face carries its real
  `GroupKey`, `MemberKey::segment(start, end)`, and `SourceMembers`;
  `source_rows` is populated only when explicit or inherited row IDs are bound
  and remains `None` otherwise. All three families support `edit_element`
  styling (fill color/paint, fill alpha, outline, visibility), facets
  (including non-contiguous panel rows), overlays, `Canvas` layout, freezing,
  all output devices, and Full/Style recipe capture and source rebinding
  (including rebinding `baseline` columns and `where` masks).

### Timeline (`Plot::timeline`, `Plot::timeline_durations`)

`Plot::timeline(start, end)` (`DataRole::Start`, `DataRole::End`) and
`Plot::timeline_durations(start, duration)` (`DataRole::Start`,
`DataRole::Duration`) construct horizontal interval spans
(`ElementRole::TimelineSpan`) on a numeric or exact temporal X axis (`Date`,
`Timestamp` including CF time, or `Duration`). `End` and `Duration` are
mutually exclusive; duration mode preserves `DataRole::Duration` without
synthesizing a raw `End` column. Reversed intervals (`end < start`), negative
durations, overflows, and non-zero spans that collapse under floating-point or
display conversion are rejected with the original source row. Zero-duration
intervals (`start == end` or `duration == 0`) remain visible and pickable as
vertical instantaneous strokes.

- **Categorical Lanes & Isolated Packing.** Without `.lane(...)` or
  `.lane_extent(...)`, all spans share one implicit categorical lane without
  fabricating `DataRole::Lane`. With `.lane(lanes)`, categorical lanes follow
  first-seen order (shared across facets when Y is shared, or panel-local when
  Y is free) while preserving exact `RawKey` identities. `TimelineOverlap::Overlay`
  (default) draws spans in source order on the lane band. `TimelineOverlap::Pack`
  assigns deterministic non-overlapping sub-rows independently within each lane
  (stable by `(start, end, row_index)` in raw coordinates), leaving times
  unchanged and preventing one lane's overlaps from altering any other lane's
  placement.
- **Per-Entity Horizontal Bar Extents.** `.lane_extent(lower, height)?` binds
  paired per-entity `DataRole::LaneLower` (numeric or exact temporal position)
  and positive `DataRole::LaneHeight` (numeric delta or positive `DurationValues`),
  placing each span across `[lower_i, lower_i + height_i]` on the Y axis.
  `lane_extent` is mutually exclusive with categorical `.lane(...)` and with
  `TimelineOverlap::Pack`.
- **Identity, Clipping, Composition & Recipes.** Each span retains its exact
  `(row_slot, row_id)` (never fabricating `source_rows` when no explicit row IDs
  were bound), optional `hue`/`group` keys, and aligned `SourceMembers` covering
  its active observation roles. Spans clip in data space against explicit X/Y
  windows, reversed axes, and open X/Y axis breaks before projection, with all
  surviving pieces keeping the same span identity. `ElementRole::TimelineSpan`
  supports fill, stroke, alpha, and visibility edits and participates in facets,
  scientific overlays, Canvas/freezing, all output devices, and recipe
  capture/rebind (`endpoints` and `durations` input modes, `overlap`).

### Euler and Venn (`Plot::euler`, `data::SetMembership`)

Euler uses the same observation, weight, missing-value and supplied-entry
algebra as UpSet. `EulerResult` aligns `region_keys`, `region_counts` or
`region_mass`, `areas`, `region_error` and `members` over every nonempty
subset in canonical set order, including zero targets. A region includes
only points inside **exactly** those sets. All-false observations and the
optional population total never contribute area. `members_for` selects by
original keys; supplied entries do not create observation rows.

- `EulerMode::Euler` (default) requires a positive union. For exclusive
  areas `A` and quantities `w`, each error is `abs(Aᵢ/ΣA − wᵢ/Σw)`;
  `diag_error` is their maximum. With `β = Σ(Aᵢwᵢ)/Σ(wᵢ²)`,
  `stress = Σ(Aᵢ − βwᵢ)²/Σ(Aᵢ²)`. Diagnostics describe the returned
  geometry, including unintended intersections.
- Generated circles (default) or ellipses use a deterministic search
  (`seed = 0`, `max_iterations = 2000`, including initialization).
  The positive finite `area_tolerance` defaults to 0.01. The fit passes
  when `diag_error + geometry_error` meets tolerance. Iteration exhaustion,
  stalling and a proven region-count obstruction have distinct statuses.
  A failed fit requires explicit `allow_approximate(true)` and shows the
  maximum error in the figure. Numerical uncertainty must always be
  smaller than tolerance.
- `EulerMode::Venn` is explicitly schematic. Each subset must have a
  distinguishable positive area even for zero targets. Both generated and
  supplied layouts retain the original quantities without converting them
  to shares. `region_error`, `stress` and `diag_error` are absent; `areas`
  and `geometry_error` still describe the measured regions. Generated layouts support
  one to three sets and four with `EulerShape::Ellipse`. Other layouts
  require complete supplied boundaries. Both modes admit 1–10 sets.
- `boundaries` associates each set with one unique typed key; only an
  empty set may lack a record. Supplied geometry bypasses search
  (`Supplied`, zero iterations). Polygon rings in a set must be simple
  and separate; holes must lie within their exterior, and filled faces
  cannot overlap. The polygon input budget is 1024 ring vertices.
  Exact winding identifies exclusive faces and rational segment
  parameters determine their areas before rounding.
- Ellipse area uses analytic vertical sections. On each slab the chord
  and parallel tangent enclose a branch. The sum of possible backward
  vertical steps in midpoint order, doubled and multiplied by slab width,
  bounds area affected by ordering. Subdivision reduces this bound.
  The accumulated absolute allowance `δ` includes numerical rounding;
  for measured union `U > δ`, `2δ/(U − δ)` bounds the share error.
  Unresolvable scales and exhausted integration budgets fail. Display
  paths do not enter this calculation.
- Layout applies one common scale. A `Path` represents a set key; a
  `Polygon` and optional `DataLabel` represent a tuple of region keys.
  Islands and holes share their original identity. `region_labels(false)`
  hides quantities while retaining schematic and approximation notices.
  Recipe capture stores the input and controls, including authored
  `keyed_ellipses` or `keyed_polygons`. Generated boundaries are captured
  only when explicitly supplied to another declaration.

### UpSet (`Plot::upset`, `data::SetMembership`)

`Plot::upset(membership)` consumes a `data::SetMembership` (`DataRole::SetMembership`,
`DataValueType::SetMembership`) in one of three exact domains: individual
indicator rows (`SetMembership::indicators` / `from_indicator_columns`, with
optional nonnegative finite `weights` switching counts to mass), supplied exact
arbitrary-precision integer counts (`SetMembership::counts` / `counts_from_values`),
or supplied nonnegative finite mass (`SetMembership::mass` / `mass_from_values`).

- **Ordered Typed Keys & Exact Set Algebra.** `set_keys` retain authored order
  and exact `RawKey` identity (distinguishing same-text different-type keys).
  Counts use arbitrary-precision exact integers throughout validation, Möbius
  inversion, aggregation, and `UpsetResult`, never routing through `f64`.
  Sparse `exclusive` inputs and indicators evaluate only observed combinations
  without generating an exponential powerset. Complete `inclusive` supplied
  domains require every non-empty subset (plus optional `()` for total
  population), enforce combinatorial budgets, and invert via exact superset
  Möbius inversion, rejecting negative implied exclusive components, duplicates,
  missing subsets, and non-finite mass overflow.
  Weighted observations and supplied masses accumulate as exact multiples of
  `2^-1074`. Inversion, ordering and threshold comparison use these exact
  values; each public mass rounds to binary64 once, with ties to even. A
  zero-weight observation remains a member of every retained intersection
  that it satisfies, including in sparse inclusive mode.
  Full powersets are limited to 16 sets. Sparse inclusive evaluation permits
  at most 65,536 distinct combinations and 16,777,216 subset visits. Before
  copying inclusive members, charge each contributing source field for each
  row/intersection association, up to 1,048,576. Display filters cannot bypass
  this limit. Ordinary exclusive evaluation does not expand a powerset.
  Capture the combination key column once when binding supplied entries.
  `SetMembership::intersection_keys()` returns the non-null `RawKeyValues`
  tuples in entry order; each tuple follows the declared set axis.
  Repeated data access, statistics and picking preserve the same source
  references for both the key and quantity columns.
  Supplied results reference entry slots, never invented observations.
  For a direct combination retain its own slot; when changing conventions,
  include all supplied supersets in source order, even for zero contributions.
  Inclusive `()` supplies the population, so the displayed complement uses
  all entries. A marginal uses the inclusive singleton or every exclusive
  entry containing that set. The same association limit applies to supplied
  results, counting both key and value fields. Explicit row IDs on this
  domain address the original entries. `member_counts` is observation-only.
  Input order follows matching supplied keys, then the first contributing
  slot; ties use increasing degree and the ordered set indices. Enabling
  zero combinations leaves the relative order of existing results intact.
  Set keys must pass the recursive discrete key checks.
- **Display Filtering Separated from Domain Totals.** `intersection_mode`
  (`Exclusive` or `Inclusive`), `sort_by` (`Input`, `Cardinality`, `Degree`),
  `min_intersection`, `max_intersections`, `include_outside`, and
  `include_empty_subsets` filter or order displayed intersections only;
  marginal `set_counts`/`set_mass`, `union_count`/`union_mass`, and
  `population_count`/`population_mass` in `UpsetResult` remain exact for the
  unfiltered domain. `SetMissingPolicy::Reject` (default) rejects null
  indicators or weights; `OmitNull` excludes affected rows and reports
  `omitted_members` and `omitted_count`.
- **Native Marks, Attribute Sub-Panels, Composition & Recipes.** UpSet renders
  upper-right intersection bars (`ElementRole::Bar`, `ElementSide::Upper`),
  lower-left marginal set bars (`ElementRole::Bar`, `ElementSide::Left`),
  lower-right matrix dots (`ElementRole::Point`, `MemberKey::cell`), and
  vertical membership connectors (`ElementRole::Connector`, `MemberKey::aggregate`),
  all pickable (`PickFrame`), editable (`edit_elements`), and extractable
  (`Output::drawn_element`). Aligned attribute sub-panels mount via
  `attribute_panel(PanelDraw)` at `PanelPath::root().upset_attribute(index)`;
  indicator mode projects `s.category("intersection")` (canonical `RawKey::Tuple`
  keys) and attached columns, while supplied counts/mass reject projected
  callbacks or recipes and accept independent `Plot`s. UpSet participates in
  `Canvas` composition, frozen `Output`, all output devices, and Full/Style
  recipe capture and source rebinding (`indicators`, `counts`, `mass`).

### Covariance ellipse

`Plot::covariance_ellipse(x,y,n_std)` retains complete pairs per group.
Weights are nonnegative reliability weights. Normalizing to q, use the
weighted mean and divide the weighted central second moment by
`1 - sum(q²)` (ordinary sample covariance for equal weights). Zero mass
retains the row without contributing to moments. Two positive weights are
required. The mutually exclusive supplied mode takes Center[2] and
Covariance[2,2], with separate domains and no observation identities.
The finite symmetric positive semidefinite matrix gives radii
`n_std * sqrt(eigenvalue)` for a positive multiplier. Rank one produces
a segment and rank zero a point. All three geometries use the Ellipse role.
Scientific results retain the effective coordinates, principal direction,
radii, shape, actual members and multiplier. The scale describes scatter;
it carries no coverage or mean confidence claim.

### Data ellipse

`Plot::data_ellipse(x, y, spec)` uses the same paired rows, group keys,
original members, axis preparation and Ellipse mark as covariance scatter.
Zero weight counts toward n and F degrees of freedom, with zero contribution
to estimation. Invalid weights identify the source row. Each group emits a
separate DataEllipseResult, including only applicable parameters.

* `EllipseSpec::norm(level)` uses the reliability correction above.
* `EllipseSpec::student_t(level)` begins at the weighted mean with mass
  uᵢ = nqᵢ(1+2/ν). Compute squared Mahalanobis distances Q using scatter
  divided by Σu, update uᵢ = nqᵢ(ν+2)/(ν+Qᵢ), then update the center. Stop
  when the maximum absolute mass change is within tolerance. The reported
  shape uses final residuals and denominator n. Defaults are ν=5,
  tolerance 0.01 and 25 iterations. The iteration is interruptible.
* Both require at least four valid pairs, full rank and level in (0,1).
  Radii are scaled by sqrt(2 F⁻¹(level;2,n−1)). Rank failure and exhaustion
  of the iteration limit are errors identifying the group.
* `EllipseSpec::euclid(radius)` uses the supplied center or weighted mean
  and positive data distance. It produces no fit, F statistic or shape.

Recipes have separate t, norm and euclid modes. Each preserves its original
roles and policies. Source replacement recomputes derived fields and retains
an explicitly supplied center. Projection uses the common adaptive connection
kernel and its CSS tolerance and work budget, including for degenerate lines.

### OHLC (`Plot::ohlc`)

`Plot::ohlc(time, open, high, low, close)` constructs financial open-high-low-close
candlesticks (`OhlcStyle::Candle`, default, emitting `ElementRole::Wick` and
`ElementRole::CandleBody`) or traditional OHLC tick bars (`OhlcStyle::Ticks`,
emitting `ElementRole::Wick`, `ElementRole::OpenTick`, and
`ElementRole::CloseTick`) on a continuous numeric or exact temporal X axis
(`Date`, `Timestamp` including CF time, or `Duration`; categorical time is
rejected) and a shared numeric price Y axis (`DataRole::Time`, `DataRole::Open`,
`DataRole::High`, `DataRole::Low`, `DataRole::Close`, plus `DataRole::BarWidth`
when a per-record width column is bound).

- **Raw-Space Price Invariants & Direction.** Price ordering
  `low <= min(open, close) <= max(open, close) <= high` and rising / falling /
  unchanged classification are evaluated in raw source price units prior to
  display unit conversion, axis reversal, or monotone-decreasing equivalencies.
  Null, non-finite, or out-of-order rows fail with their original source row
  identity.
- **Picking.** Open and close ticks report their respective price in the
  effective Y unit at the observed time. The candle body and wick use the
  closing price as the trade's reference position. Clipping does not move
  these scientific positions.
- **Exact Time Spacing & `MarkWidth`.** Observed timestamps keep their exact
  spacing without compressing gaps, inventing missing trading days, or shifting
  duplicate/same-day timestamps. `bar_width` accepts a `MarkWidth` full entity
  width in `px`, `data` (numeric time only), or `duration` (temporal time only),
  either scalar or aligned per-record vector (`WidthUnit::Slot` is rejected).
  When `bar_width` is automatic (`None`), each record takes a fixed fraction of
  its local positive spacing to the nearest strictly distinct neighbor(s) in the
  panel; if no positive spacing exists (e.g., a single record or all identical
  timestamps), preparation requires an explicit `bar_width`.
- **Print-Distinguishable Defaults, Flat Doji & Cap-Free Clipping.** Default
  candlesticks distinguish rising (high-luminance hollow body with solid outline)
  from falling (solid dark body) in both color and monochrome print. Flat trades
  (`open == close`) remain visible and pickable as a horizontal crossbar forming
  a cross with the vertical wick. Window clipping and open X/Y axis breaks clip
  wicks, ticks, and bodies cleanly without fabricating synthetic end-caps or
  cut borders. Each mark preserves `(row_slot, row_id)` without fabricating
  `source_rows`, links all five price/time roles in `SourceMembers`, supports
  element and per-row `bar_width`, visibility, and style edits, and participates
  in facets, scientific overlays, Canvas/freezing, and recipe round-tripping
  (`records` input mode, `style`, `bar_width`).

### Calendar Heatmap (`Plot::calendar_heatmap`)

`Plot::calendar_heatmap(dates, values)` (`DataRole::Time`, `DataRole::Value`)
draws an exact proleptic Gregorian year-by-week calendar heatmap
(`PlotKind::CalendarHeatmap`). `dates` accepts exact civil `DateValues` or
timezone-aware `TimeValues` instants (never numeric, duration, or categorical
values). For `TimeValues`, local civil dates are computed using the explicit
`.timezone(...)` or the source's default display zone via civil-zone conversion
rather than UTC day truncation; `.timezone(...)` on `DateValues` is rejected.

- **Exact Gregorian Year Panels & Partial-Week Separation.** Each spanned
  Gregorian year occupies its own row panel anchored to the nearest
  `WeekStart` (`Monday` default, or `Sunday`) on or before January 1 (`53` or
  `54` week columns, e.g. leap year 2012 with Monday start spans 54 columns with
  `2012-12-31` at column 53, row 0). Partial-week inactive slots outside the
  year are neither painted nor emitted into `CalendarResult`. Within each year,
  observed finite values (including true `0.0`), observed-missing (`None`),
  unobserved calendar days, and empty intermediate years remain distinct states.
- **Duplicate Aggregation & Units.** Duplicate local civil dates are rejected by
  default with the conflicting date and source rows. Explicit
  `.aggregate(CalendarAggregate::{Sum, Mean, Min, Max, Count})` reduces
  duplicates independently per local date and facet in raw units. `valid_counts`
  records the number of finite readings per day before reduction, including
  true zeros. Missing readings retain their row identities. `Count` drops the
  measurement unit: a day with only missing readings has count zero, while a
  date with no rows has no value or members. `Sum` requires additive units.
  Apply display-unit conversion to the daily value for color training and
  drawing, retaining the original quantity on `CalendarResult` and picks.
- **Month Borders, Localization, Color Scale & Element Identity.** Stepped
  month-boundary polylines (`ElementRole::Path`, enabled by default via
  `.month_borders(true)`) follow actual cell edges between adjacent months.
  Month and weekday labels are formatted via bundled ICU4X data for the authored
  BCP 47 `.locale(...)`. Measure the actual year, month and weekday strings
  in the selected typeface. On narrow panels reduce the frequency of month
  and weekday labels at a regular interval. Keep day cells square. Explicit
  `.show_values(true)` formats the display quantities together using the
  automatic decimal policy. Reserve enough space for the measured labels;
  fail layout if the requested size would put text on a neighboring date.
  Calendar labels and borders use the panel typography, and day outlines
  follow the cell theme. All spanned years share one global continuous color
  scale and right-hand colorbar guide. Each active cell (`ElementRole::Cell`)
  and optional value label (`ElementRole::DataLabel`) is keyed by
  `MemberKey::cell(year, RawKey::Date(date))` (invariant under `week_start`
  changes) and retains exact `SourceMembers` without fabricating `source_rows`.
  `CalendarResult` is returned by `render_with_results()` and `stat_result()`.
  Excessive year spans (`> 100` years), integer/date overflows, and cancellation
  tokens are guarded.

### Stage Funnel (`Plot::stage_funnel`)

`Plot::stage_funnel(stage, value)` constructs a standalone ordered stage
retention/volume funnel (`PlotKind::StageFunnel`, recipe `kind = "stage_funnel"`,
sole input mode `[plot.input.stages]` with `stage`, `value`, and optional
`series`). It is strictly independent of effect/standard-error diagnostic
funnels; recipes reject `"funnel"` as ambiguous and reject `"effect"`, `"se"`,
and `"variance"` fields in `input.stages`.

- **Proportional geometry.** Standalone and overlaid funnels require
  continuous linear axes. Reject nonlinear scales and open breaks; either
  would change the encoded proportions. A stage with zero area keeps its
  position and label. Its tick may occupy a larger cell than the band:
  label clearance must leave the computed area unchanged.
- **Exact Keys, Order, Nonnegative Quantities & Validation.** Stages and
  optional `.series(...)` bind discrete raw keys (`DataRole::Stage`,
  `DataRole::Series`) and never merge distinct raw keys that happen to share
  display text. Nonnegative finite quantities (`DataRole::Value`) preserve
  zeros and rebounds without inventing missing entries or counts. Empty input,
  negative/non-finite/null values, null stage or series keys, duplicate
  `(series, stage)` pairs, and contradictory per-series stage sequences under
  `CategoryOrder::Observed` fail explicitly with source-row context.
  `CategoryOrder::{Observed, Explicit, Value}` reorders stages consistently
  across geometry, labels, and results (display filtering via `y_limits`,
  `x_limits`, `y_category_labels`, or element visibility edits leaves ratios
  and `StageFunnelResult` unchanged).
- **Geometric Width & Area Encodings.** `StageFunnelEncoding::Width` (default)
  draws symmetric horizontal bands centered on `0` whose widths are strictly
  proportional to each stage's quantity (stacked across series in first-seen
  order). `StageFunnelEncoding::Area` solves exact 2D frustum trapezoid
  geometry (`W_top = 1`, `W_bot = 1/3`, `w(P) = sqrt((1 - P) W_top^2 + P W_bot^2)`,
  `h_i = p_i (W_top + W_bot) / (w_i + w_{i+1})`) so each stage polygon's actual
  2D area is strictly proportional to its quantity, including zero-area stages
  (`h_i = 0`) and rebounds, with stacked series sub-trapezoids partitioning
  both edges in exact proportion. Both modes normalize exact binary64 `BigUint`
  magnitudes before root or coordinate arithmetic so extreme values (e.g.,
  `1e300`) never overflow.
- **Per-Series Ratios & On-Demand Marks.** Per-series ratios are computed
  against each series's own `Initial` (`value / initial`), `Previous`
  (`value / previous`, absent at the first stage of a series or whenever the
  immediately preceding stage of that series is `0`), and `Total`
  (`value / sum(series)`). Adjacent-stage connector lines (`.connectors(bool)`),
  value labels (`.show_values(bool)`), and percentage labels
  (`.percent_labels(...)` with `StageFunnelDenominator::{Initial, Previous, Total}`)
  are opt-in and format values and percentages through independent targets
  `NumericTarget::STAGE_VALUE` and `NumericTarget::STAGE_PERCENT`.
- **Elements, Results & Lifecycle.** Emits real `ElementRole::FunnelStage`,
  `ElementRole::Connector`, and `ElementRole::DataLabel` addressed by
  `MemberKey::stage(...)` (qualified by series `GroupKey` when series is bound)
  with full `SourceMembers`, picking, style/visibility/clipping edits,
  `StageFunnelResult` readback via `stat_result()` / `render_with_results()`,
  faceting, scientific overlays, Canvas assembly, `Output` freezing, and
  portable TOML round-tripping (`encoding`, `stage_funnel_connectors`,
  `stage_funnel_show_values`, `stage_funnel_percent_labels`,
  `stage_value_format`, `stage_percent_format`).

### Density results and group selection

Density results retain each actual group's evaluation grid, values, bandwidth,
actual built-in kernel, normalizing mass and complete original group/hue keys.
A standalone query of Density, a native Matrix diagonal or a native Marginal
strip resolves the requested original key in the actual panel before fitting.
Missing, unknown and ambiguous selections invoke no bandwidth or kernel
callback. Ambiguity identifies the observed groups on the owning layer.
A Marginal strip selects from complete pairs and uses all its curves for
the shared display divisor. A Matrix diagonal fits the widths needed for
its common grid and evaluates the selected curve with its original weight.
An explicit Density group selection evaluates only that curve. It includes other
groups in the selected denominator and fits neighbors only where their
bandwidths are needed for automatic coordinates. Standalone sample Density
defaults to the Gaussian kernel and strict Scott bandwidth per group. Selecting
Epanechnikov, Triangular or Uniform uses its normalized compact shape; selecting
Silverman uses `sd * (3 n / 4)^(-1/5)`; `Absolute(h)` uses `h` in the original
measurement unit; `adjust` multiplies the selected width by a positive finite
factor. Explicit positive absolute widths permit singleton and constant groups,
while automatic Scott and Silverman still reject them. The automatic grid
uses 128–2,048 nodes over the three-bandwidth outer extension. If a uniform
grid would leave fewer than four intervals per bandwidth, add nodes around the
samples for each bandwidth separately, skipping a gap only when the kernel
values at both endpoints round to zero. If no grid within that limit provides
the resolution, preparation fails for the affected group.
Violin, Raincloud, internal Histogram KDE, native Marginal strips and native
Matrix diagonals accept the same kernel, bandwidth and adjustment policies.
Their defaults remain Gaussian and Scott. Each family keeps its own support,
shared grid and ordinary nominal nodes when those nodes leave at least four
intervals per fitted bandwidth; otherwise it adds nodes near the samples for
each fitted bandwidth on the same support. Grids use the actual fitted
observations, positive weights and actual adjusted bandwidths, retain distinct
finite coordinates and exact endpoints, and skip a gap only when the kernel
values at both endpoints round to zero. If no grid within 2,048 nodes provides
the resolution, or the support cannot be represented, preparation fails for
the affected group. Categorical profiles retain the
existing Scott fallback for a constant cell in a nonconstant panel. An
absolute width also allows a wholly constant panel. Each estimator fits in
the source unit and uses its family's own grid, peak scaling and denominator.
Each fitted sample needs only one bandwidth selection and one kernel
normalization, including when generated nodes resolve a sparse profile or a
marginal visible-support probe reuses the retained fit. Inactive regions do
not invoke estimators.
Supplied Histogram and Raincloud geometry and supplied Histogram curves
reject nondefault estimation policies without running them.
Frozen scientific results keep the actual bandwidth and kernel. Q-Q results retain the original plotting
positions, paired theoretical and observed values, sorted member slots and
the actual reference-line parameters. Simple OLS retains its fitted
coefficients, predictions and optional band from the original fit, with a
separate original observation domain (including excluded null and NaN rows)
and an independent parameter domain. The prediction fields share the same
native column buffers. No readback trains the model again.
For simple OLS with an intercept, R² is undefined when every participating
response is equal. `stats::regression::{ols, ols_with_operation}` return
`(intercept, slope, Option<f64>)`; `FitDiagnostics::r_squared()` uses the
same option and Python exposes `float | None`. Equality is tested on the
original finite responses without a tolerance; raw squared deviations can
underflow. The coefficients, predictions, residuals, leverage and applicable
mean band remain available. A constant predictor still fails the fit.

One-dimensional sample KDE accepts a dimensionless shape `k(u)` through
`Kernel::function`. Its optional finite, strictly increasing `support`
is expressed in standardized offsets `u=(x−sample)/h`. Outside those
limits density is zero and the shape is never called. Without limits the
domain is the real line. Shape values must be finite and nonnegative.
Normalize by the declared positive finite integral or estimate it once
per fitted group. Mirroring an asymmetric law about either physical
boundary reverses its offset as well as reflecting the sample location.
An unbounded custom shape has no assumed tail cutoff: where a uniform
automatic grid cannot resolve the requested widths, supply explicit nodes.

Numerical integrals use adaptive Gauss–Kronrod 7/15 quadrature and a
rational change of variable on infinite tails. Stop when the sum of
local absolute differences is at most `atol + rtol * abs(integral)`.
Defaults are `atol=1e-11`, `rtol=1e-9` and `max_evals=16384` shape
evaluations per numerical integral. Tolerances are finite, nonnegative
and not both zero. The limit is positive. Reaching the limit without
convergence fails the operation. The estimate gives no rigorous error
bound for arbitrary functions. A supplied CDF describes the normalized
law. Check its range, monotonicity along each evaluated component and
agreement with integrated mass at sampled points. Compute short intervals
and upper tails directly to preserve probabilities lost by subtraction.
These checks cannot establish the behavior of code between evaluations.

A one-dimensional sample KDE can select a width using a process-local
`Bandwidth::function` or `Bandwidth::factor_function`. Each receives a
short-lived `SampleView` of the group's positive-mass observations in input
order. The former returns an absolute width in input units. The latter
returns a dimensionless factor multiplying the sample standard deviation
(using the same weighted covariance as Scott when masses are supplied).
Both return finite positive values. Apply `adjust` after this selection.
An absolute width requires no estimated variance. An observed group with
zero mass contributes no fit to a shared grid and invokes no width function.
Preparing the common grid and evaluating its curves reuse the same widths.

Standalone Density evaluates at finite increasing coordinates. Explicit
`support(lower, upper)` replaces the natural limits in the source measurement.
`DensityBoundary::Truncate` retains all observations, including those outside
the evaluation interval. `SupportNorm::WholeDensity` keeps their full kernel
mass and integrates from negative infinity for a cumulative curve.
`SupportNorm::WithinSupport` divides by the analytic mixture mass in the
evaluation interval and integrates from its lower bound. Reject zero or
unrepresentable conditioning mass. No numerical integration of rendered
segments or viewport truncation changes the scientific fields.

An explicit evaluation grid takes precedence over automatic node placement.
Evaluate exactly the supplied points, with at least two finite coordinates,
strictly increasing in the sample measure. A supplied `support` must enclose
them. Use that interval for conditioning and for reflection, even when the
first or last evaluation point is interior. Without explicit support, condition
on the interval between the first and last points. Reflection still requires
explicit physical limits. `DensityResult.support()` reports the actual first
and last nodes in the displayed measure.

Standalone Density has independent grid and denominator scopes. The defaults
are `group` and `within_group`. For a shared grid, fit each observed
group on its own samples, take the union of their natural support intervals
and resolve all their bandwidths on common nodes. Explicit support replaces
the natural interval and explicit coordinates replace automatic nodes.
No display limit, label, panel order or shared axis changes the population.

For group mass W and population mass D, multiply the density and its integral
by W/D **after** boundary correction and any conditioning on support. The
result's denominator is D; original members remain local to the group. On a
decreasing coordinate integrate the upper tail before scaling. D must be
positive. An automatic statistical axis title identifies any non-default
denominator; authored titles take precedence. An observed zero-mass group in a positive population contributes
zero without a fitted bandwidth. If its entire grid class has no positive
members and no coordinates were given, use the outer endpoints of the
participating denominator populations. Empty combinations produce no curves.
Matrix and Marginal keep their respective display scaling policies.

A standalone Density defaults to overlapping profiles. `identity` preserves
that placement; at most one `stack` or `fill` may follow or precede identity
steps. Compare every original evaluation coordinate in the panel before
conversion. Reject unequal grids with the first different node and both
group identities. Do not interpolate, pool bandwidths or change the grid or
denominator policy to obtain a match.

Stack the evaluated density (or the cumulative field when requested) at each
node, in the order of observed groups in the entire declaration. Each area
extends from its local prefix to the next prefix; the line follows the upper
edge. `fill` divides both prefixes by the full total there. Its axis is a
group share, dimensionless by default, with a positive ratio unit such as
percent allowed. The source fields, units, memberships and group selection
remain independent of this display calculation. Missing groups add no marks.
A zero total breaks all filled profiles at that node. Clip each connected
piece to the viewport, without joining across breaks or closing upper
profiles down to zero. A tail too small to alter a rounded local endpoint
still contributes to the exact prefix and retains its scientific value.

Standalone sample Density accepts one optional row-aligned numeric mass
column. Validate all weights as finite, nonnegative and free of physical units.
All sample values must still be finite. A zero-weight observation retains its
membership and contributes neither a kernel nor an endpoint for automatic
support. Reflection constrains positive-mass observations. A group normalized
by its own mass needs a positive representable total `W = Σw`.

For weights, use `Σwᵢ K((x−xᵢ)/h)/(Wh)` under whole-density normalization.
Condition or reflect the weighted mixture before drawing or integrating.
Scott and Silverman use `n_eff = W²/Σw²` and unbiased weighted variance
`(W Σwx² − (Σwx)²)/(W² − Σw²)`. These rules require two positive weights
and nonzero scale. Absolute bandwidth bypasses the scale estimate. Unweighted
curves retain their existing evaluation order. An explicit mass column is
never interpreted as a count of repeated observations.

`DensityBoundary::Reflect` requires explicit physical limits and positive-mass
observations inside them. Add one image of every observation about each bound. Normalize
the resulting mixture on the physical interval under either mass convention.
`cumulative(true)` draws `DensityField::Cumulative` on the same grid and
retains `DensityField::Density`; the cumulative field is absent by default.
Both fields share the curve's original members. A selected group keeps its
own kernel and normalization.

Supplied density curves (`Plot::density_curve(x, density)`) belong to the same
native `Density` family while staying distinct from sample KDE. They bind
`DataRole::X` and `DataRole::Density` with optional graphical group, hue,
facets, and original source row IDs. Each observed group requires at least two
finite, strictly increasing `x` coordinates in original row order and finite,
nonnegative `density` values. Supplied curves are never re-estimated,
normalized, or interpolated; they reject sample-only options (`kernel`,
`bandwidth`, `adjust`, `weights`, `grid`, `grid_scope`, `normalization`,
`support`, `boundary`, `support_norm`, and `cumulative`). Their `DensityResult`
reports `kernel() == None`, `bandwidth() == None`, `denominator() == None`, no
`DensityField::Cumulative`, and per-node original `SourceMembers` referencing
each node's original `(x, density)` slot. Stacking and filling reuse the same
grid-matching check (diagnosing mismatched original grids before conversion)
and preserve original group keys on both `ElementRole::DensityCurve` and
`ElementRole::DensityFill`.

Owned native numeric/category/key columns can be supplied directly to subsequent
bindings; their actual original values, source selection and raw key identities
remain available.

Categorical bar summaries retain the selected estimate or signed contribution
before placement and any explicitly selected interval. Exact observation
counts are available for sample reductions; supplied estimates do not acquire
sample counts. Interaction cells retain their actual supplied values and
group identities. Waterfall deltas and their cumulative start and end values
have distinct scientific member domains: starts depend on preceding
contributions, ends include the current contribution. Their ordered prefix
relations share the original immutable member storage.

Boxplot results retain the actual quartiles, whisker endpoints, theoretical
fences, optional group means and median notch bounds, and independently
identified outlier observations (including far outliers reaching `Q1 - 3*IQR`
or `Q3 + 3*IQR`).

### Boxplot Quartiles, Whiskers, Notches, Means, Fliers And Supplied Summaries

Sampled `Plot::boxplot` and supplied `Plot::boxplot_summary(BoxSummary)` share
one prepared group, summary, and rendering contract while keeping sample
estimation strictly separated from caller-supplied values:

- **Quartile methods (`QuartileMethod`)**: `linear` (default, Type-7 rank
  `(n - 1) * p`), `plotly_linear` (Plotly `Lib.interp` rank `n * p - 0.5`
  clamped to `[0, n - 1]`), `inclusive` (odd `n` includes the median in both
  halves; even `n` uses full-sample `Lib.interp`), and `exclusive` (odd `n`
  excludes the median from both halves; even `n` uses full-sample `Lib.interp`).
- **Whiskers (`BoxWhiskers`) and `auto_range`**: `iqr(factor)` (default `1.5`)
  places whiskers at the most extreme observations within
  `[Q1 - factor * IQR, Q3 + factor * IQR]` (extending to `[min, max]` with no
  fliers when `auto_range(true)` is enabled and `IQR == 0`);
  `theoretical_fences(factor)` places whiskers directly at the theoretical
  fences; `percentiles(lower, upper)` places whiskers at the requested sample
  percentiles, clamped outward to `[min(p_lo, Q1), max(p_hi, Q3)]` so whiskers
  never enter inside `[Q1, Q3]`. Changing the quartile method never
  implicitly switches between observed whiskers and theoretical fences.
- **Notches (`BoxNotch`)**: `none` (default for sampled), `asymptotic`
  (`median ± 1.57 * IQR / sqrt(n)`), `bootstrap { resamples, seed }` (explicit
  seed combined with each group's original keys, 95% percentile CI of bootstrap
  medians), and `supplied` (draws `BoxSummary::get_notches()`). Notch bounds
  extending beyond `[Q1, Q3]` are never clamped to quartiles.
- **Independent means and fliers (`show_means`, `BoxMeanStyle`, `show_fliers`,
  `BoxFliers`)**: `show_means` renders an independent point (`point`) or dashed
  line (`line`) at the group mean without inferring means from five-number
  summaries. Both geometries expose `ElementRole::Mean`, with point or line
  edits matching the selected style. `show_fliers` and `fliers` (`all`,
  `classified`, `none`) control outlier display. A visible raw overlay
  already draws every sample, so it suppresses duplicate fliers. Under
  `classified`, ordinary
  outliers strictly outside the inner fence (values equal to the inner fence
  are not outliers) are distinguished from far outliers reaching `Q1 - 3*IQR`
  or `Q3 + 3*IQR`.
- **Selection and provenance**: The box, median, mean, whiskers and caps
  address the original category or `(category, series)` pair. A series
  selection applies across categories. Within a panel each summary mark
  refers to its contributing samples or the supplied summary row. Supplied
  outliers address a separate row domain, optionally carrying explicit IDs
  via `outliers_with_source_rows`. Recipe replay binds these IDs with the
  outliers. With no IDs, selection uses the original outlier slots.
- **Supplied `BoxSummary`**: `BoxSummary::new` / `BoxSummary::from_groups`
  retains original `GroupKeys` and supplied `q1`, `median`, `q3`, `low`, `high`
  (actual whisker endpoints, never replaced by theoretical fences) plus
  optional `.means(...)`, `.notches(lower, upper)`, `.fences(lower, upper)`,
  and independent `.outliers(keys, values)`. Supplied summaries never estimate
  quartiles, whiskers, means, notches, or outliers; requesting `show_means`,
  `notch(Asymptotic | Bootstrap | Supplied)`, `fliers(Classified)`, or
  `raw_overlay` without the required real domain fails with a role-specific
  error.

### Boxenplot Letter Values, Depth Rules, Width Scaling And Supplied Summaries

`PlotKind::Boxenplot` is an independent categorical distribution family for
deep-quantile letter-value plots, supporting both sampled observations
(`Plot::boxenplot(category, value)`) and caller-supplied nested summaries
(`Plot::boxenplot_summary(LetterValues)`):

- **Depth stopping rules (`KDepth`)**: With `I = trunc` (truncation toward
  zero) and `k = max(1, k_0)`: `tukey` (`k_0 = I(log2(n)) - 3`, default),
  `full` (`k_0 = I(log2(n)) + 1`), `count(k)` (explicit positive `k`),
  `proportion(p)` (`k_0 = I(log2(n)) - I(log2(n * p)) + 1`, default
  `p = 0.007`), and `trustworthy(alpha)` (`k_0 = I(log2(n / (2 * z^2))) + 1`
  with `z = Phi^-1(1 - alpha / 2)`, default `alpha = 0.05`). Layers use paired
  tail probabilities `2^-2 .. 2^-(k+1)` and their mirror `1 - 2^-(i+1)`; under
  `full`, the outermost layer replaces its tail pair with `(0.0, 1.0)` (0/100
  percentiles). Outliers are observations strictly outside the outermost layer
  endpoints (values equal to an outer endpoint are not outliers).
- **Width scaling (`BoxenWidthMethod`)**: `exponential` (`2^-j`, default),
  `linear` (`(m - j) / m`), and `area` (each non-overlapping band—the innermost
  core `[lower_0, upper_0]` and each outer layer's separate lower wing
  `[lower_j, lower_{j-1}]` and upper wing `[upper_{j-1}, upper_j]`—uses its own
  independent probability mass divided by its own vertical height, normalized by
  the group's maximum positive-height density without pooling both wings or
  clamping widths to an artificial floor). Outer layers paint only their
  non-overlapping lower and upper wings without intruding into inner layers;
  single-sided or core zero-height positive-mass bands are retained as
  coincident quantiles without producing infinite widths or synthetic
  continuous areas. Each layer's `ElementRole::BoxBody` marks carry an
  independent `(actual_group_key, level_key)` `MemberKey::level` identity for
  picking and local edits.
- **Supplied `LetterValues`**: `LetterValues::from_layers(center_keys, median,
  layer_keys, levels, lower, upper)` retains independent center (`groups`,
  `median`), layer (`groups`, `levels` via `LetterLevel::probabilities` or
  `LetterLevel::keyed`, `lower`, `upper`), and optional `.outliers(keys,
  values)` domains under `DataRole::Summary` without re-running `k_depth` or
  synthesizing missing `SourceRows`. Endpoint ordering, nesting, and median
  containment are validated in a common compatible affine unit while preserving
  original columns, units, and full group dimension identities across centers,
  layers, and outliers. The flat convenience constructor
  `LetterValues::new(category, levels, lower, upper, median)` deduplicates
  per-group centers, retains every repeated input row in each center's source
  membership, and rejects conflicting repeated medians or crossing probability
  or value intervals. In recipes, independent center/layer summaries roundtrip
  under `summary` (`LetterValues::from_layers`), whereas flat repeated-median
  tables roundtrip under `flat` (`LetterValues::new`), preserving repeated
  center provenance, mixed keyed/unkeyed layer identities (via nullable
  `level_key`), exact row counts across all layer columns, and dimensionless
  fraction / unit-`1` probability columns. Combining supplied `LetterValues`
  with sample `k_depth` fails with `Error::Data`.
- A decreasing unit conversion exchanges displayed sides. Each wing carries
  its original probability mass to its new side, and `area` divides that
  mass by the converted height. Layer selection retains its authored key.
- Resolve an edited layer against the actual group depth in the selected
  facet, including on recipe replay. A declaration spanning panels can match
  any one panel; never pool observations across panels to infer depth.
- Plot-level `source_rows` identify observations or separate center rows.
  Flat tables have no separate center rows, so they reject this option.
  Both supplied modes bind optional outlier IDs with the outlier table.
  Each outlier refers to its own row even if an equal ID occurs in a
  different table.

### Violin profiles

Violin profiles retain the evaluated Gaussian density and bandwidth, including the unmodified
support endpoints. Closing the painted profile at zero and normalizing by the
actual display maximum do not change scientific density values. On Cartesian
axes, projected violin and raincloud outlines stop where the two sides
coincide at each tail. Keep one closing node, all interior modes and the
complete shared grid in the scientific result. Supplied half-profiles with
nonzero endpoint widths close against the baseline at those endpoints.

### Violin Sides, Inner Marks, Normalization And Supplied Curves

Sampled `Plot::violin` and supplied `Plot::violin_curves(DensityProfiles)` share
one prepared slot, side, spine, orientation and inner-mark geometry:

- **Sides and spines (`ViolinSide`, `Side`, `ViolinSpine`)**: `both` (default)
  mirrors around the allocated subslot center `c` (`[c - w/2*q, c + w/2*q]`).
  `left` and `right` paint center-spined half-violins (`[c - w/2*q, c]` and
  `[c, c + w/2*q]`). `split` paints half-violins alternating by the full
  declared series order (or explicit `series_order`), or by an explicit complete
  `split_by` mapping; absent series in a facet retain their full-order index and
  side. Under the default `slot_edge` spine, even/left layers extend from
  `c + w/2` (`[c + w/2 - w*q, c + w/2]`) and odd/right layers extend from
  `c - w/2` (`[c - w/2, c - w/2 + w*q]`). Under `center` spine, all layers
  extend from `c` by `w/2 * q`.
- **Position slots and gap**: `Violin` implements `kind::Positioned` and accepts
  `Position::identity()` or `Position::dodge()` (including slot span and
  `compact(bool)`), plus fractional `gap` in `[0, 1)`. Default mirrored `both`
  with zero gap retains the legacy 0.72 grouped span and `min(0.72/k, 0.34)`
  body width; `split` or nonzero `gap` uses subslot width `(span/k) * (1 - gap)`.
- **Orientation and axis reversal**: `Orientation::Vertical` (default) places
  positions on X and values on Y; `Orientation::Horizontal` places values on X
  and positions on Y. Both orientations and axis reversals project the same
  prepared `(position, value)` geometry.
- **Inner marks and independent cues (`ViolinInner`)**: `auto` draws a box-and-
  whisker for sampled violins and for supplied curves that attach `summaries`,
  and draws no box when supplied curves omit summaries. `box` places the IQR box
  and whiskers inside the active side with spine clearance; `quartiles` draws
  type-7 Q1, median and Q3 lines across the active profile; `points` plots real
  observations along the active spine; `stick` draws one segment per real
  observation interpolated across the active profile width; `none` omits inner
  marks. On separable axes, sticks, quartiles, independent median lines and
  requested quantile lines meet the displayed polygon edges at the projected
  value, including on nonlinear and reversed scales. Open value-axis breaks
  split the profile before projection. Cross-sections inside a break are
  omitted while their observations remain in the scientific result.
  Independent `show_means`, `show_extrema`, `show_medians` and
  `quantiles` consume real summary/quantile domains. `raw_overlay` remains
  independent of `inner` and preserves its legacy jitter algorithm.
- **Width normalization and scopes (`ViolinNormalization`, `DistributionScope`)**:
  `width` (default for `Violin`) normalizes each group by its own peak; `area`
  (default for `Ridgeline`) scales unit-area profiles by the maximum unit-area
  peak across `profile_scope` (default `panel`, also `group`, `plot`, or
  `by(...)`) using actual piecewise-linear
  curve area; `count` scales peak width by `n_i / max(n)` across `profile_scope`
  using real observation counts. `grid_scope` controls sampled KDE grid sharing
  (`panel` default or `group`). Display windows never recompute normalization.
  Area comparisons retain the full trapezoidal integrals through scaling. A
  finite display maximum and its normalized widths are rounded independently;
  an unrepresentable final maximum is an error even when the widths fit.
- **Supplied `DensityProfiles`**: `DensityProfiles::new(groups, coordinate, density)`
  preserves original `GroupKeys` and supplied curves without re-running KDE or
  fabricating samples. Independent auxiliary domains `.summaries(BoxSummary)`,
  `.observations(keys, values)`, `.counts(keys, n)`, `.means(keys, m)`,
  `.extrema(keys, low, high)` and `.quantiles(keys, prob, values)` validate key
  alignment and support clean rebinding. Requesting an inner mark, cue, overlay
  or `count` normalization without the corresponding real domain fails with a
  role-specific error. Picking a `ViolinBody` reports group/curve identity;
  picking an individual observation point reports its observation row.
  `ViolinBody` and `DensityFill` identify the full supplied curve group
  and the original node slots in that group. Only explicit row IDs appear
  as `source_rows`. A node never stands in for an observation.
  `InnerPoint`, `InnerStick` and the independent `RawPoint` overlay select
  real observations, using the observation table's IDs or local slots.
  `Mean`, `Extrema`, `Median` and inner boxes retain the source of the
  corresponding measurement. `Quantile` identifies a requested probability
  by `MemberKey::level(p).group(key)`; distinct probabilities must not be
  joined by a tolerance. An inner quartile uses the supplied summary or the
  original sample. The median uses `Median`.
  A sampled violin retains each requested quantile in `get_quantiles()`
  in group order, then request order. Each row has the original sample
  members and a key consisting of the group components followed by the
  probability. Repeated requests for the same probability retain one row.
  Supplied probabilities are bare fractions or have the representation of
  unit `1`. A decreasing projection preserves the original probability of
  each quantile and inner quartile.
- **Ridgeline baselines**: each series in a category shares that category's
  measured baseline. Project the density on X and the category or physical
  position on Y. The peak height in slots is `1 / (1 - overlap)`, with
  `0 <= overlap < 1` and default `0.5`. Order overlapping fills by their
  on-screen baselines. Clip the resulting physical polygon to both windows
  and breaks on either axis. Visible pieces identify one source group;
  the gap has no pick geometry. A large common offset must not change
  whether a representable polygon has nonzero area.
Group counts,
summaries and observations retain their own member domains and complete original
category, series and applicable facet keys.

Raincloud preserves its three separately aligned summary, density and point
geometry domains, including the exact normalized strip and width operands.
Sample-generated geometry provides its underlying unnormalized profiles;
supplied widths alone never acquire a probability density or sample count.
Owned geometry is directly admissible by the existing supplied renderer.
Group matching across independently captured components uses complete original
keys rather than their local rendering tokens.

Native `Plot::matrix` uses one ordered list of at least two variables on
both axes. `Plot::matrix_pairs` accepts two nonempty lists, including 1×1.
Each axis has unique original keys. A key shared across axes must retain the
same source capture, ordered slots, validity and values. The Variables role
stores one directory in X then additional Y order and both axis selections.
`corner(true)` removes positions with column greater than row before matching
keys. Only occupied equal-key pairs use KDE and extend the measurement range
by its support. Other pairs show strict finite observations, including
constant variables without a density. A variable absent from every occupied
pair stays in the original inputs and must pass binding and length checks,
but supplies no samples, range or ticks. A variable still used on either
axis must have finite observations. Removed cells have no axes, paths,
results or picks. The retained measurement tracks share their variable
domains; an active density has its own amplitude domain.

Rust Matrix regional setters accept an `IntoPanelDraw` directly. Resolve each
occupied pair once: explicit `pair_mark(x, y, draw)` by original keys first,
then `diagonal` for equal keys regardless of position, then `upper` or
`lower` for distinct keys strictly above or below the positional diagonal.
`off_diagonal` is the fallback for either half and the sole general rule for
distinct keys at equal positions. `clear_pair_mark(x, y)` restores that
selection. Explicit pairs must remain occupied; an empty region is valid.
`plots::MatrixMark::Pair` selects the general bivariate draw (default scatter)
even on equal keys. `MatrixMark::Blank` retains a framed measurement pair
with no primary marks and accepts targeted overlays.

Univariate draws receive Value; bivariate draws receive X and Y. The shared
`PanelInputs` projection includes the parent's aligned IDs, Hue and Group
and explicitly attached fields. Initial attachment, changed membership and
changed effective draws acquire the affected children. An independent Plot
draw never projects parent rows; changes to parent IDs, Hue or Group retain
its edited child and occurrence identity. On a mapped Matrix, `panel_draw`
returns the selected declaration before local edits (none for native and
blank cells), and `get_panel` snapshots the edited mount. Layout, publication
and repeated Canvas placement never regenerate children. Only native retained KDE cells train bandwidths
and produce Matrix density results. Each generated child contributes its own
scientific results. [Full capture](09_DATA_ADAPTERS.md#matrix-full-recipes)
keeps the rules, including temporarily shadowed ones, and diagnoses any
process-local function at its declaration path.

Marginal and Matrix density results belong to their actual top/right and
diagonal regions, respectively. Each result retains only the actual variable's
original member relation. The unmodified scientific density is distinct from
the marginal closing seam and shared display divisor, and from Matrix's
common-normalization group weight and weighted density. The independent
scientific operation selects the actual density region and group; it does not
require fonts or numeric label formatting.
Marginal prepares each selected native density region's actual
bandwidths and retains its common display divisor across groups. Mounted
Joint, Top and Right plots contribute their own scientific results under
their actual region paths. The remaining native densities retain paired
source membership independently of the central drawing. Density queries on
the parent do not reconstruct a replaced KDE. Sample-histogram picking uses
the bin key and, when IDs were bound, the reducer's actual contributing
source rows, including on a gathered projection. A bin ordinal never
identifies a sample row. Matrix evaluates only the selected
diagonal group after determining that variable's common support and total
count. Both evaluate distinct finite increasing coordinates of their shared grids.
Marginal projects strip amplitudes at the same spatial precision as the
linked measurement axis. Coincident adjacent polygon vertices are stored once;
the scientific result retains every distinct evaluation coordinate.

Supplied estimate-family results retain the admitted original values,
including null tuples for explicitly unavailable estimates. Category ordering
changes the actual result-row ordering while preserving original keys and row
IDs. Display transforms such as Forest's log10 projection do not replace the
original estimate or interval values. Supplied estimates have no inferred
sample count or undeclared interval.

### Per-operation cancellation and resource boundaries

`operation::CancelToken` is a shared, permanently settable cancellation flag.
`OperationOptions` belongs to one native request and carries its optional
cancellation token and host interrupt integration. Default entry points
delegate to the same implementation using default options. Rust calls such as
`render_with_operation(&options)`, `preflight_with_operation(&options)`, and
`png_with_options_with_operation(path, png_options, &options)` preserve the
normal scientific and device contracts. Python Plot, Canvas and Output long
operations accept the keyword `cancel=None`, as do font discovery, checking and
scientific result operations. Standalone native KDE, quantile and OLS operations
consume the same options. These settings do not become part of the authored
configuration or frozen scene.

- Cancellation is checked before preparation, during native scientific
  passes, source selection, font reading and shaping, layout rounds, canonical
  capture and replay, outlining, raster tiles and node traversal, PNG
  scanlines, and artifact staging. The final check precedes returning a
  newly frozen result or installing a complete file. Cancellation returns
  `Error::Cancelled` or Python `errors.CancelledError`. An already installed
  artifact remains successful. Failed operations leave prior outputs usable.
- Each call has its own cancellation and operation phase scope. Direct figure
  publication carries the same scope through preparation, freezing, conversion
  and installation. Recipe source preparation, composition, drawn selection
  and text outline extraction share the requesting operation's scope.
  Independently invoked operations start independent scopes,
  including nested operations from an authored callback.
  A recursive render/preflight of the same mutable Python owner on its
  operation thread is a structured ReentrantOperation. Querying or editing
  an independently captured configuration for a later render remains valid.
- Resource and algorithm limits belong to their actual producer or device.
  Data shapes, arithmetic, represented lengths and byte counts are checked
  before their corresponding storage reservations. Native fallible allocations
  preserve their allocation failures. Raster RGBA storage needs exactly four
  bytes per target pixel; coverage/compositing storage follows its actual tile
  and group lifetimes. Pre-existing immutable inputs and cached outlines are
  borrowed. There is no operation-wide cumulative capacity or work ledger.
- Concrete input, format and implementation capacity limits apply to their
  corresponding quantities. Bounded scientific and layout algorithms keep
  their own stopping rules. `BudgetExceeded` describes a reached concrete
  resource or iteration limit with its correct required value, limit, units and
  phase. Scientific input and applicability failures are data errors; layout
  and device refusals are rendering errors. A resource failure does not alter
  the requested scientific algorithm, precision or content.
- Python pins the actual input snapshot before detaching for native work.
  Signals are checked by briefly attaching on the initiating thread at
  application-safe checkpoints. Python exceptions, including KeyboardInterrupt,
  retain their identity, traceback and cause. A user callback may run until it
  returns; native atomic cancellation checks inside locked preparation
  resources do not invoke the host. Third-party parsing, shaping and sampling
  calls complete their current bounded unit before the next checkpoint.
  There is no asynchronous thread termination or promise of a fixed wall-clock
  cancellation latency.

The retained outlined SVG cache installs only successful immutable bytes.
Neither cancellation nor a resource refusal is cached as an output failure.
Repeated publication does not repeat scientific or formatting callbacks.
Fallible resource admission does not promise recoverable process-global OOM
inside external dependencies.

## Artifact Publication

After complete byte derivation succeeds, SVG methods complete the native filename
with `.svg`, PNG methods with `.png`, and PDF methods with `.pdf`. If it already ends in the entire expected
ASCII suffix under ASCII case-insensitive comparison, preserve the path exactly;
otherwise append lowercase suffix to the leaf. Do not infer format, replace
extension text, normalize or reject contradictory names. Thus chart.v1 becomes
chart.v1.svg, chart.png passed to svg becomes chart.png.svg, chart.SVG stays,
.chart becomes .chart.svg and .svg stays.

Native suffix completion does not require UTF-8. Caller-path access follows byte
derivation. Reject a directory destination (following Path::is_dir symlinks) or
missing filename as Io/InvalidInput. Parent directories must already exist. Then
use parent canonicalization, Windows leaf validation, unique sibling staging,
replacement and cleanup. An unsuffixed nondirectory base is not read/replaced
when its suffixed sibling is the destination.

Retain the staging handle for every write. Publish by one same-directory atomic
replacement on supported POSIX/Windows hosts only after bytes succeed. Success
installs complete staged bytes; failure preserves the previous destination with
no backup/rollback window and removes owned staging residue. Windows publication/
cleanup uses the exclusive staging handle. POSIX rename/unlink remain pathname
syscalls: their exact-source claim assumes no external namespace mutation between
final identity check and syscall. Callers exclude independent concurrent output
namespace mutation. `crates/lichtung-plot/src/orchestrator/artifacts.rs` and `crates/lichtung-plot/src/output.rs` own these
publication/conversion boundaries.

## Horizon strips

`Horizon` places each original group in a narrow row panel sharing x and a
common folded scale. Without a group there is one strip. For aligned deviation
`d = value - baseline`, band `j` (zero based) has magnitude
`min(w, max(0, abs(d) - j*w))`. Color distinguishes sign and depth. `mirror`
draws both signs upward; `below` draws negative bands below the zero line.
The guide identifies direction, width and baseline, including their units.

Train once across complete source rows before panel selection or clipping.
Automatic `w` is the maximum absolute deviation divided by the band count
(default 4, accepted range 1–4096). Automatic all-zero input has width zero
and no bands. A fixed positive finite width rejects excess magnitude unless
`saturate` is enabled; then mark each excess at the outer edge, retaining its
original source and value. Equality at the limit is in range.

For nonzero width the dense thickness table is limited to 1,000,000 cells.
Check complete source observations across all groups times the band count
before allocating thicknesses or generating faces. Zero contributions occupy
cells; missing responses or baselines and automatic all-zero input occupy none.

Use Area ordering, duplicate rejection within a group, gap boundaries and
temporal interpolation. For linear spans intersect the signed deviation with
each layer's lower and upper boundaries in source space, including zero,
before projection. Step modes use the selected one-sided values and original
midpoints. A face relates to its source pair; crossings add no observations.
`Area` level members use `(sign, lower, upper)` in declared magnitudes with
the original group, where sign is `positive` or `negative`. A boundary beyond
binary64 uses `(width, multiple)`. Inferred levels carry an `automatic` prefix
and are available only in that rendering. Group edits remain declarative.

### Picking on indicators and waffle plots

Indicators and waffle plots retain their visible marks and source members for
hit testing. Neither contributes a scientific data projection. A picking
frame with only these panels rejects projection and inverse projection.
In a mixed canvas, the implicit panel still resolves when exactly one
scientific projection exists. Explicitly selecting an indicator or waffle
panel for either conversion is an error.

### Waffle cells

Center square cells in the assigned body without scientific axes. Traverse
rows or columns from any corner (default row-major from top left); gap is
a fraction of pitch in [0, 1). Result coordinates are zero-based from the
top left. Traversal, theme, DPI and gap preserve allocation. Use categorical
fills and a legend identifying exact counts or the rounded block amount.

The Cell declaration accepts a category aggregate keyed by the raw category.
For supplied counts, a repeat of that aggregate with zero-based ordinal
below the count selects one cell. Apply category edits before repeat edits.
For mass, only the aggregate persists; placements belong to the particular
result and pick frame. A new count declaration from the returned blocks
can freeze that allocation. Picks retain the contributing category and
amount members without manufacturing source rows.
