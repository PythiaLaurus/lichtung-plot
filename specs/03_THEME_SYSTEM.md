# Theme System

## Complete Appearance And Construction

A Theme is one complete immutable appearance value. It owns visual defaults,
not scientific data/statistics, semantic content, output routing, numeric spelling,
tick generation or guide composition. Those concerns retain their owners in
[rendering](02_RENDERING_CONTRACT.md), [property ownership](04_VISUAL_PROPERTY_OWNERSHIP.md),
[layout](05_LAYOUT_SYSTEM.md), [numbers](06_NUMERIC_PRESENTATION.md) and
[guides](08_GUIDE_SYSTEM.md).

`Theme::new` consumes eight complete components in order: surfaces, typography,
axes, legend, composition, marks, annotations and color_scales. Corresponding
readonly getters borrow those components. `publication()`, `nature()`, `science()`
and `chi()` return complete validated values. Each retains its declaration
preset for reconstruction. `Theme::new` uses Publication as the encoding
baseline and keeps each supplied component's own sources. No public
resolved-theme snapshot or backend style record is exposed.

`Theme::customize()` clones a complete working copy; `ThemeBuilder::new(Theme)`
consumes one. Builder `get_component()` readers borrow working components,
`component(value)` replaces one complete component and `build()` revalidates the
complete result. Theme's read-only `component()` readers retain their names.
`font_stack` fallibly replaces stacks across all nineteen text roles once
during construction; later role/component edits have ordinary latest-edit meaning.
The builder is construction-only and is never stored as a runtime override.

| Component | Complete responsibility | Source |
| --- | --- | --- |
| SurfaceTheme | Canvas root and Plot panel RGBA surfaces | `crates/lichtung-plot/src/theme/resolved.rs` |
| TypographyTheme | Nineteen complete text roles | `crates/lichtung-plot/src/theme/typography.rs` |
| AxisTheme | Ordinary/cell frames, ticks, grid and local gaps | `crates/lichtung-plot/src/theme/axis.rs` |
| LegendTheme | One guide's frame, handles, gradient preferences and local gaps | `crates/lichtung-plot/src/theme/guide.rs` |
| CompositionTheme | Root alignment/padding, prose relationships, Grid/header/strip chrome | `crates/lichtung-plot/src/theme/composition.rs` |
| MarkTheme | Point/fill/line/stroke/cell/extents/neutral/accent roles | `crates/lichtung-plot/src/theme/mark.rs` |
| AnnotationTheme | Significance, cell/value/detail, panel text and shelf geometry; contrast backdrop | `crates/lichtung-plot/src/theme/annotation.rs` |
| ColorScales | Default qualitative, sequential and diverging mappings | `crates/lichtung-plot/src/theme/scale_values.rs` |

SurfaceTheme consumes `canvas_root(value)` and `plot_panel(value)` edits, with
paired `get_canvas_root()` and `get_plot_panel()` readers. Both edits retain
complete surface construction and admit transparent paints.

### Uniform Value Contract

Component and nested group fields are private. Fully typed `new` constructors
produce fully validated values. `TickTheme::new` initializes all directions
outward. `LegendSpacing::new` initializes `section_gap` to 1.5 legend-label em.
`AnnotationTextRoles::new` copies `panel_text` into `panel_tag` once. Each of
these settings can be changed independently. No string-keyed map or partially
valid record is admitted. Values implement Clone/Debug/PartialEq, and Eq where normalized storage
permits it. Complete Theme equality includes the declaration sources described below.
It excludes operation context, fonts discovered at render time and caches.

Each editable field `property` has one consuming `property(value)` edit and its
paired `get_property()` reader, including macro-generated mark and annotation
groups. Read-only and write-only properties keep bare names. Theme's read-only
components are distinct from ThemeBuilder's editable construction components;
there are no retained `with_*` configuration aliases.

Inspection returns a Copy value, a borrowed owned value, `Option<T>` for optional
Copy values or `Option<&T>` for optional owned values. Collections expose borrowed
slices/iterators, not mutable access. Consuming field edits replace only that
field, validate the resulting complete value and return Result. Cross-field
failures reject immediately. ThemeBuilder's
complete component replacements return Self; its font-stack edit and build return
Result. Closed-choice factory values use their documented factories and replace
whole choices, rather than exporting unchecked variants.

Construction performs no font discovery, data-domain resolution or rendering.
It validates all data-independent invariants. Preparation checks used fonts,
capacity, raw keys, final domains, Shared compatibility, fit and representability
after owner selection. No delayed error strings or sentinel defaults are stored.

### Units And Exact Local Relationships

Font sizes are positive finite f64 CSS pixels, including fractional sizes;
radii and tick lengths are positive integral CSS pixels. Present
stroke widths are finite positive f32 CSS pixels; zero is not absence. Optional
frames/outlines/grid/ticks use structural None. Alpha is a finite binary64 coefficient in the inclusive range [0, 1].
Normalize signed zero in nonnegative floating quantities/domains/offsets; reject
nonfinite inputs.

`RelativeSpacing::new(f64)` requires finite nonnegative input and retains its exact
binary64 rational. `ratio(u32,u32)` requires positive denominator, permits zero
numerator and retains the reduced mathematical ratio; zero is 0/1. Both use one
representation. `as_f64()` is nearest-even inspection, not a spatial or identity
operand. Ratios may exceed one unless a specific field narrows its range.

Resolve a relationship by exact rational multiplication with its declared local
metric. S operands (positions/preferences) round nearest-even once; H operands
(hard occupancy/reserves) round upward once. Complete hard sums round after exact
aggregation, not by adding individually rounded gaps. Lower/upper ink edges round
outward. All arithmetic and spatial conversions are checked. No root-size scale,
epsilon rescue or imposed new public minimum may hide nonzero geometry collapse.
`crates/lichtung-plot/src/theme/spacing.rs` owns this representation and resolution.

Built-in local relationships preserve exact represented source lengths divided
exactly by their original local metrics, not a rounded binary64 division or a
nearby decimal ratio. For example exact ratio 6/14 against 14px yields 6144 quanta;
`new(6.0/14.0)` is a different represented value. This rule is independent of named
nonspatial scientific fractions below, whose prescribed binary64 arithmetic is
retained before canonicalizing the resulting geometry.

## Ownership And Resolution

Each Plot and Canvas owns independent optional complete `theme` and
`default_theme` values, shared immutably. Explicit local theme wins; otherwise
a real parent's effective theme wins (including Publication); otherwise the
local default wins; otherwise Publication. A derived row facet can
own one complete explicit theme, but has no separate construction default.
`Plot::theme_in(target, theme)` resolves all requested original cells before
setting their slots. A repeated path is one destination. `get_theme_in(&path)`
reads that explicit value; `theme_in(target, None)` removes it. The effective
Plot theme then applies again, including any current Canvas inheritance.
An independent `Faceted` child is a real Plot with both slots.
`theme(None)` clears only the explicit slot, and `default_theme(None)` clears
only the local default. The paired getters inspect the stored slots, not an
inherited effective value.

Rust `Theme::with_context` supplies a private thread-local construction default
for the synchronous closure. Nesting and unwinding restore the previous value,
and no TLS borrow is held during the closure. Returning a Future ends the
scope when the closure returns. Polling that Future later uses the
construction scope in effect at the point of execution. Python `Theme.context(theme)`
uses ContextVar and a standard context manager, with task/context propagation
following Python's own rules. Every new owner captures its default before data
binding; copy, erasure, source restoration and Canvas insertion preserve both
slots. Only construction consults the scope. Rendering and frozen publication
never read a current environment or install a process-global theme.

Canvas surfaces, root prose, shared headers, row titles, independent axes,
TextPanel and Shared-guide chrome use Canvas. Plot marks, axes, annotations, panel surfaces and prose use
the selected Plot appearance. An embedded panel never repaints the Canvas root.
Resolve once before validation/measurement and retain the same complete value
through scientific preparation, fonts, collision checks and frozen operands.

