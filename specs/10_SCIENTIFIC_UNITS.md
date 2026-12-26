# Scientific Measurements

## Ownership

`lichtung_plot::units` owns measurement definitions, parsing, dimensional
algebra, quantity roles and numerical conversion. Native plots and recipes,
the Rust adapters and Python use the same definitions and conversions.
The core reads packaged, reviewed data. Rendering never imports a host unit
registry, downloads a definition or mutates a process-wide registry.

`Unit` describes one resolved measurement. `Quantity` pairs a finite magnitude
with a `Unit`. A missing unit, an explicitly dimensionless value (`1`), a
count, an angle, and a ratio with a specific physical role are distinct.
`NumericUnit` is literal content governed by [numeric presentation](06_NUMERIC_PRESENTATION.md).
A title, variable name, suffix, formatting prefix or axis transform cannot
supply a source unit, authorize a conversion or change a measurement.

## Recognition and conversion

Recognition, conversion and automatic display selection are separate decisions.

1. Resolve an explicit name in its declared syntax and immutable registry.
   Use case-sensitive, reviewed spellings and prefix rules. Preserve the
   authored expression and the identity of its definitions. Reject ambiguous
   names with no selected convention. Never switch syntaxes after a failure.
2. Compare physical dimensions, semantic powers and quantity roles. Compile a
   converter only for an established relation with the required references.
   A valid source can remain in its own unit even when a different target
   needs unavailable information.
3. Select an automatic target only on request. Compare admissible,
   representable candidates over the appropriate physical domain. An accepted
   input spelling alone gives no reason to switch to that unit.

The [definition sources](../crates/lichtung-plot/src/units/UPSTREAM.md)
describe the provenance and conditions of the installed catalog. Imported
expressions, original symbols and aliases are provenance. `spellings`,
`delta_spellings`, `prefix_forms`, `reserved` and `prefix_exceptions` govern
the scientific grammar. User definitions extend a specific registry
snapshot. Reject conflicting definitions, cycles and nonpositive scales.
A portable declaration must include the definition profile, syntax, role
and transitive closure of the custom definitions it actually needs. Reject
a missing or incompatible definition on replay.

| Source | Valid interpretation | Additional information needed |
| --- | --- | --- |
| `Bd` | Modulation symbols per second; 1000 Bd = 1 kBd | Bits per symbol to infer an information rate |
| `px`, `ppi` | Pixel count and spatial density; 254 ppi = 100 ppcm | Pixel pitch or a physical projection for length |
| `dpi` | Printer dots per inch | Dot-to-pixel mapping for image density |
| `CSS_px` | CSS absolute length of 1/96 inch | No implied device pixel calibration |
| `month` | Calendar interval | Calendar and starting instant for elapsed time |
| `ftHg_32F` | Same fluid reference as `inHg_0C` | Density under the specified conditions for pressure in Pa |
| `dB_SPL_20uPa` or `dB re 20 µPa` | RMS sound pressure relative to 20 µPa, common in air | The reference pressure is part of the level |
| `dB_SPL_1uPa` or `dB re 1 µPa` | RMS sound pressure relative to 1 µPa, common underwater | The reference pressure is part of the level |

A sound pressure level uses `20 log₁₀(p_rms / p_ref)`. Recognize `SPL`,
`sound_pressure_level` and `dB_SPL` as requiring a reference. Support both
common references and an explicit positive finite reference pressure.
Retain the reference in display text, declarations, equality, conversion
and replay. The same 20 µPa RMS pressure reads 0 dB re 20 µPa and
approximately 26.0206 dB re 1 µPa. Changing the reference leaves the
pressure unchanged. It gives no relation between acoustic intensities
in different media. Peak pressure, frequency weighting and integrated
sound exposure require their own measurement definitions.

Seven SI powers coexist with semantic powers such as angle, information,
count, pixel and modulation symbol. Equality of reduced SI exponents is
insufficient for energy and torque, absorbed and equivalent dose, or
frequency and activity. Absolute temperatures and differences have
different algebra. 32 °F is 0 °C; a difference of 32 °F is a difference
of 160/9 °C. Compounding a temperature interval never adds a point offset.

## Conversion and numerical behavior

Use exact represented input bits or retained integers. Compose rational
scale and offset before rounding once to the destination type. Reduce equal
symbolic factors by identity and version. Measured coefficients retain
their provenance and uncertainty. Conditional factors without an admitted
evaluation can cancel with the same factor; otherwise report the missing
condition. A rounded decimal approximation cannot prove equality. Use
directed bounds and refine them until both endpoints establish the same
rounded result for non-rational relations. Keep powers that would require
a large integer expansion as exact bases and exponents. Cancel them before
evaluation; use directed logarithms and exponentials for the remaining
factors. A power that overflows as an intermediate linear coordinate can
still give a finite ratio or level.

Preserve nulls and the producer's existing nonfinite policy. Reject invalid
domains, finite overflow, a nonzero value rounding to zero, and an interval
whose distinct endpoints collapse. Check actual representation limits and
allocation failures. Long parsing, conversion and preparation paths observe
the active cancellation contract.

