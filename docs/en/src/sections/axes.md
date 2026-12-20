<a id="axes"></a>
## Axes and numeric presentation

[简体中文](../zh-CN/index.html#axes)

Axes separate three decisions: the scientific domain and units, tick positions
(`TickGeneration`), and the spelling of numbers (`NumericFormat`). Setting a
unit or a limit does not choose a formatter, and adding a suffix does not change
the data. This section starts with a complete numeric walkthrough, then covers
measured units, tick placement and date formats.

<a id="numeric-policies"></a>
### Walkthrough: six numeric contexts in one composition

![Numeric formatting policies across six Canvas panels](gallery/numeric-policies/numeric_formats.svg)

One formatting system can serve different scientific contexts. First construct
a percentage policy, a bounded adaptive policy and scientific notation. The
percent factor is explicit; changing displayed numbers does not change
coordinates:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-formatters}}
```

The upper-left scatter keeps tick positions automatic. Its value callback calls
the built-in formatter and adds `start:` to one reached label. This edits a
label, not a locator or the data:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-axis}}
```

The other panels apply policies to Heatmap cells and guides independently,
available Coefficient labels, Waterfall totals, certified Forest Log10 powers
and SI or shared factors. Each consumer owns its complete semantic set. Canvas
places the six plots; the second SVG publication reuses the first `Output`:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-composition}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 05_numeric_formats`
to execute the complete example in the working directory.

[Complete source](examples/lichtung-plot/05_numeric_formats.rs) · [Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Full-size SVG](gallery/numeric-policies/numeric_formats.svg) ·
[Selectable-text SVG](gallery/numeric-policies/numeric_formats_text.svg) ·
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html) · [Back to gallery](#gallery)

<a id="measurements"></a>
### Measurements and display units

A probe records 3, 12 and 18 millimetres. To compare its trace with a drawing in
centimetres, declare the measurements in mm and select cm for display. The point
at one second appears at 1.2 cm, while the original column remains available in
millimetres.

```rust
use lichtung_plot::{output::Format, units::Quantity, NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let plot = Plot::line(
        NumericValues::new("time", [0., 1., 2.]),
        NumericValues::new("displacement", [3., 12., 18.]),
    )
    .x_unit("s")?
    .y_unit("mm")?
    .y_limits(0., 20.)
    .y_target_unit("cm")?;
    plot.save_with("displacement.svg", Format::svg())?;
    let step = Quantity::new(12., "mm")?.to("cm")?;
    assert_eq!(step.value(), 1.2);
    Ok(())
}
```

```python
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.units import Quantity, UnitTarget

plot = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
plot.y_limits(0, 20).y_target_unit("cm")
plot.save_with("displacement.svg", "svg")
assert plot.data(DataRole.Y).numeric().unit.expression == "mm"

plot.y_target_unit(UnitTarget.automatic(domain="visible"))
plot.y_limits(Quantity(0, "mm"), Quantity(20, "mm"))
plot.save_with("automatic.svg", "svg")
```

The first window spans **0–2 cm** because the limits were entered while mm was
active. Moving the limit call after the fixed target makes the same numbers span
**0–20 cm**. A `Quantity` makes either order unambiguous. An automatic target
uses the training range by default; the second Python figure uses the visible
range instead. `NumericUnit` adds literal text to formatted numbers; use a
scientific target to move the coordinates.

When measured columns with different units share one axis, specify a common
target or request automatic selection. A bare column needs a source declaration.
A title such as “Distance (cm)” does not supply measurement information.

#### Marking a measured position

The guide and marker below both refer to the 12 mm reading at 1 s. The point is
specified in milliseconds and centimetres. You can change the display unit
after adding it; the marker radius stays in CSS pixels.

```python
import lichtung_plot as lp
from lichtung_plot.units import Quantity