Exact styles and Plot scales apply only to their owned properties. Root heading
instructions resolve separately as specified in property ownership. Shared
`TextAlignment::{Start, Center, End}` is owned by the private text module and used
by Plot/Canvas heading instructions and CompositionTheme. Composition alignment
controls block placement and each line across the physical post-inset
content span, not the data-panel span or bidi-logical edges. Canvas-owned root
title/subtitle/caption stay relative to that content span. An ordinary single
Plot or embedded Canvas child Plot whose title/subtitle resolves to Center
references its actual scientific plot area horizontally while remaining complete
inside its post-inset span; non-centered Start/End and explicit anchors or offsets
retain content-span placement. Captions stay relative to the content span.
All built-ins use Center title, None subtitle (follow the effective title) and
independent Start caption. Root text defaults to horizontal; an explicit
TextLayout orientation replaces that default independently of Theme appearance.

## Colors, Paints And Typography

`OpaqueColor` is Copy/Eq RGB bytes; `Color` retains the same exact RGB channels
and a validated f64 opacity coefficient, also Copy/Eq. `rgb` is infallible and
opaque (alpha 1). `rgba(r,g,b,alpha)` and `alpha(alpha)` validate finite [0, 1]
coefficients and return Result. `get_alpha()` returns the retained coefficient.
Complete Paint materials retain native gradient stops, hatch patterns and tiles;
mapping `with_alpha` applies a role transparency coefficient without flattening
spatial stop or texture transparency, while an independent alpha instruction
replaces the target role coefficient after material resolution.
Read-only RGB queries remain `red()`, `green()` and `blue()`. Strict hex accepts
exactly ASCII `#RRGGBB` for OpaqueColor and `#RRGGBB`/`#RRGGBBAA` for Color, with
case-insensitive hex digits, no trimming,
shorthand, CSS expression or floating channel. Hex AA decodes to AA/255; OpaqueColor-to-Color sets 1.0;
there is no conversion silently dropping Color alpha into a data scale.

Mapped palettes/maps/gradients use OpaqueColor. Role or exact paints supply one
alpha, with replacement precedence in property ownership. Surfaces may be
transparent; no hardcoded white root is inserted. SVG and PNG preserve surface
alpha and composed document order.

### Typed Font Preferences

`FontFamily::named` retains one nonempty already-trimmed control-free literal
identity, including punctuation, interior spaces and Unicode bytes. A CSS-looking
name remains one quoted literal, never an expression or implicit generic.
`FontFamily::generic` accepts only Serif/SansSerif/Monospace.
`FontStack::new` requires nonempty ordered entries and retains duplicates. No raw
CSS input parser or global default-font sentinel is public.

`FontFamily::parse_selection` and `selection` convert one copyable selection
to and from the typed preference. Unquoted serif, sans-serif and monospace
are ASCII case-insensitive generics. A double-quoted selection is one literal
family, with reversible escaped quotes and backslashes. A comma is not a list
separator. Python text styles take `family=str | list[str]`; inspection returns
a fresh list preserving the original selections. `Theme.with_font_family`
replaces preferences in all nineteen roles in one immutable value.

Every built-in role uses the typed order Noto Sans, Noto Sans CJK SC, DejaVu Sans,
Liberation Sans, Arial, generic SansSerif. Callers obtain a built-in stack through
its complete text role. Matching/candidate order, same-byte retention, used-role
census, base-plus-mark preference and installed-host freshness are governed by
the layout font contract, not Theme construction. Unused roles do not require
font availability.

`TextTheme` owns stack, Color, positive finite f64 CSS font_size, closed
Normal/Semibold/Bold weight and finite positive f64 line_height. Leading is an
exact represented multiplier of the unrounded CSS font size, with one upward hard occupancy
rounding. It is not an absolute length or spacing setter. Every text role is
complete and independently editable.

Fractional sizes remain binary64 values through selected appearance, glyph scaling,
font-relative spacing and SVG/outline storage. Design-unit metrics use exact signed
rationals with wide-integer support for extreme dyadic denominators; final coordinate
rounding, not an intermediate integer font size, determines spatial representability.
SignificanceMarkStyle uses the same f64 size while retaining its independent pixel gap.

TextTheme implements complete Eq over its validated fields: positive finite size/leading
admits reflexive equality without NaN or signed-zero ambiguity. TextPanel's authored
Text may supply one complete exact TextTheme independently for title and body.
This local appearance replaces its selected Canvas role before the font census;
omission uses that complete role. Measurement, 66ch preferences and frozen plans
retain the selected stack, paint, size, weight, leading and exact provenance.
PlotTextAnnotation applies the same complete local appearance precedence over
the Plot's panel-text role; padding resolves against its selected font size.
Plot/Canvas title, subtitle and caption likewise resolve local exact appearance
over their complete root-text roles. Root title/subtitle gaps use the maximum of
the selected title/subtitle sizes, and caption clearance uses selected caption
size. Root padding remains tied to the root composition-body role.
X/y axis titles resolve independently over axis_title; their selected sizes own
the corresponding title clearances. Continuous guide titles resolve local Text
appearance over the consuming guide-title role, including Shared Canvas ownership.
Each measured section resolves title_gap against that title's selected size;
Frame, key and label spacing use the maximum actual selected guide-label size;
automatic entries and continuous numbers retain their guide-label role size.
Canvas headers and row titles independently replace composition_header with a
complete local Text style. Each named header padding uses that selected size;
shared band extents take the maximum complete text-plus-padding requirement.
The minimum for declared empty Canvas tracks still uses the owner's Theme metric.
Heatmap null-row Text may replace the selected missing-fill contrast appearance;
its chosen size supplies both null-row padding products. Ordinary value labels
continue to use their own final-cell contrast selection.

TypographyTheme and each nested text-role group use consuming `property(value)`
edits and paired borrowed `get_property()` readers. For example,
`theme.typography().get_root().get_title()` borrows the complete root title role;
editing that role and replacing its containing groups retains ordinary latest-edit
precedence without changing other text roles.

`TextTheme`'s consuming edits use `stack(value)`, `color(value)`, `font_size(value)`,
`weight(value)` and `line_height(value)`. Paired readers are `get_stack()`,
`get_color()`, `get_font_size()`, `get_weight()` and `get_line_height()`, preserving
the borrowed font stack and copy results. Each edit reconstructs and validates
the complete role, including retained size and leading constraints.

| Typography group | Retained complete roles |
| --- | --- |
| RootTextRoles | title, subtitle, caption |
| AxisTextRoles | axis_title, tick_label |
| GuideTextRoles | legend_title, legend_label |
| CompositionTextRoles | facet_header, composition_header, text_panel_title, body |
| AnnotationTextRoles | significance_label, estimate_detail, waterfall_total, point_layer_label, panel_text, panel_tag, contrast |
| ContrastTextRoles | light, dark |

Contrast light/dark colors must be opaque; their stacks, sizes, weights and
leading may differ. Select the complete role before fonts and measurement.

### Built-In Typography

Let F be the preset foreground and T/S/C/A its title/subtitle/caption/axis-title
sizes in CSS pixels. The preset names describe appearance. They never select a
manuscript width, change the spelling of a panel identifier or certify a file.
All panel identifiers are bold. CHI also uses bold root and legend titles.
Other built-in weights are Normal. Root leading is the exact binary64 evaluation
`(f64::from(size)+6.0)/f64::from(size)`; all other roles use represented 1.2.

| Preset | F RGB | T | S | C | A | Ticks | Legend title/label | Panel tag | Axis/bracket widths |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- | ---: | --- |
| Publication | 0,0,0 | 20 | 15 | 15 | 17 | 16 | 14/13 | 18 | 0.8/1 |
| Nature | 40,40,40 | 13 | 12 | 11 | 13 | 12 | 12/11 | 15.25 | 0.8/0.8 |
| Science | 0,0,0 | 16 | 14 | 13 | 14 | 14 | 14/13 | 20 | 1/1 |
| CHI | 32,38,46 | 20 | 16 | 14 | 17 | 16 | 16/14 | 20 | 1/1 |

Title, axis, composition and annotation text uses F. Subtitle and caption
use RGB 80,80,80; legend titles and entries use RGB 60,60,60 and 40,40,40.
Contrast roles use white and black. All are opaque. Facet headers match S,
composition headers and text panel titles match T, body matches A, significance
labels match tick labels. Estimate details, waterfall totals and panel notes
match C except Publication (14). Point labels and contrast text match C
except Publication (10 and 11 respectively).