Cross-dimensional relations require explicit scope. For example,
`Equivalency::spectral()` relates positive vacuum wavelengths, cyclic
frequencies and photon energies using the SI values of c and h. It gives
500 nm = 599584916000000 Hz. It authorizes no unrelated axes or datasets.
Map both interval endpoints and restore increasing order for a decreasing
relation. Keep a tick's text attached to its position. An additive data
step cannot remain a constant step under a reciprocal transformation.
A logarithmic display scale and conversion into a logarithmic quantity are
different operations. A level requires a positive reference and a defined
power or amplitude convention.

For an affine display relation, transform the coefficients of the original
fit. With `x' = a x + b` and `y' = c y + d`, a line of slope `m` and
intercept `q` has slope `c m/a` and intercept `c q + d - b c m/a`.
Round the two results independently. Residuals scale by `c`, their sum
of squares by `c²`. Use the original moments for fitted values, residuals
and mean-response intervals; round only after mapping each result to the
requested coordinate. The positive domain of a spectral observation does
not restrict the sign of a residual. A reciprocal mapping cannot retain
the straight-line model. A Q–Q reference line follows the same rule.

A sample bar reduces observations with the selected summary statistic (default
mean) and interval in the supplied coordinates. Transform their positions,
including the original baseline, for display. For 0 and 20 dBm, the mean level
is 10 dBm, displayed as 10 mW. A mean computed after converting the observations
to milliwatts is 50.5 mW. Reject a transformation when its domain excludes the
baseline or an interval endpoint. In a Q–Q plot without a line, a decreasing
relation reverses the rank order while keeping equal observations in source
order.

A custom bar estimator receives the original sample unit. Its output may
represent a different quantity, so only an explicit axis declaration supplies
its unit. Convert the returned center and absolute interval together. Raw
sample magnitudes do not train an axis for an arbitrary derived quantity.
For measured samples, standard deviation and original-observation percentiles
require a custom center declared in the observation unit. Bootstrap intervals
are already in the coordinate system returned by the estimator.

Direct bar heights are signed differences from the resolved baseline: convert
both endpoint declarations with point conversions and heights/gap widths with
difference conversions into the target axis unit. Spans convert both absolute
endpoints independently. Baselines retain their original point value and target
display value; a nonpositive log baseline reports the actual source/display value.
Time-axis heights require exact duration deltas and a matching explicit baseline;
time spans keep exact temporal endpoints.

For a nonlinear display conversion, form relative error bounds at the original
matrix estimate or numeric span end. Express both nonnegative distances in
that point's difference unit. A bare distance inherits the source axis unit
even when the end column carries a different prefix. Then convert
`end - minus` and `end + plus` as positions. Order the displayed bounds
while retaining the original offset bindings and members. Signed heights
still require an affine conversion. For every numeric bar, reject a positive
error distance if its endpoint rounds back to the center. A zero distance
may intentionally coincide with the center.

Numeric bar labels evaluate `endpoint` and `segment` from the prepared
scientific bar in target coordinates rather than reconstructing values from
screen pixels. `endpoint` formats the converted point endpoint; `segment`
converts the original signed segment delta with a difference converter when one
exists (avoiding affine point offsets such as `+32 °F` on temperature
differences), and uses the displayed target span difference under nonlinear
conversions. Per-entity bar-label padding represents CSS pixels and accepts
unitless or `CSS_px` values, rejecting physical measurement units. Stacked bars sum additive contributions. Convert readings of independent
powers to a common linear unit before grouping or stacking them. A change
of logarithmic reference can be affine while the readings remain levels:
the zero point in dBm represents 1 mW. Temperature points also require a
distinct, additive difference quantity for a stack. Sample bars selecting
`Summary::Sum` apply the same additive-unit validation, rejecting logarithm
levels and temperature points rather than summing those coordinates.

Stackplot uses the same additive-unit rule for each contribution, including
the operands of `Total` and `Sign`. Resolve source declarations and inherited
units on the contribution axis. Check independent series and matrix fields
before conversion can hide their original roles. A temperature of unknown
role requires an explicit difference declaration on its original scale.
Neither normalization nor a conversion that maps zero to zero establishes
additivity. An unnormalized stack also requires an additive display unit
and a zero-preserving linear conversion. The abscissa may be a position.

## Logarithmic coordinate differences and densities

For a logarithmic coordinate `z = factor · log_base(r)`, `difference()`
removes the origin and retains the coordinate convention. One interval
unit represents `ln(base) / factor` in the corresponding natural logarithm
coordinate. Derive the scale from the reviewed ratio definition matching
the base, exact factor and ratio role of the position. Reference changes
such as dBm to dBW add no offset to widths.

| Position | Coordinate difference | Semantic power | Natural logarithm interval |
|---|---|---|---|
| dBm, dBW, dBµW, power dB | `ΔdB[power]` | `log_power` | ln(10) / 10 |
| dBV, dBu_audio, dBu_field, dBµV, referenced SPL, amplitude dB | `ΔdB[amplitude]` | `log_amplitude` | ln(10) / 20 |
| power Np | `ΔNp[power]` | `log_power` | 2 |
| amplitude Np | `ΔNp[amplitude]` | `log_amplitude` | 1 |
| decade | `Δdecade` | `log_ratio` | ln(10) |
| octave | `Δoct` | `log_frequency_ratio` | ln(2) |