trace = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
reading = Quantity(12., "mm")
trace.guide_horizontal(reading)
trace.add(lp.Element.point(x=Quantity(1000., "ms"), y=Quantity(1.2, "cm")).point_radius(5.))
trace.y_target_unit("cm")
frame = trace.render_for_picking()
assert frame.project(1., reading) == frame.project(1., 1.2)
frame.output.save_with("reading.svg", "svg")
```

A bare number in `frame.project` uses the displayed coordinates of that frame.
A `Quantity` keeps its own unit. The frozen projection still maps 12 mm to the
same point if you edit `trace` later.

<a id="distribution-units"></a>
#### Reading a distribution after changing units

A period histogram has two bins, 1–2 s and 2–4 s, with probability masses 0.25
and 0.75. Converting to frequency reverses their order. The second bin now spans
0.25–0.5 Hz, so its height is 0.75 / 0.25 = **3 per Hz**. The area still gives
the probability.

```python
import lichtung_plot as lp
from lichtung_plot.stats import BinField
from lichtung_plot.units import Equivalency

plot = lp.histogram(
    bin_lower=[1., 2.], bin_upper=[2., 4.],
    bin_height=[0.25, 0.375], bin_stat="density",
).x_unit("s").y_unit("1/s")
plot.x_target_unit("Hz", equivalency=Equivalency.period_frequency())
result = plot.stat_result()
units = {info.field: info.get_unit() for info in result.bins.fields()}
assert units[BinField.DENSITY].same_representation("1/Hz")
print(list(result.bins.values(BinField.WIDTH)))    # [0.25, 0.5]
print(list(result.bins.values(BinField.DENSITY)))  # [3.0, 0.5]
```

With samples, choose the bin width in the input unit. Here each bin spans one
second before conversion. Counts and their source rows travel with each bin.
Read `width` in the target difference unit, `frequency` in counts per unit and
`density` in probability per unit. `get_unit()` reports `count` for exact
integer counts in a measured histogram, and `None` for fields without a unit,
such as a group key.

```rust
use lichtung_plot::{
    plots::HistogramInput, stats::HistogramBins, units::Equivalency, NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let periods = NumericValues::new("period", [1., 1.5, 2., 4.]).unit("s")?;
    let plot = Plot::histogram(HistogramInput::samples(periods))
        .bins(HistogramBins::Width(1.))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let result = plot.stat_result()?;
    for field in result.bins().fields() {
        let unit = field.get_unit().map(|u| u.expression());
        println!("{}: {unit:?}", field.name());
    }
    Ok(())
}
```

For a continuous density, each evaluated height is divided by the absolute
derivative of the coordinate conversion at that node. The kernel is fitted in
the original measurement space. Converting millimetres to centimetres scales the
bandwidth by 0.1. For period to frequency or wavelength to frequency there is no
single converted bandwidth: `DensityResult.bandwidth_unit` and
`HistogramResult.kde_bandwidth_unit` in Python return the original difference
unit; in Rust call `bandwidth_unit()` or `kde_bandwidth_unit()`. The entire
evaluated support must be valid, including nodes outside the visible window.

For box plots, violins and rainclouds, set the value axis with `y_unit` and
`y_target_unit`. A decreasing conversion exchanges the lower and upper
quartiles. Violin and sample raincloud profiles expose units on `coordinate`,
`density` and `bandwidth`; normalized widths and strip positions are
dimensionless. Supplied bins, kernel-density nodes and raincloud geometry are
reused without fitting, and a supplied curve has no inferred bandwidth. Compare
`plot.get_geometry()` with the converted histogram's `result.geometry` or the
raincloud's `plot.stat_result()`.

#### Showing a distance with a scale bar

A river profile has samples at 0, 5 and 10 km. Add a 5 km bar at the bottom
left, then switch the axis to metres. The bar still spans 5 km and keeps that
label. The inferred title changes from `Distance (km)` to `Distance (m)`; an
explicit `x_label` keeps your wording.

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let profile = Plot::line(
        NumericValues::new("distance", [0., 5., 10.]),
        NumericValues::new("elevation", [80., 65., 50.]),
    ).x_unit("km")?.y_unit("m")?.scale_bar(5.)?.x_target_unit("m")?;
    profile.render()?;
    Ok(())
}
```