The initial qualitative colors and mark accents agree within each preset.
Publication keeps the eight Okabe–Ito colors in their existing order.
Nature uses `285682 C24F12 008575 872D49 151515`, Science uses
`C14300 184399 008067 8C68BF 171717`, and CHI uses
`003674 B24300 007760 8F58AC 111111` (sRGB hex). These are library choices.
Labels, shapes or patterns are still needed where color alone is ambiguous.

Publication title leading 1.3 has bits `0x3ff4cccccccccccd`; its exact product with
20px rounds hard occupancy to 26625 quanta, not rational 26px/26624. Preserve raw
leading and actual selected glyph occupancy rather than printed decimal estimates.

### Reading contexts

`Theme::for_reading(ReadingContext)` (Python `theme.for_reading(name)`) creates
a complete immutable theme. It assigns absolute sizes before measurement,
leaving the canvas size, data encodings, fonts, weights, patterns, colors and
visibility unchanged. Repeated selection never compounds sizes. Further
per-role edits take precedence. Font-relative layout lengths follow their
resized owner; fixed lengths remain fixed. The recipe records the reading
context as a construction input. It replaces previous radius and pen edits
at the roles it sizes, preserving the other fields and their sources.

| Context | Heading | Axis title | Ticks | Legend entry | Panel tag | Pen | Scatter radius | Tick length |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| paper | 9.25 | 9 | 8.5 | 7.5 | 32/3 | 0.75 | 2 | 3 |
| screen | 20 | 17 | 16 | 14 | 20 | 1 | 3 | 5 |
| presentation | 32 | 26 | 24 | 22 | 30 | 1.6 | 5 | 8 |
| poster | 48 | 40 | 36 | 32 | 46 | 2.4 | 8 | 12 |

Sizes are CSS pixels at layout time. Reading presets apply to all text
roles, axes and major mark dimensions (including data lines, points, fill
outlines, references, summaries, bracket strokes and highlights). Explicit
layer overrides and physical output dimensions remain independent.

### Automatic and authored fields

Preset mark accents, the three color scales, point appearances and radii,
data lines, fills and bands, neutral paints, mark strokes, cell fills and
outlines retain their source per editable leaf. A preset field can be
selected automatically. Supplying a scalar, color, palette, gradient,
shape, pattern or optional presence explicitly fixes that field, even
when the value equals the preset. Explicit absence fixes the component
off. A supplied outline fixes its presence; its own color and width
retain their independent sources. Mapped outlines retain width and alpha
separately. A complete child component carries its sources across roles
and presets. For example, using the line band as the regression band
retains the line band's 46/255 coefficient and its automatic status.

A consuming setter changes just its field. On components with sourced
leaves, Rust `copy_with` takes the constructor fields in order, each
wrapped in `Option`: `None` keeps the original and `Some(None)` disables
an optional field. `DataOutlineTheme::copy_with_mapped` edits width and
alpha together on a mapped outline. Python `copy_with` keeps omitted
keywords and uses `None` to disable an optional field. The native value
validates the combined edit. Reading a getter leaves the declaration intact.
These sources do not change the rendering defaults listed below.

## Compound Paint And Mark Components

Compound values are typed appearance, not writable backend records.
`style::LinePattern` is the shared named line pattern for themes, reference
lines and interaction styles. Solid/ShortDash/MediumDash/Dashed use
solid/`3 2`/`4 3`/`5 3`, respectively; Python uses
`"solid"`, `"short_dash"`, `"medium_dash"`, and `"dashed"`.

`style::PointShape` is the shared built-in and custom marker representation.
Built-in variants cover three orthogonal topological families:
- Filled closed shapes: `Circle`, `Square`, `Diamond`, `TriangleUp`, and
  `TriangleDown` (`"circle"`, `"square"`, `"diamond"`, `"triangle_up"`,
  `"triangle_down"`).
- Open stroke shapes: `Plus` (vertical + horizontal arms), `Cross`
  (45°/135° diagonals), and `Asterisk` (6-spoke 90°/30°/150°) (`"plus"`,
  `"cross"`, `"asterisk"`).
- Hollow closed shapes: `HollowCircle`, `HollowSquare`, `HollowTriangleUp`,
  and `HollowDiamond` (`"hollow_circle"`, `"hollow_square"`,
  `"hollow_triangle_up"`, `"hollow_diamond"`).
`Path(Path2D)` remains the custom vector alternative. Built-in shapes use
equal-optical-weight outer extents relative to nominal radius `r`, aligned
between filled and hollow twins: `Circle`/`HollowCircle` use outer radius
`1.00 * r`, `Square`/`HollowSquare` use outer half-side `0.90 * r`,
`Diamond`/`HollowDiamond` use outer axial half-extent `1.20 * r`, and
`TriangleUp`/`TriangleDown`/`HollowTriangleUp` use outer circumradius
`1.35 * r` (height `2.025 * r` matching circle diameter `2.0 * r`), oriented
upward or downward for the two triangles.
Open stroke and hollow built-in shapes render with `fill="none"`, stroke in the
marker's category color at width `max(1.5, 0.30 * r)` CSS px (`0` when `r = 0`),
and omit the backdrop-colored `PointOutline` halo. Open strokes use arm
half-length `r` with round line caps; hollow contours inset their stroke
centerlines from those exact outer extents (`Circle`: `(r - 0.5w).max(0.5r)`,
`Square`: `(0.90r - 0.5w).max(0.5r)`, `Diamond`: `(1.20r - w/sqrt(2)).max(0.5r)`,
`TriangleUp`: `(1.35r - w).max(0.55r)`) so outer footprints match their filled
twins while keeping visibly hollow interiors even at `r = 3–4` CSS px. Built-in markers share center-indexed
canonical geometry (`16 B/pt`) through plots, legends, picking, ink bounds,
frozen output and export; custom paths retain their existing normalization.
Automatic categorical scatter auxiliary shape assignment cycles 11
topology-interleaved shapes (`Circle`, `Plus`, `Square`, `Cross`, `TriangleUp`,
`HollowCircle`, `Diamond`, `Asterisk`, `HollowSquare`, `HollowTriangleUp`,
`HollowDiamond`) before repeating at slot `11`, and publication
`color_separation` exempts pairs only when their assigned auxiliary shape
indices differ (`slot_a % cue_count != slot_b % cue_count`).

| Value | Retained fields / construction |
| --- | --- |
| StrokeTheme | Color, positive width, LinePattern |
| SolidStrokeTheme / OutlineTheme | Color, positive width |
| PointOutlineTheme | Color, strictly positive RelativeSpacing width_ratio against final point radius |
| DataOutlineTheme | `fixed(OutlineTheme)` or `mapped(positive width, alpha)`; private choice |
| DataFillTheme | fill_alpha, optional DataOutlineTheme |
| FixedFillTheme | Color, optional OutlineTheme |
| PointTheme | fill_alpha, PointShape, optional PointOutlineTheme |
| SizedPointTheme | complete PointTheme appearance, positive radius |
| SupplementalPointTheme | positive radius, fill_alpha; plain Circle/no outline |
| DataLineTheme | positive width, alpha, LinePattern |

DataLineTheme consuming edits are `width(value)`, `alpha(value)` and
`pattern(value)`, with paired `get_width()`, `get_alpha()` and `get_pattern()`
readers. Every edit reconstructs and validates the complete width/alpha/pattern
value, including retained sibling constraints.

StrokeTheme, SolidStrokeTheme, OutlineTheme, PointOutlineTheme, DataFillTheme,
FixedFillTheme and PointTheme follow the same property naming: consuming
`property(value)` edits pair with `get_property()` readers. Borrowed optional
outlines remain optional references. DataOutlineTheme's closed-choice factories
and read-only `fixed_stroke()`, `mapped_width()` and `mapped_alpha()` keep their
names and structural choice semantics.

Mapped outlines receive mapped RGB and their own alpha; fixed outlines retain
complete Color. Point-outline ratios resolve against the final selected point
radius, with outward hard ink independent of nearest-even width/center operands.