Levels and logarithmic ratios remain position units. Ordinary products,
quotients, powers and additive stacking are invalid for those positions.
Coordinate differences are linear: they can form rates, products and
inverse measures. `log_kind()` reports the convention of a single
difference. A difference cannot convert to a position, a linear ratio
or `1`. Match all signed semantic powers for ordinary conversion, even
when two numerical slopes happen to coincide. In particular, keep power
and amplitude separate and keep the generic decade distinct from the
frequency octave. Cancel matching logarithmic scale factors exactly before
evaluating remaining powers with directed bounds.

For a density, derive the natural ordinate unit with
`position.difference()?.pow(-1)?`. Changing between compatible log
coordinates converts the inverse unit with the reciprocal slope. When
the position conversion is nonlinear, use `convert_density` at each
source coordinate or `convert_bin_density` on the actual bin endpoints
before converting the resulting ordinate to another compatible unit.
For example, `1` to `decade` gives `p_z = ln(10) · r · p_r` at positive
`r`. A unit-density bin from 1 to 10 becomes a bin of average density 9
from 0 to 1. A geometric `AxisScale::Log10` alone leaves the measure intact.
Histogram `kde_overlay` retains raw KDE density in its natural inverse-position
or Δdecade⁻¹ unit. The `kde_raw` readback independently converts raw density
to the displayed coordinate's natural inverse-position or Δdecade⁻¹ unit and
rounds that column once; any nonzero raw conversion that would round to zero is
rejected as binary64 underflow, never relaxed to zero. The displayed
`MatchArea` density instead combines the original source-unit density, the
exact match-area multiplier and the absolute inverse position Jacobian
`|dx_source/dx_target|` before one final binary64 rounding, including affine,
nonlinear and decreasing position conversions; decreasing conversions reverse
the displayed node order (and cumulative node order). `ExpectedBinMass`
converts per-bin expectations with the same bin width, target-unit and Jacobian
rules as bars. Supplied KDE columns keep their own values and are never
re-estimated. Result geometry with an overlay is display readback and is
rejected as a direct raw-density input; `kde_raw` is the raw
displayed-coordinate/natural-unit pair used to construct fresh geometry.
Supplied overlay integrals, match-area products and expected-bin scaling retain
exact binary64-ratio arithmetic until the final displayed value, including
display unit conversion; `kde_scale` is the binary64-rounded exact multiplier.

Use the existing scientific `expression` for these atoms and their powers.
ASCII uses `delta_` in place of `Δ`, for example `delta_dB[power]^-1`.
The qualifiers on dB and Np are required. Replay parses the expression
against the captured definition profile. No logarithmic reference, base,
factor or separate role field is supplied for a difference. Reject UCUM
export when the coordinate semantics cannot be represented.

## Sources, configuration and preparation

A source declaration interprets otherwise bare inputs on its actual role.
An existing column unit takes precedence over inherited defaults. A
conflicting declaration is an error. An explicit target never supplies a
missing source. Keep per-field measurements with the original keys, slots
and validity through selection, duplication, mapping and rebinding.

A reduction across measured fields uses a single observation coordinate.
For a common prefix family, use the unprefixed family unit (kg for mass)
before computing means, bins, kernels or fits. A homogeneous input keeps
its original unit. Interpret estimator parameters such as histogram bin
widths in that observation coordinate. A display target does not select
a statistical model. When fields lack a common family, convert samples
explicitly before constructing the plot: averaging dBm readings and
averaging their powers answer different questions. Preserve original
field slots, masks and fit observations for readback.

For measured sample reductions, a full recipe stores the resolved
`analysis_unit` on the corresponding physical axis. A compatible replacement
retains its own source unit and is converted to this coordinate on the
operation's working copy before reduction. This preserves bin widths and
the distinction between averaging levels and averaging powers. Validate
the source independently of the display relation. Reject an analysis
unit on a non-sample role or in the absence of a measured source.

Capture a bare configuration coordinate in the fixed target in force at
the edit, otherwise in the unique established source reference. If neither
exists yet, bind it at the first unambiguous declaration. An explicit
`Quantity` carries its own reference. An unresolved mixed input requires
a reference before a bare position can be interpreted. Preserve captured
references across edits, clearing a target, and recipe round trips.

| Authored order | Physical window at display |
| --- | --- |
| `x_unit("mm")`, `x_limits(0, 20)`, `x_target_unit("cm")` | 0–2 cm |
| `x_unit("mm")`, `x_target_unit("cm")`, `x_limits(0, 20)` | 0–20 cm |
| Explicit 0 mm and 20 mm bounds in either order of configuration | 0–2 cm |