```python
import lichtung_plot as lp

profile = lp.line(x=[0., 5., 10.], y=[80., 65., 50.]).x_unit("km").y_unit("m")
profile.scale_bar(5).x_target_unit("m")
profile.scale_bar(500, unit="m", anchor="top_right")
profile.caption(
    "Each scale bar measures a distance at its corner of the plot."
)
profile.render()
```

After `x_target_unit("m")`, a new bare `5` means 5 m. To specify 500 m in either
order, use `Quantity::new(500., "m")?` in Rust or `Quantity(500, "m")` in
Python. Rust also accepts
`scale_bar_with(500., ScaleBarOptions::default().unit("m")?)` with
`ScaleBarOptions` from `lichtung_plot::elements`. Both Rust adapters follow
the same rules. On a log axis the segment measures the interval at its own
corner; choose another corner or a shorter distance if it crosses a break or
does not fit. A scale bar appears only when requested.

#### Reading a sound pressure level

For a pressure level, the reference is part of the measurement. Use
`dB re 20 µPa` (common in air) or `dB re 1 µPa` (common underwater). The same
20 µPa root-mean-square pressure gives 0 dB on the first scale and about
26.0206 dB on the second: `20 log₁₀(20 / 1)`. The difference comes from
changing the reference; it says nothing about acoustic energy transferred between
media. A bare `SPL` needs a reference.

| Measurement | Explicit choices |
| --- | --- |
| Signal level | `dBu_audio` for 775 mV RMS, `dBu_field` for 1 µV/m, `dBµW` for 1 µW |
| Gas billing | `US_therm` for 105.4804 MJ, `EC_therm` for 105.506 MJ |
| Volume | `US_cup` for 236.5882365 mL, `FDA_cup` for 240 mL on nutrition labels, `imperial_cup` for 284.130625 mL |
| Pixel density | `254 ppi` equals `100 ppcm`. Converting pixels to physical length requires the pixel pitch. |

#### Adding independent powers

A reading of 0 dBm means 1 mW. For two independent sources, add the powers in
milliwatts. The result is 2 mW, about 3.0103 dBm. Convert a column of levels to
linear power before passing it to a stacked bar.

```rust
use lichtung_plot::units::Quantity;

fn main() -> lichtung_plot::Result<()> {
    let source = Quantity::new(0., "dBm")?.to("mW")?;
    let total = Quantity::new(2. * source.value(), "mW")?.to("dBm")?;
    assert!((total.value() - 3.0103).abs() < 0.0001);
    Ok(())
}
```

#### Choosing when to convert observations

The mean of **0 and 20 dBm** is 10 dBm. Display that mean in milliwatts and the
bar ends at **10 mW**. To find the arithmetic mean power, convert the
observations first: 1 and 100 mW average **50.5 mW**. A bar also needs a valid
baseline; 0 dBm maps to 1 mW, while 0 mW has no finite value in dBm.

A Q–Q plot can show periods as frequencies. Hiding the reference line lets the
points follow the reciprocal relation. To fit a straight line in frequency
coordinates, convert the samples before making the plot.

```python
import lichtung_plot as lp
from lichtung_plot.stats import SummaryField
from lichtung_plot.units import Equivalency

levels = lp.bar(category=["A", "A"], samples=[0., 20.]).y_unit("dBm")
levels.y_target_unit("mW")
assert levels.stat_result().values(SummaryField.ESTIMATE)[0] == 10.

periods = lp.qq(value=[1., 4., 2., 4.]).y_unit("s")
periods.reference_line("hidden")
periods.y_target_unit("Hz", equivalency=Equivalency.period_frequency())
assert list(periods.stat_result().observed) == [0.25, 0.25, 0.5, 1.]
periods.save_with("frequency-qq.svg", "svg")
```

<a id="axis-reference"></a>
### Tick positions, dates and numeric formats

#### Tick positions and formatting choices