| MarkTheme group | Complete nested fields |
| --- | --- |
| accents | Independent nonempty AccentPalette |
| points: PointRoles | primary, raw_overlay, mandatory_strip, radii, supplemental |
| points.radii: PointRadii | scatter, path, trajectory, regression, qq, marginal, matrix, interval_estimate, dumbbell, interaction, beeswarm, box_flier |
| fills: FillRoles | bodies, bands, densities |
| fills.bodies: BodyFillRoles | bar_body, box_body, violin_body, inner_summary, histogram_bin, waterfall_bar |
| fills.bands: BandFillRoles | line_band, regression_band |
| fills.densities: DensityFillRoles | density_area, marginal_density, matrix_density |
| data_lines: DataLineRoles | series_line, path_line, density_line, interaction_interval, interaction_connector |
| neutral_paints: NeutralPaintRoles | Independent opaque path and box_flier RGB, with no second alpha |
| strokes: StrokeRoles | references, connectors, summaries, curves |
| strokes.references: ReferenceStrokeRoles | bar_zero, waterfall_reference, beeswarm_reference, point_interval_reference, estimate_reference, qq_reference |
| strokes.connectors: ConnectorStrokeRoles | waterfall_connector, dumbbell_connector |
| strokes.summaries: SummaryStrokeRoles | uncertainty, summary, estimate_interval, median |
| strokes.curves: CurveStrokeRoles | histogram_curve, histogram_rug, regression_fit |
| cells: CellMarkRoles | fill_alpha, optional cell_outline, missing_fill, optional missing_row_outline, optional missing_key_outline, missing_cross, missing_cross_inset |
| extents: MarkExtentTheme | categories, waterfall_body_category_breadth, point_interval_cap_half_height, sampled_rug_height, marginal_density_fraction, matrix_density_fraction |
| extents.categories: CategoryMarkGeometry | vertical/horizontal body_breadth, vertical/horizontal group_span, uncertainty_cap_ratio |

All radii/cap half-height are positive integral CSS pixels. Category breadths/group
spans, Waterfall breadth and density fractions are in (0,1]; cap ratio in (0,1/2];
sampled rug height is nonnegative; missing-cross inset is in [0,1/2).
Containment/representability of actual strokes, caps, spans and connectors remains
a preflight requirement, not a construction-time invented panel floor.

Category/rug scientific fractions retain named binary64 operation order using
nearest-even inspection of the normalized relationship, then canonicalize resulting
positions. Defaults are vertical/horizontal breadth 0.6/0.55, group span 0.76/0.74,
cap ratio 0.2, sampled rug 0.035 of prepared maximum, local marginal/matrix density
fractions 0.90/0.85 and missing-cross inset 0.16. Waterfall independently uses 0.6;
derive `free=1-b`, `low=free/2`, `high=1-low`, edge room=low, connector room=free,
without FMA or replacing b by high-low. Positive ink with zero available room
misses; zero ink does not evaluate 0/0. All consuming edges/intrinsics/connectors
use that same prepared breadth.