Resolve the target in the current operation before layout, scale training,
tick generation and formatting. Use the training domain by default, or
the physical visible window when selected. A shared tick group selects a
single effective unit. A domain-only group may keep different compatible
units: transform explicit windows, automatic seeds and every round of
feedback into a common reference and transform the result back to each
member. Apply the same physical interpretation to child windows and
their parent projections.

For faceted plots, resolve shared channel targets and scale domains over
the complete group before splitting panels. Join each local channel view to
its axis view by the original facet key, including after display reordering.
A local axis edit must not repeat other facets’ channel conversions or
change their selected source rows.

Automatic prefix selection varies the first eligible atom over approved
decimal engineering prefixes. Reparse and check the atom, prefix, signed
power and temperature role, then convert the finite domain endpoints.
Skip a candidate if either endpoint is unrepresentable or distinct endpoints
would coincide. Minimize the largest absolute converted endpoint subject
to it being at least one; if none qualify, maximize it below one. A single
zero-only or nonfinite source domain retains its unit.

Thus 1000 m² stays in m² and 10⁶ m² reaches 1 km². For a denominator,
2000 s⁻¹ becomes 2 ms⁻¹. Radians admit prefixes (0.002 rad becomes 2 mrad);
degrees retain their scale. Automatic selection preserves a percentage
or a fraction in its own unit. Converting between them needs a fixed target.

Retain original observations, author settings, keys and validity. Convert
a private working view. Preserve the producer's calculation space and the
meaning of supplied estimates. Transform positions, intervals, differences,
areas and probability densities according to their actual roles. A change
of density variable must preserve mass. Formatting and layout consume the
resolved values. `Unit::canonical_expression()` and `UnitFormat::Unicode`
retain plain Unicode strings, whereas automatic rendered unit labels (axes,
secondary axes, matrix variables, guides and scale bars) typeset integer
powers other than one via structured `TextRun::Superscript` runs (`−` U+2212
and ASCII digits) while keeping the canonical Unicode reading as `alt_text`.
Frozen output keeps its effective units and projections even when a later
operation makes a different selection.

### Author coordinates and frozen projections

Resolve each data component of a guide, mark, clip or text anchor in the
coordinate system it uses. A data rectangle has an origin and directed
spans. Under an affine map convert each span as a difference. Under a
nonlinear map convert both endpoints and restore their order. A constant
data-space direction or a regular pixel grid requires a map that preserves
that geometry. Device lengths, panel fractions and post-projection offsets
retain their own meaning. An explicit physical position on a device-only
component is an error.

A numeric `DataCoordinate` stores its magnitude and optional unit together.
Use the same representation in data positions, mixed text positions, picking
and projected placements. In a frozen panel a bare inline position uses the
selected axis's effective unit. A bound observation needs its own source
or the supplier's explicit source default. Retain the donor's statistical
coordinate when replacing its display policy. Only the receiving axis can
authorize a new cross-dimensional conversion. Preparing a placement leaves
the donor, the panel's domains and the frozen ink unchanged.

### Regional density estimates

Matrix stores source and target units by original variable key. A physical
equivalency applies to that key in both directions of the matrix. Marginal
uses the x and y policies of the joint panel. A mounted univariate plot
shares only the measurement direction. Preparing a standalone regional
result resolves just its variable or strip; rendering resolves every
occupied direction. Rebinding a column with an inherited unit still
requires a compatible source declaration.

Estimate the bandwidth and evaluate each Gaussian curve on the source
grid. Convert density at each original node using the absolute inverse
derivative. Reverse the grid and every corresponding curve together for
a decreasing map. Keep observation order, membership, counts and group
fractions. Compute the displayed maximum after conversion.

Standalone sample Density evaluates its selected built-in kernel in the authored
measurement coordinate. Scott and Silverman bandwidths and an explicit
`Absolute(h)` are source interval widths in that coordinate; `adjust` scales the
final width. Its scientific result and frozen results retain the actual kernel
and bandwidth. Affine target conversion scales the reported bandwidth with the
interval slope; a nonlinear conversion retains the source width and
`bandwidth_reference()` while converting each density node. The other density
producers in this section keep their Gaussian Scott defaults.

For cumulative Density the ordinate is dimensionless and accepts a compatible
probability target. The companion density is per displayed position interval
and receives the ordinary density Jacobian. On a decreasing position
conversion integrate the upper tail directly, then reverse the nodes and
both sets of ordinates. Reversing the visible axis alone leaves all fields
unchanged. The evaluation interval is specified in the sample coordinate
and is independent of axis limits.

Bare explicit evaluation points use the sample unit. Convert measured points
to the sample coordinate before evaluating the kernels, validating order
after conversion. A measured grid needs a compatible sample unit. A position
target subsequently converts the evaluation coordinates, density and
cumulative integral together; the authored grid remains unchanged.

`bandwidth()` and `bandwidth_unit()` refer to the displayed interval for
an affine map. For a nonlinear map they retain the source width and its
interval unit, `bandwidth_reference()` identifies the source coordinate
including any logarithmic reference, and `display_bandwidth()` is absent.
Density is per additive coordinate interval. For example, dBm and dBW
share `delta_dB[power]`; amplitude decibels use `delta_dB[amplitude]`.
A position-only panel needs neither a bandwidth nor a density measure.