Exact `x_ticks`/`y_ticks` are indivisible and authoritative in either setter
order, including empty labels that keep ticks without text. Ordinary unanchored
automatic continuous axes leave space around the data before choosing ticks.
Their default locator keeps tick centers clear of visible perpendicular frame
sides by one tick length plus the two half stroke widths, using projected
geometry. Tick labels and grid lines share the same eligible positions and the
display domain stays unchanged. A real bar baseline, explicit
`x_limits`/`y_limits` and explicitly selected tick sources keep their
semantics, including legal endpoint ticks. Adjacent representable domain
endpoints with no interior value keep their endpoint fallback. Generated caps
never truncate exact ticks.

Actual categorical axes reject numeric instructions; Matrix and special Heatmap
axes do not acquire a global numeric X/Y setter. Matrix accepts
`matrix_tick_format("rain_mm", format)` on the original variable, or
`numeric_format(&format, NumericTarget::matrix_tick("rain_mm"))` in Rust. In
Python use
`numeric_format(format, target="matrix_tick", variable="rain_mm")`. Both
directions use the same policy, and `None` restores only that variable's
default. Display labels and column order do not change the original target.

#### Tick position sources

| `TickGeneration` constructor | Meaning |
| --- | --- |
| `automatic()` | Reset the complete choice to the measured default |
| `target(n)` | Approximately n positions; nice-step deviation or coarsening is allowed |
| `maximum(n)` | Bound the complete generated in-domain list, including endpoints |
| `additive(step)` | First-tried positive linear spacing |
| `log10_decades(step)` | First-tried integral Forest Log10 exponent spacing |
| `exact_count(n, space)` | Exactly n endpoint-including affine positions; zero is empty |
| `interval(step, origin, space, requirement)` | Origin-aligned fixed or preferred lattice |
| `multiplicative(anchor, ratio, requirement)` | Anchored geometric lattice in either direction |
| `function(callback)` | Fallible positions from the final actual view |

Counts use `usize`; there is no universal 10,000-position ceiling.
Target and Maximum must be positive. `maximum_count(Some(n))` adds one positive
caller cap without replacing the source; `None` clears it, and a cap cannot be
smaller than ExactCount. Counts and parameters have read-only inspection without
exposing implementation variants.

ExactCount(1) defaults to Lower; `.singleton(...)` selects Lower, Midpoint,
Upper or Position. For n ≥ 2 endpoints remain fixed. On [0, 10], count 4
requests [0, 10/3, 20/3, 10], with each affine position independently rounded
once; it does not coarsen when labels fail to fit. `TickSpace::Data` uses raw
units; Scale uses scientific scale coordinates. On Log10 [0.1, 10], three Scale
positions correspond to exponents [-1, 0, 1], unlike the Data midpoint 5.05.

For `interval(20, 5, Data, Fixed)`, [5, 95] contains [5, 25, 45, 65, 85].
Fixed keeps the complete source or fails a real cap, fit or arithmetic
constraint; a valid empty list stays empty. Preferred may try complete coarser
sources and its documented final candidate. Each origin + k × step uses exact
integer arithmetic and one binary64 rounding, including endpoint rounding cells,
not epsilon membership or f64 indices.

Multiplicative anchors and ratios are finite positive, with ratio ≠ 1. Ratios
below one retain their direction instead of using a rounded reciprocal. Each
member uses the original anchor and exact signed index, not a previous rounded
member. Log10 operands stay mathematical even beyond physical f64 powers;
callbacks see `Multiplicative` operands with canonical signed decimal indices.
A negative linear view or gap may be empty; a view containing zero and positive
values has an infinite near-zero tail and refuses. Preferred uses anchored
stride sublattices, then an original middle member, never an invented off-lattice
midpoint.

```rust
{{#include ../../../../crates/lichtung-plot/examples/07_tick_generation.rs:example}}
```

#### Actual-view callbacks and categorical labels

`TickContext` exposes the axis, final domain and provenance, raw owner and
actual CSS span. Intrinsic preferences do not invoke the locator. Return Data or
explicitly typed Log10Exponents; raw limits exist only when genuinely retained.
Normal view handling retains unsorted or repeated in-window occurrences in
source order, with original indices. Equal coincident labels may share cells;
incompatible painted text is a layout nonfit, not a new uniqueness restriction.
Empty output retains marks, frame and title. There is no repair, fallback locator
or implicit smaller-count retry.