All presets use `Circle` and `alpha = 0.8` for ordinary primary points.
Publication, Nature and CHI include an inherited outline with a width of
`0.2` times the final radius. Science omits the primary outline. When a
point role's outline is inherited (presence, paint, and width ratio all
automatic), its rendered color adapts to the known opaque mounted backdrop
(panel surface for marks; canvas or panel surface plus any legend frame for
legend point glyphs), falling back to white only when the backdrop is
transparent or unknown. Any authored `PointOutlineTheme` (even when set to
white) retains the author's exact color. Numeric RGB lookups follow the
separate [color mapping policy](04_VISUAL_PROPERTY_OWNERSHIP.md#paint-and-geometry).
Nature, Science and CHI apply the reading-size rules with (pen, scatter
radius, tick length) of (0.8, 3, 4), (1, 6, 4) and (1, 3, 5) respectively.
For Publication, independent raw/mandatory-strip roles start at radius 2
with translucent fill (`alpha = 0.65`), `Circle` shape and the same
adaptive inherited outline. Reading presets size matrix points, box fliers,
raw observations and mandatory strips one CSS pixel below the scatter
radius, with a minimum radius of 2 CSS px. The inherited outline at this
minimum is 0.30 pt.
Supplemental points use radius 4 and alpha 0.8. Discrete point keys use
the corresponding role alpha unless exact or independent paint applies.
Radii in the table's order are
3,3,4,3,3,3,2,4,4,4,3,2. Body alpha is 1 for bars/boxes/Waterfall, 178/255 for violins,
209/255 for Histogram; band coefficients are 46/255 and 64/255 and density areas
56/255, 115/255 and 102/255 in their listed order.
Ordinary, grouped and stacked bars in both orientations, histogram bins,
waterfall bars and their automatic swatches use no authored outline unless
selected. When categorical bar, horizontal-bar, stacked-bar or
stacked-horizontal-bar plots activate automatic auxiliary hatching, slots
cycle 6 low-frequency anti-Moiré area patterns (`Solid`, `DiagonalUp`
`45°/8px/1.2px`, `DiagonalDown` `135°/8px/1.2px`, `Horizontal`
`0°/7px/1.2px`, `Vertical` `90°/7px/1.2px`, and `WideDiagonal`
`45°/9px/2.0px`) with an
adaptive same-hue hatch line color stepped in OKLab (lighter when `L <= 0.52`,
darker when `L > 0.52`) until luminance contrast against the base bar RGB
clears `>= 3.0:1`, rendered natively through `Paint::Hatch` across SVG, PDF,
PGF, PostScript, PNG, picking and discrete legend swatches. When automatic
bar hatching is active or a stacked bar encodes two or more categories and
`bar_body` outline remains inherited `None`, bars automatically receive a
`0.8 px` inward separator border (`stroke_inside = true`) matching the known
panel backdrop (white fallback if transparent/unknown), while discrete legend
swatches adapt their inset border to the known legend backdrop so mixed
light/dark panels sharing a Canvas or Facet legend merge losslessly.
Each body role retains its own override. Connectors, reference lines, curves,
rug marks and uncertainty marks retain their independent strokes.
Inner summary is opaque white. Present neutral/fixed strokes and cell/missing
paints are constructed explicitly in `crates/lichtung-plot/src/theme/resolved.rs`, not inferred late
from another equal-valued component. Point/fill/stroke data-alpha attachments and
their actual component census are specified in property ownership.

All built-in presets construct `strokes.references.estimate_reference` with
opaque neutral RGB 128,128,128, width 1 CSS px and MediumDash; reading-context
sizing then applies its pen to the width without changing color or pattern.
Publication, Science and CHI expose width 1 CSS px, Nature exposes 0.8 CSS px,
and `for_reading` sets 0.75/1/1.6/2.4 CSS px for Paper/Screen/Presentation/Poster
across presets. RGB 128,128,128 is neutral for grayscale observation and has
3.95:1 contrast on opaque white. This role supplies Coefficient/Forest reference
lines and omitted scientific guide-line paint. The other reference roles retain
their preset-foreground paints and independent widths/patterns: `bar_zero`,
`beeswarm_reference` and `point_interval_reference` are Solid,
`waterfall_reference` is MediumDash, and `qq_reference` is Solid. Explicit role
edits and exact element edits replace only their owned fields.
Built-in heatmap value cells and annotated merged missing rows have no normal
outline. Their independent highlight outline, missing-cell cross and missing-key
outline remain present. A heatmap highlight outline is a complete inward stroke:
its configured width runs from the unchanged cell data boundary into the cell,
clamping to the complete cell when it reaches half the shorter side. Ordinary cell
and merged-row outlines remain centered, and highlight ink adds no outward cell
extent.

## Axis, Guide And Composition Components

FrameSides, FrameTheme, TickTheme, AxisSpacing and AxisTheme use consuming
`property(value)` edits paired with `get_property()` readers. LegendSpacing,
GradientLengths, LegendFrameTheme and LegendTheme follow the same rule, including
`LegendTheme::shared_gap(value)` and `get_shared_gap()`. CompositionTheme and its
root/header/facet/text-panel spacing groups also use paired property names.
Inspection retains optional borrowed chrome, borrowed exact relationships and
copy alignment/length/side values. Renaming changes neither complete validation
nor which selected local text metric resolves a relationship.

FrameSides requires a nonempty subset of top/right/bottom/left. No frame is None.
FrameTheme owns those sides and StrokeTheme; TickTheme owns stroke, positive
length, and four independent axis/kind directions (`TickDirection`: `Outward`
default, `Inward`, or `Both`): `x_major_direction`, `x_minor_direction`,
`y_major_direction`, and `y_minor_direction`. On standard primary and secondary
X/Y axes (including top/bottom horizontal and left/right vertical axes and axis
panels), ticks share the configured stroke and length. Minor ticks use 60%
of the major length, with a minimum of 2 CSS px. Removing ticks leaves
secondary spines and requested labels in place. Secondary labels clear the
outward tick ink, and titles clear the measured label row using the axis
spacing for that orientation. `Outward` extends away from the data area toward the labels, `Inward`
extends into the data area, and `Both` splits the total tick length evenly
across the spine centerline. Reserved outward space accounts only for the
actual outward protrusion of present ticks on that axis (zero extra tick space
for `Inward`, half length for `Both`), while major and minor tick labels remain
outside the axis and ticks are drawn outside data clipping. Floating axes retain
their independent normal-side (`tick_side`) API. AxisTheme owns independent
optional frame, cell_frame, ticks, grid and complete AxisSpacing. All cell frames show bottom/left sides. Publication uses
a four-side ordinary frame with length 5 ticks and a 0.5 px MediumDash grid
(RGB 218,224,229). Other ordinary frames show bottom/left sides. Nature and
Science omit the grid; CHI uses a 0.6 px solid grid (RGB 206,214,222).
Custom cell sides are not masked by Matrix. Labels/exact ticks/titles remain
semantic content even when chrome is absent. Plot-attached `GridLines`
components use the target Plot's resolved `AxisTheme.grid` stroke and draw
nothing when `grid` is `None`.

Let E(role) be its positive font-size em. Each spacing below uses S/H unless
specified otherwise; stroke/ink occupancy is added separately.

| AxisSpacing field | Local metric | Built-in exact relationship |
| --- | --- | --- |
| x_tick_label_gap / y_tick_label_gap | tick_label em | 8/16; 6/16 |
| x_title_tick_label_gap / x_title_without_tick_labels_gap | axis_title em | 8/A; 16/A |
| y_title_tick_label_gap / y_title_edge_padding | axis_title em | 16/A; 12/A |

Empty exact labels retain positions with no text gap/ink. Absent ticks contribute
no length/stroke, not absent requested label content.

LegendTheme owns LegendSpacing, GradientLengths and optional LegendFrameTheme.
The frame owns fill Color, optional OutlineTheme and nonnegative relative radius.
Gradient minimum/preferred, any explicit thickness and key_width are positive;
preferred>=minimum. The default thickness is one legend-label em, independent of
key_width. A local heatmap fraction is in (0,1] (default 1); absence selects
compact length. Colorbar tick direction defaults to outward; absence removes
the strokes independently of numeric labels.
Other gaps/padding/radius are nonnegative. LegendTheme `shared_gap` access/edit
delegates to spacing.shared_gap; it is the sole Shared-gap owner, valid with any
Canvas legend policy. No Canvas override or policy compatibility check exists.

Let P(p,m) denote exact represented binary64 p divided exactly by integer m.

| LegendSpacing field | Metric | Built-in ratio |
| --- | --- | --- |
| padding | four edges, legend_label em or px | each P(8.8,11) |
| key_label_gap / outside_gap | legend_label em | 2/5; P(8.8,11) |
| key_width | legend_label em | 1 |
| shared_gap | Canvas legend_label em | P(17.6,11) |
| entry_gap.row / entry_gap.column | independent em or px | P(3.3,11); 8/5 |
| inside_inset | local data rectangle; em, px or short_side | each short_side(0.04) |
| outside_inset | assigned external guide track; em or px | zero each |
| title_gap | legend_title em | P(7.8,12) |
| section_gap | legend_label em | 3/2 |
| glyph_edge_padding | legend_label em | represented 0.2 |
| GradientLengths minimum / preferred | legend_label em | 40/11 hard; 160/11 preference |
| LegendFrameTheme radius | legend_label em | explicit when a frame exists |

The four built-in LegendThemes have no container frame or fill. Their measured
padding and key/label relationships remain active for local and shared guides.
Explicit LegendFrameTheme values retain complete independent fill and outline.
Each horizontal edge uses its authored padding; each vertical edge adds the
independent glyph_edge_padding once, never per section. Outside insets reserve
space in the actual guide track and position the frame within it; they are not
frame padding or the gap from the data area. They admit em and px because the
track's size depends on the guide itself. Only inside placement may resolve a
short-side fraction against the already assigned data rectangle. Manual and
automatic inside placements share the same region. Exact represented 8.8 plus represented 0.2
times 11 has placement 11264 and hard 11265 quanta. Do not round its composite via
binary64 first. Section gap is the independent section_gap under legend_label
metrics; title_gap remains the section title-to-body gap. Discrete line handles
span twice key_width (2em with the built-in ratio); points, fills, swatches,
and native image/build key boxes use key_width itself.
Actual key glyph ink can exceed key_width and remains a hard requirement.

Continuous-guide maximum is derived from assigned capacity minus actual title,
gaps, missing block and endpoint overhangs, never a Theme cap. Given complete
hard requirement R, preferred P and finite maximum M, miss when M<R; otherwise
normal chooses `max(R,min(P,M))`, compact R. Unbounded natural height uses
`max(P,R)` as preference. Missing presence, exact swatch/label ink and one row gap
come from the descriptor; no family-local fixed title/gradient/missing reserve
reconstructs the accepted common plan. Along-scale label clearance and the gap
between a continuous scale and its labels, missing key or explanation use
entry_gap.row in both orientations. Only discrete column flow uses
entry_gap.column.

CompositionTheme owns concrete root_title_alignment, optional
root_subtitle_alignment, concrete root_caption_alignment, RootTitleSpacing,
Insets root_padding, panel_edge_clearance, TextPanelSpacing, independent facet_gap,
canvas_grid_gap, matrix_gap and marginal_gap,
HeaderSpacing and FacetStripSpacing. All relationships are nonnegative.

| Field | Local metric / cardinality | Built-in exact ratio |
| --- | --- | --- |
| root_title_block.title_subtitle_gap | max(title,subtitle) em; adjacent present roles | 0 |
| root_title_block.title_block_to_content_clearance | max(title,subtitle) em, even when one content is absent | 14/max(T,S) |
| root_title_block.caption_to_content_clearance | caption em; caption presence | 12/C |
| root_padding.left/right/bottom/top | owner body em, once per named edge | 16/A;16/A;8/A;12/A |
| panel_edge_clearance | Plot tick_label em, each actual outward edge after maximum axis requirements | 4/16 each |
| text_panel.padding | body em, four named content edges | 16/A each |
| text_panel.gap | max(text_panel_title,body) em | 12/max(T,A) |
| facet_gap | Plot facet_header em | 12/S |
| canvas_grid_gap | owner body em, independent row and column tracks | 12/A each |
| matrix_gap | owner body em, independent row and column tracks | 12/A each |
| marginal_gap | owner body em, independent row and column strips | 12/A each |
| headers.column_header_padding | composition_header em, four edges of actual band content | top/bottom 8/T, left/right 0 |
| headers.row_header_padding | composition_header em, four edges of actual band content | left/right 10/T, top/bottom 0 |
| headers.row_title_padding | composition_header em, four edges of actual row-title content | left/right 8/T, top/bottom 4/T |
| facet_strip.padding | facet_header em, four content edges, independent of content clearance | left/right 8/S, top/bottom 0 |
| facet_strip.content_clearance | facet_header em, actual text occupancy separately | 8/S |

Root padding applies to standalone/facet/Canvas roots and embedded Plot prose
under their own Theme. For the bare Drawing exception see
[Root Sizing And Preferences](05_LAYOUT_SYSTEM.md#root-sizing-and-preferences).
Embedded prose insets its horizontal text span; the scientific body retains the
full cell horizontal span. Present prose constrains vertical body space;
without prose its local span remains the whole cell.

Insets owns the four physical edges, and GridGap owns the row and column gap
separately. Each Length retains an exact coefficient and its em, CSS-pixel,
or local short-side unit. Root padding and grid gaps admit em and px only:
natural root size cannot be the reference for its own padding. Python scalar
theme shorthands expand to equal em lengths; readers retain the typed values.

Declared Canvas empty/trailing tracks have hard minimum1 quantum and preference
one **composition_header font-size em**, even without headers. Declared facet
tracks use the owning Plot's **facet_header font-size em**. Body, TextPanel title,
leading, glyph size and root dimensions are not substitutes. Occupied/spanning
requirements may raise minima/preferences. Both natural summaries and constrained
allocation retain that metric, topology and exact dependency identity. Grid gaps
still use body em independently. No universal root/panel floor is implied.

## Annotation Components

AnnotationTheme owns SignificanceGeometry, CellAnnotationGeometry,
EstimateAnnotationGeometry, point_label_gap, panel_text_padding,
ValueShelfSpacing waterfall_shelf, TextFrameTheme text_frame, Stroke label_leader and opaque
planning_backdrop. Text belongs to the complete typography roles;
content/presence/targets remain policies.

| Field | Metric / cardinality | Built-in relationship |
| --- | --- | --- |
| significance.bracket_stroke | SolidStrokeTheme, positive width | F/preset bracket width |
| significance.label_gap/tick_height/data_gap/level_step/panel_padding/attached_extra_clearance | effective significance-label em | 8/16;7/16;6/16;26/16;2/16;2/16 |
| cells.highlight_outline | Independent positive OutlineTheme, inward stroke | F/2.5 |
| cells.value_padding | selected contrast em, four content edges | left/right 3/11, top/bottom 5/22 |
| cells.null_row_padding | selected contrast em, four content edges | left/right 6/11, top/bottom 2/11 |
| estimates.panel_inset / guide_clearance / numeric_label_gap | estimate_detail em; inset left/right only, numeric gap center-relative | 6/14 per horizontal edge;6/14;7/14 |
| point_label_gap | point_layer_label em; nominal radius-relative offset | 2/10 |
| panel_text_padding | panel_text em, per edge | 8/14 |
| label_leader | independent Stroke, only for inherited repelled leaders | solid annotation foreground, 0.75 CSS px |
| text_frame.padding | four edges in the selected block em or CSS pixels | 1/4 em each |
| text_frame.fill / stroke | optional Paint and Stroke | white paper; solid annotation foreground at half the preset axis width |
| waterfall_shelf.padding/gap/row_gap | waterfall_total em; padding per edge | 4/14 each |
| planning_backdrop | OpaqueColor, calculation only | white |

Complete hard significance geometry stays exact through level occupancy/reserves
before one upward rounding; final positions have their own rounding. Half-stroke
plus one-quantum safety is a private containment invariant. Heatmap finite value
cells and fully-null merged rows have distinct source collections/padding:5 versus
4 vertical default pixels, 6 versus 12 total horizontal. All size/wrap/final fit
consumers use the matching collection and final selected contrast role. Unequal
edges shift the actual content center while preserving the declared total
reserve. Candidate font fitting resolves the same Insets at the candidate em,
keeping fixed px unchanged. Estimate rows admit horizontal inset only. Waterfall
left/right affect available width; bottom/top reserve the shelf without
relocating data-projected x positions.
Waterfall total names can supply independent complete Text styles. The retained
name-plus-number uses that style throughout census, measurement and drawing.
The shared shelf's padding/gap/row_gap use the maximum selected size of eligible
totals; each line block keeps its own font size and leading.
PointLayer legend Text can replace the guide-label appearance independently of
the layer's mark/point-annotation paint. Shared guide chrome resolves over Canvas;
an exact local label style remains complete. Shared label-relative metrics use
the maximum selected entry/number size without changing individual text styles.

## Data-Color Scales

QualitativePalette `fixed`/`extendable`, AccentPalette and CategoricalColorMap
require nonempty sequences/maps; repeated colors are valid. Fixed capacity must
cover the complete active raw domain before fonts, even with Hidden guides.
Extendable palettes preserve their exact seed prefix and deterministically extend
in OKLab/OKLCH by maximum minimum perceptual distance, fixed candidate/tie order
and deterministic sRGB gamut reduction, never cycling. Prefixes are independent
of final requested count. Accents are independently owned always-extendable
non-data colors; exact maps have no anonymous slots.

Map keys are nonempty already-trimmed control-free unique raw UTF-8 identities.
Preserve input inspection order and exact lookup. Do not trim, casefold,
Unicode-normalize or resolve display aliases to create keys. A projected
string-valued category uses its original string, including generated column
keys. Non-string original identities have no string-map entry; their palette
slots use their exact original identity. Every used key is required; unused
entries are valid. `CategoricalColorScale::from_palette/from_map`
selects one complete source, attached only to the fifteen CategoricalScale families
in `crates/lichtung-plot/src/kind.rs`. Facets coordinate parent domain before slicing; Shared Canvas
coordinates raw fields in row-major order including visible marks with Hidden
entries. PerPlot keeps local domains.

ColorStop has finite normalized offset in[0,1] and OpaqueColor. SequentialGradient
requires at least two strictly ordered stops and exact 0/1 endpoints. DivergingGradient
requires at least three, exact 0/1 and one unique explicit neutral at 0.5, with stops
on both sides. Extra ordered stops are valid. No sorting, repair, epsilon merge,
transparent stop or arbitrary count cap occurs. `neutral()` derives from 0.5.
Interpolation is the fixed first-party OKLab model in `crates/lichtung-plot/src/theme/color.rs`.

ColorScales owns qualitative, sequential and diverging values and their
independent sources. Every built-in sequential sequence is
`0:#F7FBFF -> 1:#08306B`; diverging is
`0:(49,130,189), 0.5:(247,247,247), 1:(222,45,38)`. Built-in qualitative/independent
accent seeds are constructed in `crates/lichtung-plot/src/theme/resolved.rs`, with stable exact prefixes.
Its consuming `qualitative(value)`, `sequential(value)` and `diverging(value)` edits
pair with borrowed `get_qualitative()`, `get_sequential()` and `get_diverging()`
readers. Read-only palette/stop/domain inspection retains its bare names.
`ColorScales::new` and its Python constructor make all three mappings
explicit. Each setter and each supplied `copy_with` field makes just that
mapping explicit, including a gradient equal to the preset area gradient.
Recipes omit inherited mappings. Mark accents are independent of the
qualitative mapping even when the same colors are supplied to both.

Omitted continuous gradients resolve by consumer role against the owning
ColorScales. `Point` roles (numeric Scatter `point_color`, Beeswarm, numeric
point layers/channels, and their attached guides) substitute contrast-safe
built-ins only while the sequential or diverging role flag is false: sequential
uses the OKLCH-derived light-paper point ramp
`0:(29,157,175), 0.5:(0,104,164), 1:(42,50,104)` (`#1D9DAF -> #0068A4 -> #2A3268`),
and diverging uses `0:(11,41,120), 0.5:(96,96,96), 1:(210,105,31)`
(`#0B2978 -> #606060 -> #D2691F`) with an exact opaque achromatic neutral at
`0.5` and opposite-sign wing lightness offsets from neutral, rather than
truncating the built-in area sequential ramp at `0.65`. Both built-in point
ramps are interpolated in OKLab and keep at least 3:1 contrast against white
across normalized samples, with distinct branches under normal, simulated
protan/deutan/tritan (`0.5` and `1.0`) and grayscale observation; arbitrary
close continuous-gradient values are not guaranteed distinguishable after
quantized output. `Area` roles (Heatmap cells, PixelData scalar/component
grids, and standalone colorbars) retain the ColorScales values and therefore
the original `#F7FBFF -> #08306B` and `#3182BD -> #F7F7F7 -> #DE2D26` ranges.
Scale-supplied explicit gradients and explicit ColorScales role settings bypass
built-in role substitution and mounted selection verbatim for both roles,
including values identical to a built-in default; normalization, domain, unit,
extremes and alpha range remain unchanged. Continuous color applies to the
numeric point/fill channels above; Line strokes expose numeric `line_width`
(WidthScale) and `line_alpha` channels, not a continuous color gradient.

ContinuousColorScale sequential/diverging factories own kind, optional matching
gradient, optional ColorDomain and finite diverging center. ColorDomain is finite
minimum<=maximum, allowing constants. An exact diverging domain contains center
inclusively. None gradient selects matching Theme default; None domain means
automatic from prepared finite active values. Wrong-kind gradient/center edits
reject immediately; reconstruct the complete kind to change it.

ContinuousColorScale edits use `domain(value)`, `center(value)`,
`sequential_gradient(value)` and `diverging_gradient(value)`, paired with
`get_domain()`, `get_center()`, `get_sequential_gradient()` and
`get_diverging_gradient()`. Optional domain/gradient readers remain borrowed;
the optional center is copied and the read-only `kind()` keeps its name.

Heatmap and Beeswarm share this complete attachment. Automatic sequential domain
is finite observed min/max; constant maps to midpoint. Automatic diverging domains
are symmetric about center when representable; otherwise reject with the explicit
domain remedy. Exact domains saturate outside values and need not contain every
observation. Constant-at-center paints neutral.

`ColorRange` sets the domain policy of a scalar sequential or diverging mapping.
`auto()` uses the extrema; `robust()` uses unweighted type-7 quantiles at 0.02
and 0.98; `quantiles(lo, hi)` requires 0 ≤ lo < hi ≤ 1. Keep duplicate samples.
The domain is trained from the active finite values in the scale unit. One
explicit lower or upper endpoint pins that side; for a diverging mapping,
extend the other side to the center if necessary. Reject an explicit endpoint
on the wrong side of the center or a reversed interval. With no fixed endpoint,
apply symmetric expansion to the candidate quantiles. Two fixed endpoints
select an exact `ColorDomain`, including when the sample is empty. Otherwise
automatic training requires a nonempty sample. Keep observations outside the
domain in the data, annotations and picking; only the mapped paint saturates
or uses the configured under/over colors.

`color_range` replaces the domain policy alone. A new domain or complete
scale replaces the previous policy. `get_color_range()` reports the declaration,
with both endpoints set for an exact domain. Fixed endpoints have the same
physical reference as other scale parameters. Cyclic and binned scales
determine their domains from the period or boundaries.

For an interior center fraction c in the final domain, semantic stop offsets
0/0.5/1 map exactly to 0/c/1; u<0.5 maps `(u*2)*c`, u>0.5 maps
`c+((u-0.5)*2)*(1-c)` in that binary64 order without FMA. Exact center returns
neutral. Discard a branch only when the center maps to the corresponding
gradient endpoint. An endpoint center can still map inside the gradient;
crop to the interval reached by the domain after remapping the stops.
Reject nonfinite or non-strict remapped offsets. Preserve observed-color
sampling and reject six-decimal serialized-stop collisions between distinct
RGBA colors. Required numeric labels remain endpoints plus interior center,
or one constant, independently of stop count.

Marks, guides and Heatmap contrast consume the same final-domain mapping and
the same role-resolved gradient selection: point marks agree with their
attached guides, and Heatmap cells agree with their attached guides. Shared
compatibility compares resolved mappings. Same-role built-in defaults remain
compatible. For inherited sequential, binned and diverging color, evaluate one
mapping on normalized `t in [0, 1]` (never invoking user normalization
callbacks) against the known point backgrounds and opacity across the local
mount or shared `Full` group. Compare the weaker of linear and encoded-sRGB
contrast, capping the benefit at 3:1, then rank ordered step separation for
sequential/binned scales or cross-wing/wing-to-center separation across normal,
6 CVD (`0.5`/`1.0`) and grayscale observers plus within-wing step separation,
lightness span and per-half monotonicity around the exact `0.5` neutral center
for diverging scales. Area-only mappings keep the inherited area gradient.
Unknown conditions provide no contrast evidence. Install the same selected
mapping for marks and the shared guide, including Heatmap cells. Differing
explicit scale or theme gradients remain incompatible. Shared
compatibility/domain installation is preparation before labels/contrast/fonts, not feedback or a merge of already
projected local stops. The gradient's source stops are opaque. Apply the
scale's own `alpha_range` at the original normalized fraction to obtain each
RGBA paint. Guides never borrow point/cell alpha. Exact source identity and
Shared compatibility are defined in the guide system.

## Automatic Contrast

General custom-theme construction does not enforce a universal contrast threshold.
For renderer-selected text over fills, select the complete light/dark candidate
using actual final fill RGBA, panel surface, Canvas surface and opaque planning
backdrop. Use the actual Canvas surface override where present, and include each
painted surface at most once. Text directly on the panel has no extra fill.
The backdrop affects selection only and is never painted. For an attached
scientific Heatmap layer, the host supplies the structural surfaces and
planning backdrop; the layer still supplies the fill and complete text roles.
This estimate does not account for other marks, group effects, or later
occlusion.

Use the checked-in 256-entry sRGB-to-linear binary64 table in
`crates/lichtung-plot/src/theme/contrast.rs`, whose values correspond to nearest-even evaluation of
`(c/255)/12.92` for channels0..10, otherwise `((c/255+0.055)/1.055)^2.4` with its
defined binary64 operand order. No runtime platform pow determines the table.
Starting with the opaque backdrop, composite Canvas, panel and fill back-to-front
in linear light and separately in encoded sRGB, per channel in r/g/b order. An
opaque top surface needs only the table lookup; both models agree there. Both
models use source-over:

```text
one_minus_a = 1-a
source_term = source*a
destination_term = destination*one_minus_a
destination = source_term+destination_term
```

Each named operation rounds binary64 nearest-even without fused substitution.
Decode the final encoded sRGB channels before computing linear luminance, without
quantizing the composite to RGB8. Luminance is `0.2126*r+0.7152*g+0.0722*b` in
that order; contrast is `(max(l1,l2)+0.05)/(min(l1,l2)+0.05)`. For each candidate,
take the lower contrast of the two models. The higher of these scores wins; an
exact tie selects dark.
Resolve before font census so only the selected complete role supplies metrics.
The choice does not ensure a threshold across both models or guarantee contrast
on an unknown viewer background.

## Observing Resolved Colors

`scales::CvdSpec::{protan,deutan,tritan}` require finite severity in `[0,1]`.
Zero is identity. Interpolate adjacent matrices at tenths of severity from
Machado, Oliveira & Fernandes (2009), DOI `10.1109/TVCG.2009.113`. The 297
coefficients come from colorspacious 1.1.2 (MIT); source and ordered binary64
SHA-256 digests and license are in `crates/lichtung-plot/src/theme/cvd/`.
Multiply the matrix by straight linear sRGB decoded as above, clip each
channel to `[0,1]`, and encode nearest-even sRGB8. `grayscale()` has no
severity and uses the same linear luminance for all three channels.

`QualitativePalette::simulate_cvd(spec)` returns a fixed palette in input order,
including duplicates. Both it and `min_perceptual_distance(Option<CvdSpec>)`
require fixed samples. Resolve extendable palettes with `sample(n)` at the
actual category count; resolve gradients with `sample(n)` or collect explicit
`at(t)` values into a fixed palette. Extension, interpolation and sRGB8
quantization precede observation. Compare every pair of final RGB8 samples in
Cartesian OKLab, returning the minimum Euclidean distance and lexicographically
first zero-based pair `i < j`, or `None` for a singleton.

`Output::simulate_cvd(spec)` and `simulate_cvd_with_options(spec, PixelOptions)`
sample the frozen scene under the ordinary pixel contract. Observe the final
straight RGB8 after all composition including any matte, retain alpha and
canonical transparent black, then apply the requested storage representation
and row order. Zero severity preserves ordinary pixel bytes in every format.
A transparent preview leaves its eventual viewing ground unspecified.
No observation changes scale training or recipe state. A simulated palette
explicitly supplied as a new scale retains its fixed RGB values only.

`scales::contrast_ratio(fg, bg)` uses the linear source-over and luminance
rules above to compare visible foreground against opaque background.
`contrast_ratio_with_backdrop(fg, bg, opaque)` first composites the background
over the supplied opaque color. A translucent background without a backdrop
is an error. Neither finite distances nor individual contrast ratios certify
page accessibility.

## Portable Theme declarations

The core `recipe::Recipe` stores versioned TOML declarations independently of
scientific preparation. `Theme::get_recipe()` captures a complete immutable
Theme; `Theme::recipe(path)` writes the same declaration atomically and returns
it. `Recipe::read(path)` accepts a local TOML file and `recipe.theme()` restores
the independent `[theme]` value. The grammar begins with
`recipe_version = "0.7.0"`. Reading, extracting and writing a Theme never
discovers fonts or captures a construction context.

`theme.preset` chooses one complete native built-in (`publication`, `nature`,
`science`, `chi`; absent means Publication). Optional `theme.reading`
applies `paper`, `screen`, `presentation` or `poster` before any edits.
Named native component fields replace that initial value. Each complete
validated role group is constructed
once with all its actual fields, so a coordinated override need not pass an
intermediate invalid sibling configuration. Unknown fields and incompatible
values are errors. An explicitly disabled optional component is `false`;
omission retains the initial component. All complete values round-trip through
the same native constructors.

For fields with automatic sources, an omitted field inherits from its
parent and slot. A supplied leaf is explicit, regardless of value. A
transplanted component can select its own `base` when those defaults
would lose its source. `base.preset` selects a native preset and
`base.role` names the original role when multiple roles share the type.
`base.reading` selects reading dimensions. A resized line can additionally
name `base.size_role` when a move preceded the size change. An outline
with `base = {reading="paper"}` inherits only the common pen width, replacing
any parent outline. Supply `color` on a fixed stroke, or `kind = "mapped"`
and `alpha` on a mapped outline, even when overriding `width`. With a preset
and role or an inherited parent outline, an optional outline table, even
`{}`, sets presence and inherits omitted payload fields.

```toml
recipe_version = "0.7.0"
[theme]
preset = "nature"
reading = "paper"
[theme.marks.fills.bands.regression_band]
base = { preset = "nature", role = "line_band" }
[theme.marks.data_lines.series_line]
width = 2.25
[theme.marks.points.primary]
outline = false
```

Opaque colors use `"#RRGGBB"`; nonopaque paint
uses `{rgb="#RRGGBB", alpha=...}` with the actual binary64 coefficient.
`"#RRGGBBAA"` input retains AA/255 semantics. Directional lengths carry exactly
one of `em`, `px`, `short_side`; dimensionless ratios can use an explicit
`{numerator=..., denominator=...}` to retain exact rational identities.
Terms beyond TOML's signed integer domain use decimal integer strings.
Ordered font family selections preserve literal versus generic spelling,
including quoting and repeated preferences. `annotations.text_frame` retains
its complete role: `padding` is an Insets value and optional `fill` / `stroke`
are complete Paint / Stroke values or `false` when absent; a handwritten
partial override inherits omitted fields and edges from the chosen preset
before rebuilding the valid role. `annotations.label_leader` retains its
complete independent Stroke (paint, width, pattern, cap, join, miter limit
and stroke space); omitted subfields use Stroke defaults, and omitted
annotation roles inherit the selected preset while rebuilding the complete
Theme. Full preserves both explicit `theme` and `default_theme` slots;
nonportable leader paints or callbacks fail extraction at the field instead
of being dropped. No visual declaration is inferred from a previously
published image.

## Color Spaces, Named Catalogs, Normalization, And Multi-Component Scales

`OpaqueColor` and `Color` support explicit static namespaced lookup via
`named("css:...")` (148 W3C CSS Color 4 entries, ASCII case-insensitive),
`named("xkcd:...")` (949 CC0 1.0 survey entries, exact recorded spelling), and
`named("crayon:...")` (120 Seaborn 0.13.2 BSD-3-Clause entries, exact recorded
spelling). Unqualified names, unknown namespaces, and missing keys are errors
with zero cross-catalog fallback and no network or external runtime dependency.
Strict `#RRGGBB` / `#RRGGBBAA` hex parsing is unchanged.

Working color conversions (`components`, `from_components`) and mixing (`mix`,
`mix_with`) support ten explicit `ColorSpace` values (`srgb`, `srgb_linear`,
`hsl`, `hsv`, `hsluv`, `oklab`, `oklch`, D50 Bradford-adapted `cielab`/`cielch`,
and `display_p3`), four polar `HueDirection` values (`shorter` with deterministic
180-degree tie-break, `longer`, `increasing`, `decreasing`), and three
`GamutPolicy` modes (`reduce_chroma` via fixed 24-step OKLab chroma bisection,
`clip_rgb`, and `error`). RGBA `Color` mixing premultiplies non-angular channels
by alpha, preserves exact endpoints verbatim, and returns transparent zero for
interior mixtures of two zero-alpha endpoints. HLS `desaturate` and `saturate`
preserve exact paint alpha.

`QualitativePalette` adds `hls`, `husl`, `named`, and capacity-respecting
`sample(n)`. The named palettes are `tableau10`, `okabe_ito`, `seaborn:deep`,
`seaborn:muted`, `seaborn:pastel`, and `seaborn:colorblind`. In Python,
`hls(n)` and `husl(n)` default to `hue=0.0`, `saturation=0.7`, and `lightness=0.55`.

`SequentialGradient` and `DivergingGradient` retain optional
working `space`, `hue_direction`, and `gamut` (plus `cyclic` on sequential
gradients), with `at(t)`, `sample(n)` (inclusive endpoints for non-cyclic;
half-open for cyclic), `reversed()`, `truncated(lo, hi)` (retaining all interior
stops via `G'(t) = G(lo + (hi - lo) * t)`, returning `SequentialGradient` when a
diverging slice is off-center), and `concat`. `ContinuousColorScale` supports
`sequential`, `diverging` (keeping the neutral stop at its exact normalized
physical position), `cyclic`, and `binned` kinds, explicit `Normalization`
(`linear`, `log`, `symlog`, `asinh`, `power`, `two_slope`, `control_points`,
`cyclic`, `binned`, and non-portable `function`), `ColorExtremes` (`under`,
`over`, `missing`), and optional `alpha_range`. Non-positive values under `log`
are domain errors and never map to `under`. Non-portable `Normalization::Function`
callbacks are rejected when exporting full or style recipes.

When a cyclic scale omits its gradient and the theme's sequential gradient is
inherited, point and area consumers use the same closed OKLab color loop.
A scale-supplied gradient or an explicitly set theme sequential gradient keeps
its colors and stops, even if its endpoints differ.

For color normalization, `Log` accepts any finite base `b > 0, b != 1`.
Keep the declared base in the scalar transform `g(x) = log_b(x)` and inverse.
Even when `0 < b < 1`, the fraction
`(g(x) - g(lo)) / (g(hi) - g(lo))` increases from 0 to 1 on a positive
nonconstant domain. Under and over still compare raw data values.

Color `SymLog` requires finite `b > 1`, finite `h = linthresh > 0` and
finite `s = linscale > 0`. Use `s * (x/h)` for `abs(x) <= h` and
`sign(x) * (s + log_b(abs(x)/h))` elsewhere. Both branches meet at
`±s` and increase strictly. Invert the interpolated scalar `u` as
`h * (u/s)` inside `[-s,s]` and `sign(u) * h * b^(abs(u)-s)` outside.
A base below one would turn the outer branches back toward the center;
reject it explicitly, including for directly constructed enum variants.

`ComponentColorScale` (`crates/lichtung-plot/src/scales/components.rs`) maps
ordered multi-component numeric tuples via either a 2D row-major `[ny, nx]`
`ColorLut` (`table`, first component selecting column `i`, second selecting row
`j`, `cells` or `bilinear` sampling, `square` or `circle` region with radial
clamping `c + 0.5 * (p - c) / ||p - c||` computed before any square clamping)
or an ordered combination of at least two `ContinuousColorScale` values
(`combine`, `srgb_add` or `srgb_sub` on encoded sRGB channels, exact binary64
alpha product `∏ α_k` quantized only at 8-bit device boundaries). Missing tuples
always override `outside`; present NaN/infinity and non-positive log inputs are
errors. Automatic domains train jointly over rows where every component is
present. An explicit data-alpha override (`point_alpha`) replaces the final mark
alpha once without multiplying again.

## Extension Boundary

Theme construction does not admit CSS selectors, raw dash strings, arbitrary
property maps, runtime callbacks, dynamic theme extensions, process-global
defaults, font loading, blend modes, animation, one component per plot family or
new content-omission controls. Data alpha is a separate Plot-local value, not a
Theme field.