Supplied density curves (`Plot::density_curve(x, density)`) convert their
supplied `x` coordinates and `density` ordinates through the same position and
Jacobian measure without invoking any kernel estimator. A measured `density`
column requires a compatible position unit; an affine or nonlinear position
target converts both `x` and `density`, reversing node order, ordinates, and
per-node source member slots together on a decreasing map.

ECDF samples keep their original `x` coordinate and unit while each displayed jump
coordinate converts through the selected target; a decreasing relation
reverses node order and the step continuity without exchanging the inequality.
Unweighted count keeps an exact integer payload; its field unit is `count`
when the sample x axis has a unit and absent otherwise. Weighted count retains
the additive weight unit; proportion has unit `1` and percent has unit `%`.
When a target statistic unit is selected, its conversion applies to the exact
mass ratio (including strict-tail total baselines and weighted counts) before
the final binary64 rounding; the unconverted branch keeps its original
rounding path. The required normalization denominator is the population mass in
that original weight sense. A full recipe retains the source and target
declarations for replay.

## Local x scale bars

`Plot::scale_bar(length)` adds one `ElementRole::ScaleBar` guide in an
added layer. Without that request there is no scale bar. Its x interval
and generated text share one element identity, visibility and pick owner.
The guide contributes no observations to training and does not expand a
window. `scale_bar_with` selects a corner, unit and guide destination.
The default anchor is the lower left of the resolved mark panel.

Require a finite positive difference and an actual measured numeric x
axis. Apply the capture rules above to a bare length. A `Quantity` or an
explicit unit supplies one reference; specifying both is an error. For
mixed sources without a unique reference, require an explicit quantity
or fixed target. Convert between **difference units**: a 10 °C interval
spans 18 °F. The label shows the declared magnitude and its difference
unit. The axis title follows the effective display unit unless overridden.

Inset the anchor 12 CSS px from both edges of the selected corner.
Invert the x mapping there, including reversal and any retained break
map. Add the converted difference toward the panel interior, then project
both endpoints. A log or symmetric log bar describes that local interval
only. Reject a gap at the anchor, a segment spanning a break, collapsed
endpoints, insufficient space for the interval or its label, and mappings
without a verifiable horizontal inverse. Never trim a distance to fit.
This contract covers the primary x axis; it does not define a geodesic.

Check the segment and complete label footprint together against the
panel frame. A visible frame stroke reserves its inward half-width plus
a 2 CSS px reading clearance, and the segment includes its own stroke
half-width; when that required margin exceeds the 12 CSS px corner
inset, move the anchor inward and invert and re-project the physical
length from the new anchor instead of shortening it. Otherwise preserve
the 12 CSS px anchor. Shift the complete label inward just enough to
keep its ink within those four margins; if it cannot fit uncut, reject.
Do not crop or shrink the label and do not move the line to make room
for a label that only needs horizontal inward adjustment.

Reading and remounting retain the length, reference, corner and target.
A full recipe serializes this declaration, including a portable unit
definition when bound. Style transfer preserves the receiver's distance.
Rebuilds measure again on the receiving axes. Frozen replay retains the
measured geometry and text, and placement on a frozen projection uses
that panel's captured effective unit.

## Stem baselines and axis units

`Plot::stem(position, value)` converts numeric `position` measurements on the
position axis and `value` measurements on the value axis according to
`orientation` (`Vertical` places `position` on X and `value` on Y;
`Horizontal` swaps displayed axes). The default zero baseline and any
`Baseline::constant` value are interpreted in the value axis's source unit and
converted to the effective target display unit; per-observation
`Baseline::values` columns with compatible units convert first to the value
source unit and then to the display unit, rejecting incompatible units.

## Errorbar arm offsets, endpoints, and temperature differences

`Plot::errorbar(x, y, arms)` retains each axis's source unit during preparation
so error intervals are always computed in the original quantity domain before
display unit conversion or nonlinear scale transforms:

- **Offsets (`RangeErrors::symmetric`, `RangeErrors::offsets`).** Numeric
  offsets are difference quantities. On an axis with source unit `U` (including
  affine temperature scales such as `°C` or `°F`), bare numeric scalar offsets
  capture `U.difference()` as `RangeErrors::reference_unit` (preserved across
  recipe round trips and compatible source replacements, and updated when a
  post-construction source declaration binds a bare axis); bound error columns
  keep their own unit metadata (or default to the active axis's `U.difference()`)
  and are never governed by scalar `reference_unit`. Explicit
  `RangeErrors::unit` supersedes `reference_unit` for both scalars and bare
  columns. Unit-bearing offsets convert via difference-unit conversion into
  `U.difference()` (rejecting affine temperature-point units such as `°C` for
  offsets and requiring `Δ°C`, `Δ°F`, or `ΔK`). Endpoints
  `[center_src - minus_src, center_src + plus_src]` are computed in `U` first
  and then converted to the axis's target display unit as absolute quantities.
- **Endpoints (`RangeErrors::endpoints`).** Explicit lower and upper endpoints
  are absolute quantities in the axis domain; bare numeric scalar endpoints
  capture `U` as `RangeErrors::reference_unit` without affecting bound columns,
  and unit-bearing endpoints convert directly to `U` (and then to the target
  display unit), preserving affine temperature-point conversions.
- **Decreasing Conversions & Precision Collapse.** Under a decreasing display
  conversion (`Converter::is_decreasing()`, such as `s` to `Hz` via
  `Equivalency::period_frequency()`), error arms preserve original source-lower
  and source-upper identity for caps (`ElementSide::Lower` / `Upper`),
  one-sided limit direction (`lower_only` points toward larger source values,
  `upper_only` toward smaller source values), bidirectional limit arrows, and
  one-sided automatic domains, taking ordered min/max only where a geometric
  display interval is needed. A nonzero error magnitude or distinct endpoint
  pair whose source arithmetic or display conversion collapses back to the
  center (or collapses distinct endpoints together) is rejected with the source
  observation slot; true zero magnitudes remain valid.
- **Temporal Axes & Nonlinear Scales.** On `Date`, `Instant`, and `Duration`
  axes, offsets require real `Duration` scalars or `DurationValues` (nonnegative)
  and add/subtract exact nanoseconds/days; endpoints require matching real
  temporal values. On nonlinear scales (such as `Log10`, `Log`, or `Logit`),
  original endpoints are computed first and validated against the nonlinear
  scale domain rather than adding offsets in transformed space.

## Rugplot value axis and coordinate baseline units

`Plot::rugplot(value)` converts numeric `value` observations along the active
value axis (`X` for `AxisSide::Bottom` / `AxisSide::Top`, `Y` for
`AxisSide::Left` / `AxisSide::Right`) using that axis's source unit, target
display unit, and equivalency. `RugBaseline::Edge` stays anchored on the
physical panel edge regardless of perpendicular axis units; when
`RugBaseline::Coordinate(c)` is used on a perpendicular axis with declared
source/target units, `c` converts with that perpendicular axis.

## Strip axis units and native-scale categories

`Plot::strip(category, value)` converts `value` measurements on the value axis
(`Y` when `Orientation::Vertical`, `X` when `Orientation::Horizontal`). When
`native_scale(true)` is enabled on numeric `category` measurements, the
category axis retains and converts its declared physical unit on the category
axis (`X` when `Vertical`, `Y` when `Horizontal`); discrete categorical axes
accept slot and CSS pixel position offsets and reject numeric data-unit offsets.

## Eventplot time, lane center, and lane length units

`Plot::eventplot` / `Plot::eventplot_sets` converts numeric `time` observations
along the active time axis (`X` for `Orientation::Horizontal`, `Y` for
`Orientation::Vertical`). Per-lane `line_offsets` are position quantities on
the perpendicular lane axis and `line_lengths` are nonnegative difference
quantities (numeric delta units or exact `DurationValues`). For each lane `i`,
`line_lengths[i]` converts as a difference unit into `line_offsets`'s source
unit, endpoints `[center_i - length_i / 2, center_i + length_i / 2]` are
computed in that source unit first, and only the resulting endpoints convert to
the lane axis display unit.

## Timeline interval and lane-extent units

`Plot::timeline(start, end)` and `Plot::timeline_durations(start, duration)`
keep raw inputs in their source units until span endpoints are formed. For
numeric `start` + `end`, both endpoints convert as absolute point quantities
(including affine temperature scales). For numeric `start` + `duration`,
`duration` converts strictly as a difference unit (`Unit::difference`) into
`start`'s source unit, `end_raw = start_raw + duration_in_start` is computed
and checked against negative values, overflow, and collapse in source space,
and both resulting endpoints then convert as absolute points to the X display
unit. Exact temporal `Date`, `Timestamp` (including CF time), and `Duration`
spans compute endpoints in exact integer units before temporal axis projection.
When `.lane_extent(lane_lower, lane_height)` is supplied, Y-axis units derive
solely from vertical positioning (`lane_lower` as point, `lane_height` as
positive difference or `DurationValues`), never from the X time axis, following
the same source-endpoint-first conversion rule before Y projection.

## OHLC price and bar-width units

`Plot::ohlc(time, open, high, low, close)` keeps raw time and price columns in
their source units until price ordering (`low <= min(open, close) <= max(open, close) <= high`),
rising/falling classification, and horizontal bar edges `[t - w/2, t + w/2]` are
computed. All four price columns must share one compatible physical dimension
and convert as absolute point quantities (including affine temperature scales or
decreasing equivalencies) to the Y display unit after raw validation. Numeric
`MarkWidth::data` widths convert strictly as difference units (`Unit::difference`,
including temperature differences) into the X source unit before computing raw
left/right edges and projecting both edges to the X display unit. Temporal
`MarkWidth::duration` widths and automatic local positive spacings compute exact
integer differences relative to the prepared temporal axis origin before
display projection, preserving precision under large origins and narrow time
intervals.

## Calendar heatmap value units

`Plot::calendar_heatmap(dates, values)` preserves the measurement unit of
`values` on `CalendarResult::unit()` and across daily `Sum`, `Mean`, `Min`, and
`Max` aggregations. `Sum` requires additive units, as for sample bars. A
color target or equivalency converts each reduced daily value once before
training the scale, including when several panels share the scale.
`CalendarAggregate::Count` counts nonmissing measurements and has no
measurement unit on either the result or the fill scale.

## Stage funnel additive ratio-scale units

`Plot::stage_funnel(stage, value)` models nonnegative quantities whose ratios,
stacked sums, widths, and polygon areas require an additive ratio scale with a
true physical zero. Source and display units on the horizontal value axis must
be additive (`Unit::is_additive()`: linear ratio quantities and explicit
difference scales; offset temperature points such as `degC` and logarithmic
levels such as `dBm` are rejected). Conversions via `x_target_unit` or recipe
source rebinding require a positive zero-preserving linear conversion
(`is_affine()`, `convert(0.0) == 0.0`, `convert(1.0) > 0.0`), leaving all
per-series ratios and width/area proportions invariant while presenting stage
labels and `StageFunnelResult::values` in the effective named display unit.
Compute stage ordering, ratios and geometry from the supplied quantities
before display conversion. Rounding converted stage labels must never
change which stages compare equal or any of the three denominators.

## Function curve source-quantity evaluation and display units

Univariate function lines (`Plot::line_function`) and 2D parametric curves
(`Plot::line_path_function`) always evaluate in source quantity units before
converting sampled coordinates to effective display target units. A univariate
interval constructed with `CurveDomain::quantities` or `.with_unit(...)` (or
measured explicit `nodes`) supplies the x-axis source unit and participates in
`UnitTarget::Automatic` training without pre-converting the evaluation domain;
`SampleResult` preserves the source units on `parameters`, `x`, and `y`, while
rendering converts to `x_target_unit` / `y_target_unit`. Overlaid
`CurveDomain::HostAxis` windows convert back from the host display unit to the
curve's source unit before evaluation. For `LinePath`, `parameter_unit` stays
independent of the spatial `x` and `y` display axes.
When rebinding a measured evaluation grid, convert compatible replacement
nodes to the captured parameter unit before applying native coefficients.

## Ridgeline axis units

`Plot::ridgeline(category, value)` and `Plot::ridgeline_curves(profiles)` convert
measurement coordinates on the horizontal `X` axis using that axis's declared
source unit, target display unit, and equivalency. Converted densities scale by
the inverse Jacobian so curve integrals remain invariant, while `overlap`
controls vertical baseline spacing without altering scientific densities, grids,
normalization divisors, or counts. When `native_scale(true)` is enabled on
numeric or temporal `category` baselines, the vertical `Y` axis preserves and
converts its physical coordinate or exact temporal unit while scaling ridge peak
height relative to the minimum positive baseline spacing without shifting anchors.

For both supplied violins and ridgelines, a density column with its own unit
is converted from that unit. A bare density uses the reciprocal of the
coordinate's difference unit. An auxiliary measurement without a unit uses
the original coordinate unit. Convert an explicitly measured auxiliary
column to the original coordinate unit before applying the position axis's
equivalency. A measured density or auxiliary needs a coordinate unit.
A decreasing conversion reverses each profile's node order together with
its input membership and exchanges lower and upper bounds. A quantile keeps
its original probability key. Compute sample means and quantiles in the
original measurement before projecting them. Unused auxiliary tables do
not expand the axis range.

## Dotplot and quantile dotplot units

`Plot::dotplot`, `Plot::dotplot_bins`, `Plot::dotplot_bin_edges`, and
`Plot::dotplot_quantiles` perform all Wilkinson dot-density binning, histodot
edge binning, and equal-probability quantile computation in the author's
analysis unit on the value axis (`X` for `Orientation::Horizontal`, `Y`
for `Orientation::Vertical`). Full sample recipes preserve that unit so that
a compatible replacement cannot reinterpret a width or edge. Supplied bins
and supplied quantile points keep their own units. Display positions, `DotplotResult` centers and
bounds, and `QuantileDotResult` quantile values convert to the value axis target
display unit (including decreasing equivalencies) only after scientific
preparation completes. `DotplotResult::bin_width()` reports the trained
width for its own scope in display difference units. Explicit edge lists,
supplied bins and nonlinear axis conversions have no single such width.
The perpendicular stack uses physical page space. It has no source unit;
a measured overlay host retains its own axis. Supplied `quantile_probabilities` must remain
dimensionless probabilities in `(0, 1)` (units such as `%` are rejected).

## Area, Ribbon, and FillBetween source-quantity evaluation and display units

`Plot::area`, `Plot::ribbon`, and `Plot::fill_between` keep their logical
predictor (`x`) and paired response columns (`value`/`baseline`, `lower`/`upper`,
or `first`/`second`) in their original source units throughout scientific
preparation. Paired response columns with distinct compatible units (for
example, `m` and `cm`) convert to their common source unit before checking
`Ribbon`'s `lower <= upper` ordering, sorting by original `x`, computing exact
linear curve crossings `(x*, y*)`, or evaluating `FillInterpolate::StepMid`
midpoints. Only after source-space geometry is constructed do vertices convert
to the effective display target units (respecting `Orientation::Horizontal`
when resolving physical `X` vs `Y` display axes). Consequently, decreasing or
nonlinear unit conversions (such as wavelength `nm` to frequency `THz` under
`Equivalency::spectral()`) preserve source ordering, original-quantity crossing
coordinates, and curved display edges through adaptive subdivision.

For `Area`, a bare numeric scalar `Baseline` obeys the bare-coordinate capture
rule on the active value axis (physical `Y` when vertical, physical `X` when
horizontal): it captures the fixed display target in force at the edit,
otherwise the unique established source reference, or binds at the first
unambiguous unit declaration (including after an orientation change). An
explicit `Quantity` scalar baseline keeps its own unit, and a bound baseline
column keeps its column unit without double conversion. Captured scalar
references are preserved across target edits, target clears, orientation
changes, and recipe round trips without rewriting the authored scalar value,
and recipes reject contradictory scalar-unit baseline declarations.

## Euler boundary coordinates and area shares

`Geometry2D::keyed_ellipses` uses `[n,2]` centers and positive semi-axes
in one optional planar unit. `rotation_deg` measures degrees from positive
x toward positive y. Equal semi-axes define a circle. The same planar unit
applies to all vertices and holes of `keyed_polygons`. Returned `areas`
use its square; omitting the unit gives dimensionless coordinates.
`get_keyed_ellipses()` and `get_keyed_polygons()` preserve the authored
order and unit. The independent target mass follows the UpSet rules below.
Share errors, numerical uncertainty and stress are dimensionless.

## UpSet counts, weighted mass, and unit preservation

`Plot::upset` separates dimensionless exact integer counts from measured
physical mass. Unweighted indicator rows and `SetMembership::counts` stay in
exact arbitrary-precision integer arithmetic (`ExactInteger`) with no unit and
never round through `f64`. Attaching nonnegative finite `weights` with a unit
to indicator rows, or supplying `SetMembership::mass` with `.unit(...)`, switches
intersection totals, marginal set totals, union, population, and outside mass to
`f64` mass preserving the source unit (`UpsetResult::mass_unit()`), while
indicator-mode `member_counts` remain exact observation counts. Unit-bearing
weights and supplied mass must each use one common additive unit. Linear
quantities and explicit temperature differences are valid. Reject temperature
points, unresolved temperature roles and logarithmic levels or ratios before
aggregation, including when a recipe binds replacement weights. Unitless
mass remains valid. Preserve the source unit across display filtering,
`UpsetResult` readback, and recipe capture/rebinding.

## Paired scatter

Fit covariance and data ellipses in the original observation coordinates.
Apply a display unit change to the finished center and retained pairs. For
an affine change with diagonal scale A and shift b, the center becomes
Aμ+b and the covariance becomes A S Aᵀ. Matrix entries use difference
products (xx, xy, yy); translation leaves scatter, rank and the robust
stopping criterion unchanged. Scale the original moments before rounding
each result to its display unit. Principal radii are numerical lengths in
the declared coordinate basis; unequal dimensions have no shared length.

A nonlinear unit change cannot preserve the ellipse model. Reject it for
both samples and supplied matrices. To model a different quantity, convert
the observations explicitly before fitting. Axis scales still apply to the
resulting contour at projection.

A Euclidean radius uses the specified difference unit or the original
horizontal difference unit. Both axes must admit that common distance
(or both be unitless). Converting the radius to each displayed difference
unit independently may give unequal numerical radii. A supplied center
uses the original point units. Neither canvas shape nor scale reversal
participates in the metric.

## Horizon differences

Resolve response and baseline as points in a common source unit before
subtraction. Width, signed deviation, folded height and per-band thickness
are differences. A measured fixed width keeps its declaration unit across
rebinding and converts as a difference. Changing the display unit applies
only the scale factor to folded heights, including for offset temperatures.
The folded axis requires a linear scale and increasing affine conversion.
Reject unrepresentable deviations or a nonzero trained width that rounds to
zero. Threshold comparisons use the unrounded source differences.

## Indicator differences and ratios

A common `unit` declaration covers bare value and reference operands;
`reference_unit` can declare a different compatible source representation.
An intrinsically measured value requires a measured or explicitly declared
reference. `target_unit` selects display coordinates. Interpret absolute
change as signed subtraction in those coordinates, with
`target.difference()` for the change. Convert both operands before rounding
the difference. For example 20 °C compared with 32 °F yields 20 Δ°C.
A supplied absolute change must already use a linear or difference unit;
temperature points and log positions are invalid.

Relative change is (value − reference) / reference on compatible ratio
scales. Reject affine units with nonzero origin, unspecified temperature
roles and logarithmic positions on either source or the display target.
To compare thermodynamic temperatures relatively, supply both as absolute
temperatures on a zero-origin scale. Differences may be compared to other
differences. An exact zero reference makes only the ratio unavailable.
Computed ratios have unit one. A supplied relative change must be
dimensionless and retains its declared scale unless converted explicitly.