```rust
{{#include ../../../../crates/lichtung-plot/examples/10_tick_functions.rs:example}}
```

`CategoryLabelSelection::every(stride)` selects labels without deleting
categories, marks, ticks or grids. Offset must be below stride; First, Last, Both
and None endpoint policies union full-domain endpoints without duplicates.
Stride one is All. x and y choices are independent and use final explicit,
value-derived or facet-local category order. An unlabeled category can still
require text in an annotation or guide.

```rust
{{#include ../../../../crates/lichtung-plot/examples/09_category_labels.rs:example}}
```

#### Concise date and time ticks

Use `TimeTicks` to choose positions and `TimeFormat` to label them. Here two
observations span leap day. Daily ticks include intervening dates, and
`concise()` puts the shared year `2024` in a separate axis note:
`02-27`, `28`, `29`, `03-01`, `02`, `03`. The extra day on each side keeps both observations clear of the frame.

```rust
use lichtung_plot::{
    coordinates::{CalendarUnit, TimeTicks},
    data::{Date, DateValues},
    formatting::TimeFormat,
    output::Format,
    NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let days = DateValues::ymd("day", [(2024, 2, 28), (2024, 3, 2)])?;
    let ticks = TimeTicks::calendar(CalendarUnit::Day).format(TimeFormat::concise());
    Plot::line(days, NumericValues::new("value", [1.0, 4.0]))
        .x_limits(Date::new(2024, 2, 27)?, Date::new(2024, 3, 3)?)
        .x_tick_generation(ticks)
        .size(640, 360)
        .save_with("days.svg", Format::svg())?;
    Ok(())
}
```

```python
from datetime import date
import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import DateValues
from lichtung_plot.formatting import TimeFormat

days = [date(2024, 2, 28), date(2024, 3, 2)]
ticks = TimeTicks.calendar("day", format=TimeFormat.concise())
plot = lp.line(x=DateValues("day", days), y=[1.0, 4.0])
plot.x_limits(date(2024, 2, 27), date(2024, 3, 3)).x_tick_generation(ticks)
plot.size(640, 360).save_with("days.svg", "svg")
```

**Reading the labels.** The first tick after a change restores the relevant year,
month or day. Monthly ticks across New Year can read `2024-11`, `12`, `2025-01`,
`02`. The axis reserves space for its note and exports it with the labels. To put
the year on the first tick instead (`2024-02-27` above), use
`TimeFormat::concise().show_context(false)` or
`TimeFormat.concise(show_context=False)`.

**Language and display zone.** Omit `locale` for invariant text. Try
`TimeFormat::concise().locale("fr")?` or `TimeFormat.concise(locale="fr")`
for `28 févr.` and `1 mars`. Supported BCP 47 tags such as `zh-CN` use bundled
Gregorian data. Unsupported tags fail; the host locale is never used. Choose a
font that covers localized text.

For `TimeValues`, the display zone controls calendar alignment and local labels.
Override it on `TimeTicks` with
`.zone(TimeZone::iana("America/New_York")?)?` in Rust or
`zone=TimeZone.iana("America/New_York")` in Python (`TimeZone` comes from
`data`). Otherwise a common explicit source zone is inherited; mixed or missing
zones use UTC. Dates and durations reject zone overrides. Local input must resolve
daylight-saving folds and gaps; naive datetimes are rejected.

**Repeated and missing times.** A calendar locator keeps both occurrences of a
repeated reading in UTC order. For New York on 2024-11-03, a 15-minute grid over
06:00–06:45 UTC contains four ticks, all in the second 01:00 hour. Use
`TimeFormat::concise()` to show UTC offsets. For a schedule that uses only the
later occurrence and rejects missing readings, write:

```python
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import TimeZone

ticks = TimeTicks.calendar("minute", step=15, zone=TimeZone.iana("America/New_York"),
                           ambiguous="later", nonexistent="error")
```

In Rust, chain `.ambiguous(CalendarAmbiguous::Later)?` and
`.nonexistent(CalendarNonexistent::Error)?` on the calendar policy. Both enums
live in `coordinates`. Full recipes use the Python spellings:

```toml
[plot.axes.x]
time_generation = { kind = "calendar", unit = "minute", step = 15, zone = "America/New_York", ambiguous = "later", nonexistent = "error" }
```

`ambiguous` accepts `both` (default), `earlier`, `later` or `error`; the
choice applies before clipping to the window. `nonexistent` accepts `skip`
(default for seconds, minutes and hours), `next_valid` (default for days and
larger units) or `error`. `next_valid` moves to the first valid time on the same
date, even if midnight advances by only 15 minutes. A skipped date contributes no
tick, and coincident ticks count once. Use `elapsed` for constant spacing in UTC.

**Weeks and fortnights.** By default the sequence starts on the Monday of the
week containing the lower bound. To keep alternate Sundays fixed when panning,
choose one known Sunday:
`TimeTicks.calendar("week", step=2, week_anchor=date(2024, 1, 7))`. The Rust
equivalent is
`TimeTicks::calendar(CalendarUnit::Week).step(2)?.week_anchor(Date::new(2024, 1, 7)?)?`.
Set `week_anchor = "2024-01-07"` in a weekly recipe. Ticks extend both ways
from that local date, including across clock changes.

**Exact positions.** Use typed dates or instants, including on ndarray and Polars
lines; integers alone do not select a time axis. Projection uses exact integer
differences. The formatter reads ordered ticks from `automatic`, `calendar`,
`elapsed` or `function` without shifting fixed positions. For example, a
function returning both New York instants an hour apart during the 2024-11-03
fall-back gives `01:30-04:00` and `01:30-05:00`. Use `elapsed` for fixed
subsecond spacing; built-in labels keep up to nine fractional digits, so instants
one nanosecond apart stay distinct.

**Custom patterns.** The seven `TimeGranularity` keys are `Year`, `Month`,
`Day`, `Hour`, `Minute`, `Second` and `Subsecond` (lowercase in Python).
Quarter steps use Month and week steps use Day. Finer local fields can increase
precision for the whole set. Override just the keys you need with strftime-style
patterns:

- `formats` controls ordinary labels and `zero_formats` controls boundary labels
  such as the first day of a new month. For example, use
  `.zero_formats([(TimeGranularity::Day, "%Y-%m-%d")])?` in Rust
  (`formatting::TimeGranularity`) or
  `zero_formats={"day": "%Y-%m-%d"}` in Python's `concise` call.
- `context_formats` replaces the note using the first tick. An empty pattern
  here turns off the note for that granularity; include any fields needed to
  interpret custom labels.

Omitting `format` keeps automatic labels. For one repeated pattern use
`TimeFormat::pattern("%Y-%m-%d")?` or Python's `format="%Y-%m-%d"`.
Handwritten `x_ticks`/`y_ticks` labels stay verbatim and generate no note. For
`DurationValues`, use automatic labels or a duration pattern such as
`%H:%M:%S`; `concise` requires dates or instants.

#### Numeric format reference

`NumericFormat` supports Decimal, Scientific and Engineering notation, General
significant digits and Integer Decimal/Binary/Octal/HexLower/HexUpper. Fractional
precision is 0..=20, significant digits 1..=21, and adaptive bounds must be
ordered. Decimal scale is -324..=324. Formatting retains the exact binary64
value: at fractional precision 20, `0.1` becomes
`0.10000000000000000555`. A percent suffix alone appends `%`; decimal scaling
or `NumericRate::Percent` explicitly supplies the factor.

`multiplier` applies a finite signed factor exactly before decimal scaling and
rounding, without an intermediate f64 product. Rounding modes are NearestEven
(default), NearestAway, NearestTowardZero, TowardZero, AwayFromZero, Floor and
Ceiling. NegativeZero and TrailingZeros are independent; trimming fractional
zeros does not trim integer zeros. Engineering exponents are multiples of three,
including e0.

