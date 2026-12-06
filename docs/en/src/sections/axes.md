<a id="axes"></a>
## Axes and numeric presentation

[简体中文](../zh-CN/index.html#axes)

<a id="numeric-policies"></a>
### Walkthrough: six numeric contexts in one composition

![Numeric formatting policies across six Canvas panels](gallery/numeric-policies/numeric_formats.svg)

The figure uses one formatting system in different scientific contexts. First
construct a percentage policy, a bounded adaptive policy and scientific notation.
The percent factor is explicit; changing displayed numbers does not change coordinates:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-formatters}}
```

The upper-left scatter leaves tick positions automatic. Its value callback calls
the built-in formatter, then adds `start:` to one reached label. This is a label
edit, not a locator or data transformation:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-axis}}
```

The other panels apply policies to a Heatmap's cells and guide independently,
available Coefficient labels, Waterfall totals, certified Forest Log10 powers and
SI/shared factors. Each consumer owns its complete semantic set. Canvas places
the six plots; the second SVG publication reuses the first Output:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-composition}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 05_numeric_formats`
to execute the complete program in the working directory.

[Complete source](examples/lichtung-plot/05_numeric_formats.rs) · [Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Full-size SVG](gallery/numeric-policies/numeric_formats.svg) ·
[Selectable-text SVG](gallery/numeric-policies/numeric_formats_text.svg) ·
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html) · [Back to gallery](#gallery)

<a id="axis-reference"></a>
### Position and formatting choices

Keep three decisions separate: scientific coordinates/domain, tick **positions**
(`TickGeneration`) and numeric **spelling** (`NumericFormat`). Limits do not select
a formatter; suffixes do not change data. Exact `x_ticks`/`y_ticks` are indivisible
and authoritative in either setter order, including empty labels that keep ticks.
Ordinary unanchored automatic continuous axes leave space around the data before
choosing ticks. Their default locator keeps the tick centers clear of visible
perpendicular frame sides by one tick length plus the two half stroke widths,
using the actual projected geometry. Tick labels and grid lines use the same
eligible positions; the display domain stays unchanged. A real bar baseline,
explicit `x_limits`/`y_limits` and explicitly selected tick sources retain their
semantics, including legal endpoint ticks. Adjacent representable domain
endpoints without an interior value retain their endpoint fallback.
Generated caps never truncate exact ticks. Actual categorical axes reject numeric
instructions; Matrix and the special Heatmap axes do not acquire a global
numeric X/Y setter. Matrix instead accepts
`matrix_tick_format("rain_mm", format)` on the actual original variable, or
`numeric_format(&format, NumericTarget::matrix_tick("rain_mm"))` in Rust.
In Python, use `numeric_format(format, target="matrix_tick", variable="rain_mm")`.
Both directions use the same policy; None restores only that variable's default.
Display labels and column order do not change the original target.

### Position sources

| `TickGeneration` constructor | Meaning |
| --- | --- |
| `automatic()` | Reset the complete choice to the measured default |
| `target(n)` | Approximately n positions; nice-step deviation/coarsening is allowed |
| `maximum(n)` | Bound the complete generated in-domain list, including endpoints |
| `additive(step)` | First-tried positive linear spacing |
| `log10_decades(step)` | First-tried integral Forest Log10 exponent spacing |
| `exact_count(n, space)` | Exactly n endpoint-including affine positions; zero is empty |
| `interval(step, origin, space, requirement)` | Origin-aligned fixed/preferred lattice |
| `multiplicative(anchor, ratio, requirement)` | Anchored geometric lattice in either direction |
| `function(callback)` | Fallible positions from the final actual view |

Counts use `usize`; there is no universal 10,000-position ceiling. Target/Maximum
must be positive. `maximum_count(Some(n))` adds one positive caller cap without
replacing the source; `None` clears it. A cap cannot be smaller than ExactCount.
Counts and parameters have read-only inspection without exposing implementation variants.

ExactCount(1) defaults to Lower; `.singleton(...)` selects Lower/Midpoint/Upper/
Position. For n≥2 endpoints remain fixed. On [0,10], count 4 requests
[0,10/3,20/3,10], with each affine position independently rounded once. It cannot
coarsen when labels fail to fit. `TickSpace::Data` uses raw units; Scale uses
scientific scale coordinates. On Log10 [0.1,10], three Scale positions correspond
to exponents [-1,0,1], unlike the Data midpoint 5.05.

For `interval(20,5,Data,Fixed)`, [5,95] contains [5,25,45,65,85]. Fixed keeps the
complete source or fails a real cap/fit/arithmetic constraint; a valid empty list
stays empty. Preferred may try complete coarser sources and its documented final
candidate. Each origin+k×step uses exact integer arithmetic and one binary64
rounding, including endpoint rounding cells, not epsilon membership or f64 indices.

Multiplicative anchors/ratios are finite positive, with ratio≠1. Ratios below one
retain their direction, not a rounded reciprocal. Each member uses the original
anchor and exact signed index, not a previous rounded member. Log10 operands stay
mathematical even beyond physical f64 powers; callbacks see `Multiplicative`
operands with canonical signed decimal indices. A negative linear view or gap may
be empty; a view containing zero and positive values has an infinite near-zero
tail and refuses. Preferred uses anchored stride sublattices, then an original
middle member, never an invented off-lattice midpoint.

```rust
{{#include ../../../../crates/lichtung-plot/examples/07_tick_generation.rs:example}}
```

### Actual-view callbacks and categorical labels

TickContext exposes axis, final domain/provenance, raw owner and actual CSS span.
Intrinsic preferences do not invoke the locator. Return Data or explicitly typed
Log10Exponents; raw limits exist only when genuinely retained. Normal view handling
retains unsorted/repeated in-window occurrences in source order, with original
indices. Equal coincident labels may share cells; incompatible painted text is a
layout nonfit, not a new uniqueness restriction. Empty output retains marks/frame/
title. There is no repair, fallback locator or implicit smaller-count retry.

```rust
{{#include ../../../../crates/lichtung-plot/examples/10_tick_functions.rs:example}}
```

`CategoryLabelSelection::every(stride)` selects labels without deleting categories,
marks, ticks or grids. Offset must be below stride; First/Last/Both/None endpoint
policies union full-domain endpoints without duplicates. Stride one is All. x/y
choices are independent and use final explicit/value/facet-local category order.
An unlabeled category can still require text in an annotation or guide.

```rust
{{#include ../../../../crates/lichtung-plot/examples/09_category_labels.rs:example}}
```

### Numeric policy reference

NumericFormat supports Decimal/Scientific/Engineering, General significant digits
and Integer Decimal/Binary/Octal/HexLower/HexUpper. Fractional precision is 0..=20,
significant 1..=21; adaptive bounds must be ordered. Decimal scale is -324..=324.
Formatting retains binary64's exact value: fractional-20 `0.1` becomes
`0.10000000000000000555`. A percent suffix alone appends `%`; decimal scaling or
`NumericRate::Percent` explicitly supplies the factor.

`multiplier` applies a finite signed factor exactly before decimal scaling/rounding,
without an intermediate f64 product. Choose NearestEven (default), NearestAway,
NearestTowardZero, TowardZero, AwayFromZero, Floor or Ceiling. NegativeZero and
TrailingZeros are independent; trimming fractional zeros does not trim integer zeros.
Engineering exponents are multiples of three, including e0.

Pinned d3-format 3.1.0 locales include 59 named IDs and complete custom token/
grouping definitions. No host locale is inferred. Grouping, accounting signs,
currency and rate suffixes compose explicitly; currency replaces the rate suffix,
not its factor. `NumericField` width counts Unicode scalars, not CSS pixels.
Literal nonempty prefix/suffix text is not localized as numeric digits.

Specifier grammar is `[[fill]align][sign][symbol][0][width][,][.precision][~][type]`:
types f/e/g/r/s/%/p/d/b/o/x/X/n or omitted. Examples include `.3s`, `,.2f`, `.1%`,
`#08X` and Unicode fill. Omitted type uses trimmed General/12 significant digits;
explicit types default to 6 except integer precision zero. Invalid combinations fail.

SI supports PerValue/WholeSet/Fixed selection and rounding carry promotion, saturating
at quecto/quetta. Decimal compact and custom exact thresholds/divisors are separate.
KeepThreshold uses unrounded magnitude; PromoteOnRounding freezes an order-independent
whole-set choice. Fixed requires KeepThreshold. Factors may be finite exact divisors,
arbitrary-size powers of ten or AutomaticDecimal. PerLabel/Shared units and one
measured explanation slot avoid redundant factors; required explanations cannot disappear.

`value_function` replaces labels individually; `set_function` returns NumericLabels
for the complete ordered semantic set and its common explanation. Lazy builtin
helpers preserve adaptive precision, locale and factors without recursive callback
invocation. Final returned text is not rounded/localized again. Contexts distinguish
intrinsic probes and actual sets, raw identities, owners and domains. Clones share
callback identity; independently constructed callbacks are not Shared-compatible
merely because output text matches. `builtin()` removes callbacks without resetting options.

Callbacks run serially once per reached context per terminal render, independently
of optional layout reuse. Candidates may create distinct sets. Exact ticks and
empty owners suppress callbacks; exceptions/cardinality failures propagate. Frozen
Output publications never invoke callbacks again.

Consumers are generated numeric axes, Heatmap/Beeswarm color guides, finite active
Heatmap cells, available point-only Coefficient labels, in-window Waterfall
totals, numeric point/line/fill-alpha guides, Matrix per-variable ticks
(`matrix_tick(key)`), secondary/floating axis major and minor ticks, point-size
and line-width guides, and individual axes of multi-component color keys
(`owner=scale_ref.component(i)`). For example,
`point_alpha_label_format(f)` or `numeric_format(f, target="point_alpha_label")`
in Python changes the displayed original values and threshold boundaries.
Rust uses `point_alpha_label_format(f)` or
`numeric_format(&f, NumericTarget::POINT_ALPHA_LABEL)?`. Clear the override
with None, or hide the guide to keep the policy for later use.

Temporal axes accept typed `DateValues`, `TimeValues` (with explicit `TimeZone`
and DST fold/gap validation; naive datetimes are rejected), and `DurationValues`,
projecting via exact integer differences and generating calendar, elapsed, or
callback ticks via `TimeTicks`. Continuous axes support nonlinear `AxisScale`
variants (`linear`, `log`, `symlog`, `asinh`, `logit`, and non-portable
`function`), visual reversal, open-interval `AxisInterval` breaks with spine
slash indicators, `MinorTicks`, `Aspect` constraints, infinite reference lines
and bands (`GuideSpec::line` / `x_band` / `y_band` in `data` or `projected`
space), converted and independent `SecondaryAxis` tracks, custom 2D
`Coordinates`, overlay `CoordinateGrid` lines, and `FloatingAxis` guides.

Adaptive precision is uniform over the complete semantic set, not chosen
per label to fit. Generated axes may try a different full source on text collision;
fixed value labels may repeat. Forest Log10 formats certified mathematical powers,
not rounded physical f64 powers. Shared guides require equal complete policies and
format their merged domain; shared ranges alone do not force identical ticks.

See the [numeric walkthrough](#numeric-policies) and
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html).