Pinned d3-format 3.1.0 locales include 59 named IDs and complete custom token and
grouping definitions; the host locale is never inferred. Grouping, accounting
signs, currency and rate suffixes compose explicitly; currency replaces the rate
suffix, not its factor. `NumericField` width counts Unicode scalars, not CSS
pixels. Literal nonempty prefixes and suffixes are not localized as numeric
digits. Specifier grammar is
`[[fill]align][sign][symbol][0][width][,][.precision][~][type]`, with types
f/e/g/r/s/%/p/d/b/o/x/X/n or omitted. Examples include `.3s`, `,.2f`, `.1%`,
`#08X` and Unicode fill. An omitted type uses trimmed General with 12 significant
digits; explicit types default to 6, except integer precision zero. Invalid
combinations fail.

SI formatters support PerValue, WholeSet and Fixed selection with rounding carry
promotion, saturating at quecto and quetta. Decimal compact notation and custom
exact thresholds or divisors are separate choices. KeepThreshold uses unrounded
magnitude; PromoteOnRounding freezes an order-independent whole-set choice; Fixed
requires KeepThreshold. Factors may be finite exact divisors, arbitrary-size
powers of ten or AutomaticDecimal. PerLabel or Shared units and one measured
explanation slot avoid redundant factors; required explanations cannot disappear.

`value_function` replaces labels individually, while `set_function` returns
`NumericLabels` for the complete ordered semantic set and its common
explanation. Lazy built-in helpers preserve adaptive precision, locale and factors
without recursive callback invocation. Returned final text is not rounded or
localized again. Contexts distinguish intrinsic probes from actual sets, raw
identities, owners and domains. Clones share callback identity; independently
constructed callbacks are not Shared-compatible merely because their output text
matches. `builtin()` removes callbacks without resetting other options.

Callbacks run serially once per reached context per terminal render,
independently of optional layout reuse. Candidates may create distinct sets.
Exact ticks and empty owners suppress callbacks; exceptions and cardinality
failures propagate. Frozen `Output` publications never invoke callbacks again.

Consumers include generated numeric axes, Heatmap and Beeswarm color guides,
finite active Heatmap cells, available point-only Coefficient labels, in-window
Waterfall totals, numeric point/line/fill-alpha guides, Matrix per-variable ticks
(`matrix_tick(key)`), secondary and floating axis major and minor ticks,
point-size and line-width guides, and individual axes of multi-component color
keys (`owner=scale_ref.component(i)`). For example,
`point_alpha_label_format(f)` or
`numeric_format(f, target="point_alpha_label")` in Python changes displayed
original values and threshold boundaries. Rust uses
`point_alpha_label_format(f)` or
`numeric_format(&f, NumericTarget::POINT_ALPHA_LABEL)?`. Clear the override
with None, or hide the guide to keep the policy for later use.

Continuous axes support nonlinear `AxisScale` variants (`linear`, `log`,
`symlog`, `asinh`, `logit` and non-portable `function`), visual reversal,
open-interval `AxisInterval` breaks with spine slash indicators, `MinorTicks`,
`Aspect` constraints, infinite reference lines and bands
(`GuideSpec::line`, `x_band`, `y_band` in `data` or `projected` space),
converted and independent `SecondaryAxis` tracks, custom 2D `Coordinates`,
overlay `CoordinateGrid` lines and `FloatingAxis` guides.

For `log` and `symlog` axes choose a finite base greater than 1. To display
powers of two in descending order, use
`.x_scale(AxisScale::log(2.0)?).x_reversed(true)` in Rust or
`.x_scale(AxisScale.log(2.0)).x_reversed(True)` in Python; keep limits and tick
values in ascending order. On a `symlog` axis, the linear part reaches
`linscale / (1 - 1/base)` at `linthresh`.

Adaptive precision is uniform over the complete semantic set, not chosen per
label to fit. Generated axes may try a different full source on text collision;
fixed value labels may repeat. Forest Log10 formats certified mathematical powers,
not rounded physical f64 powers. Shared guides require equal complete policies and
format their merged domain; domain-only range groups (`mode="domain"` /
`RangeShare::Domain`) do not force identical ticks, while `mode="ticks"` /
`RangeShare::Ticks` also shares tick positions and formatting.

See the [numeric walkthrough](#numeric-policies) and
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html).
