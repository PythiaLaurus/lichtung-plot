# Visual Property Ownership

## Responsibility Boundaries

Every visual input has one semantic owner. Equal initial values do not couple
independent roles or authorize a fallback to another role. Preparation, intrinsic
requirements, measurement, collision checks, guide keys and frozen drawing must
consume the same selected property and its actual consequences.

Public configuration uses `property(value)` edits with same-type paired
`get_property()` readers. This naming convention does not add property owners or
change exact-style precedence, structural absence or validation timing; read-only
inspection retains its bare name.

| Concern | Owner | Boundary |
| --- | --- | --- |
| Scientific values, availability, grouping, statistics and geometry | Closed input and scientific producer | Theme/format/alpha cannot mutate membership or statistical definitions |
| Titles, labels, annotations, exact ticks and supplied strings | Caller content and typed semantic policies | Theme cannot silently remove or rewrite them |
| Visibility, placement, ordering, faceting and range sharing | Plot/Canvas policy | Appearance does not invent a policy or new scope |
| Non-data appearance | Complete Theme components | No family-local theme, global state or sparse runtime merge |
| Raw category/numeric-to-RGB mapping | Plot scale over Theme ColorScales | Display aliases are not keys; mapped colors are opaque |
| One element's exact paint/geometry | Its typed exact style | Override only the properties that style actually owns |
| Scientific component alpha | Plot-local AlphaEncoding for that target | Replace one final coefficient, independently of outlines/text/layers |
| Numeric spelling | NumericFormat and consumer default profile | Separate from data transformation, typography and tick generation |
| Category-label eligibility | Plot-local x/y CategoryLabelSelection | Applied to final full category order; never edits marks, ticks, raw keys or independent annotations |
| Numeric common factor/unit content | NumericFormat unit/explanation and the complete semantic set | Required measured owner slot; ordinary numeric-role Text appearance, not a data conversion or literal-affix inference |
| Explanatory content | Prepared source bindings and LegendComposition | Guide chrome cannot infer mappings or choose representative rows |
| Layout, clipping, orientation, draw order and feedback | Private renderer | Not Theme fields or application callbacks |
| SVG, PNG and PDF publication options | Terminal call | No sticky Plot/Canvas/Output format state |

[Theme construction](03_THEME_SYSTEM.md), [layout](05_LAYOUT_SYSTEM.md),
[numbers](06_NUMERIC_PRESENTATION.md) and [guides](08_GUIDE_SYSTEM.md) define the
corresponding value and algorithm contracts. Source owners include
`crates/lichtung-plot/src/theme/value.rs`, `crates/lichtung-plot/src/theme/paint.rs`,
`crates/lichtung-plot/src/builder/configuration.rs`, `crates/lichtung-plot/src/alpha.rs`,
`crates/lichtung-plot/src/alpha/encoding.rs` and `crates/lichtung-plot/src/decorations/legend/source.rs`.

An ordinary single-series Bar or HorizontalBar whose categories only position
the bars uses one theme accent. Independent color or series, sign coloring,
an authored categorical palette or map, and categorical guide or sharing
requirements retain their existing color owners and validation. Position
keys, order, geometry, fill alpha and outline ownership are unchanged.
The inherited accent keeps its first color when it meets the local 3:1
engineering target. With a known uniform fill alpha, preparation may adjust
its lightness against the structural background; authored accents and cases
without a known uniform alpha keep the original color.

A Scatter categorical point-color channel, Scatter hue, ordinary Line hue, or
grouped/stacked bar fill with an inherited extendable qualitative palette may
select a prefix-stable palette during preparation over the canonicalized
structural backgrounds, legend-key surfaces, and known paint alphas of its
scope. A Line and its same-color band keep one mapping; preparation compares
the line against both the panel and the composited band. An unknown physical
background or varying paint alpha keeps the existing mapping. Visible keys
contribute their own structural contrast conditions. Mounted scientific
overlays and simple categorical point layers over a known bare structural host
surface participate on the host background.

Faceted plots select once on the parent raw-key domain across all occupied
facet surfaces and the parent key surface, preserving exact category slots
across empty facets and hidden legends. `ScaleShare::Full` categorical groups
and shared Canvas discrete legend groups collect all explicit scale and theme
constraints before deciding colors: conflicting explicit declarations still
fail atomically, an explicit categorical scale or authored theme qualitative
palette locks the group without reselection, and fully inherited compatible
groups jointly select one order-invariant palette over the union of member
conditions. Categorical Scatter points use the same primary role
opacity for hue and `point_color`. Palette selection evaluates the composited
marks and keys at their actual uniform alpha on each known surface. Authored
theme `fill_alpha` and explicit `point_alpha` retain their precedence.
`ScaleShare::Domain` shares
only the raw-key order while allowing each member to select its own local
automatic palette. When an automatic categorical palette of two or more
categories has a grayscale or 6-observer CVD separation below its screen
threshold (OKLab `< 0.05` in grayscale or `< 0.07` under CVD), preparation
enables deterministic slot-aligned auxiliary encodings bound to the color key:
11 topology-interleaved built-in point shapes (starting at `Circle` for slot 0)
for categorical `Scatter` hue or categorical `point_color`, 4 built-in line
dash patterns (starting at `Solid` for slot 0) for ordinary `Line` hue
(including lines with uncertainty bands), and 6 low-frequency anti-Moiré area
hatch patterns (starting at solid for slot 0) for categorical `Bar`,
`HorizontalBar`, `StackedBar` and `StackedHorizontalBar` series/hue. Auxiliary
point shapes are suppressed whenever a `SizeScale` (`point_size`), explicit
plot or theme `point_shape`, or graphical `group` column is present; auxiliary
line patterns are suppressed whenever a graphical `group` column or explicit
theme `line_pattern` is present; auxiliary area hatches are suppressed when
coloring by sign, when primary element overrides exist, or when `bar_body`
fill alpha is explicitly authored; explicit color scales and authored theme
palettes never enable automatic auxiliary cues. Automatic palette selection
keys its canonical cache by the active auxiliary cycle period (`Some(11)` for
eligible Scatter, `Some(6)` for eligible categorical bars, `Some(4)` for
eligible Line, or `None` when auxiliary cues are locked or disagree across a
shared `ScaleShare::Full` scope). After securing 3:1 structural visibility and
the `0.07` OKLab 6-observer CVD separation floor, slots at or beyond an active
auxiliary cycle period (`slot >= period`) stratify grayscale OKLab lightness by
at least `0.14` against prior slots sharing the same auxiliary index
(`j % period == slot % period`), while unassisted scopes (`None`) apply a
`0.04` grayscale separation floor from slot 6 onward; low-cardinality slots
below the active cycle period preserve bright seeds verbatim and every prefix
remains strictly stable (`7 ⊂ 12 ⊂ 13 ⊂ 17`). Shared
and faceted scopes propagate the exact same slot-to-auxiliary-cue mapping across
all member panels. These are contrast screens, not substitutes for measured
interior coverage or reader tasks.

## Scope And Precedence

Resolve complete appearance first: explicit Plot Theme, otherwise the effective
parent Theme when mounted, otherwise the Plot's captured or explicitly set
local default, otherwise Publication. Canvas-owned surfaces/prose/headers/
TextPanel/Shared chrome use Canvas; Plot-owned marks/axes/annotations/prose use
Plot. A row facet inherits its Plot's theme unless it has an explicit override.
An overlaid scientific layer keeps an explicit source theme for its marks.
Otherwise the host supplies their theme, even when the source captured a
different construction default.

For a property with these admitted owners, exact element style takes precedence
over the relevant Plot scale, then the selected complete Theme. A Plot scale
replaces only that scale. An exact field edit replaces only its field. Neither
performs general component merging. Instructions remain independent of Theme
attachment order.

Heading instructions use crate-root `TextAlignment::{Start, Center, End}`.
Title alignment resolves Plot instruction > Canvas panel instruction > Plot Theme.
Subtitle resolves its Plot instruction > Canvas panel instruction > optional Plot
Theme subtitle > final effective title. Caption resolves its Text instruction over
the independent Theme caption field. Canvas root prose uses its own Text requests
over the Canvas Theme, separately from embedded-panel defaults.
Canvas panel instructions do not affect Canvas root prose, headers or TextPanel.
Resolve concrete physical Start/Center/End before measurement and freeze it.
Canvas root headings align across the Canvas post-inset content span. Centered
Plot headings in an ordinary single-plot root or embedded Canvas child reference
the actual scientific plot area horizontally when their frozen block remains
within its post-inset span; otherwise the block stays complete inside that span.
Explicit Start/End, anchors and offsets keep the content-span reference.

Prose and x/y-title content and instructions share one Text slot. Plain replacement
retains earlier style/layout; present exact appearance and whole layout replace their
respective instructions. A present default layout resets the previous request.
Convenience alignment edits update the same request in call order, even before
content is present. Text itself retains an optional shared source: absence is not an
explicit empty string, and no independent presence flag or slot wrapper is retained.
Full source/style/request-presence equality owns cache reuse, not source allocation
identity. Copies share immutable source bytes while retaining complete instructions.

`Text::clear_style` and `clear_layout` independently remove the corresponding
optional instruction from a value. Plot and Canvas provide `clear_title_style` /
`clear_title_layout`, corresponding subtitle/caption operations, and Plot provides
x/y-label operations plus color-label operations under ContinuousColor. PointLayer
provides `clear_legend_label_style` / `clear_legend_label_layout` and
NumericExplanation provides `clear_style` / `clear_layout`. All retained slots use
the same Text removal logic, preserving source, content presence, the other
instruction, Theme and scientific configuration. No edit renders or discovers
fonts; clearing an absent instruction is harmless.

Removing local style restores the effective consuming Theme role, including after
a later Theme replacement. Removing layout restores owner/parent inheritance and
remains distinct from attaching a present default request. An unstyled Text is a
value, not a persistent clearing command: `.title(styled.clear_style())` still
preserves an existing slot style if the incoming value omits it. Clear the owner
slot explicitly when that is intended. No generic update flags or parallel style
state survive in Text or its owners.

X and Y titles resolve independent local complete styles over the same axis-title
Theme role before font preparation. Their selected sizes own the corresponding
title gaps and edge padding. Physical line alignment defaults to Center inside
the centered block before the title transform; shared facet titles retain the same
requests and selected metrics. Matrix variable names remain automatic axis titles.

Continuous color titles retain authored or automatic complete Text through source
preparation and guide union; automatic compositions resolve meaningful Labels names
and units, suppress generated placeholders, and participate in Shared equality with
explicit hidden empty titles. A local complete style overrides the actual consuming guide-title role;
Shared Canvas uses its role for omissions and requires exact equality of authored
requests before fonts. Guide titles default to Center over the section
contents. Title gap uses the section's selected size, independently of label/key/frame
metrics. The independent section_gap separates all sections; title_gap only
separates a section's title from its body.

Canvas column headers, row headers and row titles retain independent Text requests
over composition_header. Selected appearance enters census and intrinsics before
track allocation, and its font size owns the respective HeaderSpacing products.
The assigned span centers the block; local physical alignment controls its lines.
Frozen header plans retain complete requests in feedback, not only source bytes.

Display-text syntax belongs to one shared validator, independently of these
appearance owners. Explicit prose, titles, headers and annotations retain source
whitespace, mandatory breaks and present empty-line metrics. Automatic names use
the selected Labels policy; public `Labels::resolve` exposes the same preparation
without changing raw scientific identities or domain-level collision checks.

CategoryLabelSelection defaults to All. Positive stride, offset and explicit endpoint
retention select only text eligibility against the final complete scientific order.
Numeric generation/formatting gates remain independent; categorical Trajectory x
checks its actual axis. Selection does not become a Theme visibility field or a
display alias, and cannot waive full-domain alias collisions. Whole-axis Canvas
sharing remains a separate instruction and requires equal complete label policies.

A text panel retains a body and an optional independent title. Each local complete
TextTheme replaces that slot's Canvas role, and TextLayout alignment defaults to
Start independently. TextPanel inset uses the selected body size. Only an authored
title introduces a title/body gap, using the maximum selected size. Root
padding remains owned by the root body role.
Text/TextPanel equality includes complete exact appearance and layout presence,
including an explicit default reset.

PlotTextAnnotation retains Text with complete appearance/request equality.
Its local TextTheme replaces the complete Plot panel-text role, including the
font metric used by panel_text_padding. TextPosition owns its scientific/panel/root
reference; TextLayout independently owns the measured block anchor, offset, bounds,
wrapping, overflow, visibility and overlap. Alignment controls lines, not references.
One common transform and actual logical/ink footprint serve measurement and output.
A mounted note reads its stored TextPosition through `Element::get_at()`, never
the measured placement, ink bounds or `.at`/`PlacePoint`/`BoxTarget` anchors. The
authored note layer carries no scientific observation rows or synthetic source IDs.
Its `panel_annotation(index)` target follows annotation declaration order,
independent of the Added layer slot or paint order after `move_elements`.

HeatmapNullRowAnnotation retains Text independently of its semantic row key.
Local exact appearance replaces the selected missing-fill contrast role; omission
retains contrast selection. Its selected size owns null-row padding and row-track
requirements. Physical line alignment defaults to Center inside the centered
merged-row block; complete request equality owns intrinsic reuse.

WaterfallLabels keeps independent base/terminal Text values with complete Eq.
Formatting appends the selected number to the name in one retained Text without
dropping instructions. Each local style replaces waterfall_total, including before
font preparation. Endpoint projection centers the block and line alignment resolves
inside it. The common shelf's metrics use the maximum eligible selected font size;
numeric eligibility/source order and collision checks remain scientific policies.

PointLayer legend_label retains one Text slot with content-replacement semantics.
Its source alone identifies the supplemental layer; the source's categorical or
literal-series context determines displayed spelling while preserving instructions.
Guide entries retain complete Text, and repeated raw identities require exact
display/style/layout-presence equality in addition to complete mark-key equality.
Local legend-label appearance is independent of point annotation/mark paint;
shared guide-label metric relationships use the maximum actual selected label size.
Discrete point keys use the resolved point role fill alpha. An exact authored
color or fixed alpha replaces it; a data binding uses a full-strength category
key with a separate alpha section. An independent categorical `point_color`
key includes its resolved opacity when deduplicating shared scales. Authored
element layers keep their own opaque scale swatches.

## Automatic mark properties

The [theme declaration](03_THEME_SYSTEM.md#automatic-and-authored-fields)
owns automatic permission for individual leaves. Changing a line's width
keeps its pattern and alpha sources. Disabling an outline keeps it absent;
editing its color leaves the width source intact. Reading contexts replace
only their designated dimensions. Automatic radius permission applies to
unbound sizes. A data size scale, an authored point size or shape, explicit
layer or element appearance, and independent alpha retain their existing
precedence. A resolved appearance never writes back to the declaration.

## Paint And Geometry

Each final fill, stroke, text, bracket, outline and gradient stop has one RGBA
paint. Mapped RGB receives its owning role alpha once. For numeric Scatter and
Beeswarm lookups, RGB-only samples default to opaque unless the role alpha was
authored. A declared alpha range or exact under/over/missing color in those
lookups supplies complete RGBA, as do component color results and direct `Color`
values. A separately admitted alpha instruction replaces that alpha afterward in
either setter order. In those numeric Scatter and Beeswarm lookups (including
scientific mounts painted directly over a known bare host surface), an
inherited primary point outline whose RGB matches the known opaque structural
panel surface and whose resolved minimum-radius stroke width is strictly below
1 CSS px is omitted uniformly when mark separation is established and no
custom path shape or path effect is active. Scatter uses conservative ink
bounds; Beeswarm keeps its existing packing geometry. Authored outline and
edge styles, point sizes, independent alpha and guide keys remain unchanged.
Never multiply alpha or apply an enclosing SVG group opacity as a second paint
route. Independent fill/stroke/outline paints
remain independent. Structural `None` is absence; zero width or transparent paint
must not stand in for an absent component.

Neutral Trajectory/LinePath path RGB comes only from
`MarkTheme.neutral_paints.path`, paired with `data_lines.path_line` width/alpha/
pattern. Hidden-raw-overlay Boxplot flier RGB comes only from `neutral_paints.box_flier`,
paired with primary point appearance and the flier radius. Neither borrows text,
axis, reference or palette paint. A guide's projection-neutral RGB instead comes
from the source Plot's legend-label text RGB, ignoring its text alpha.

Optional distribution observations use `points.raw_overlay`; mandatory Raincloud
sampled/supplied strips use the independent `points.mandatory_strip`. Outline
visibility applies once to each final style. RawOverlay cannot hide the mandatory
strip. Ordinary Line uses the `path` radius, Trajectory/LinePath the `trajectory`
radius, consistently in marks, intrinsics and originating keys.

Intrinsic and automatic-domain ink use actual final paints, including a data
override making a Theme-zero component visible. Alpha zero preserves scientific
domains, statistics, ordering and source membership; painted-ink calculations can
exclude nonpainting ink, while semantic guide components keep structural occupancy.
Point batches coalesce only contiguous identical final styles, preserving every
coincident point and original painting order.

## Exact Elements And Annotations

A [referenced path label](05_LAYOUT_SYSTEM.md#path-labels) owns its
text appearance independently of the carrier. Its own layer and Group
ancestors supply visibility, clipping, opacity, blend and isolation in
paint order. Hidden branches retain hidden text metrics. Zero group opacity
or full clipping preserves the placement but leaves no visible ink or pick.
An overlapping sibling can require extraction of the jointly composited
group; the individual label still owns its metrics.

The [stroke reservation](05_LAYOUT_SYSTEM.md#path-label-stroke-gaps) belongs
to the label, including its padding and effective visibility. The carrier
continues to own the stroke, its phase and its surviving ink. Removing or
hiding a label releases only its own reservation.

For a native polyline the first valid row of each route still supplies
its representative stroke paint and mapped width. Neither that row's
paint nor its visibility selects a path label's carrier. Hue changes
within an explicit group never split its stroke. Apply fixed group
stroke and visibility edits over representative values, layer before
leaf, shared before panel-local at each address. Transform, effects,
clipping and compositing belong to the declaration. A row is not an
independently editable piece of a collective stroke.

A native bracket owns the ordinary fixed stroke and two independent
CSS requests: `bracket_depth_px` (positive finite) and `bracket_offset_px`
(signed finite). Local getters report explicit requests only. A row edit
overrides the declaration; clearing it restores inheritance. Clearing a
declaration request restores the default without changing either endpoint,
side, shape or stroke. The significance theme does not supply these fields.

Independent segment, arc and curve records accept fixed stroke, arrow,
visibility and transform edits. Arc records also accept fixed fill and
fill-rule edits. A curve's effective transform acts on just the endpoints
in Projected space and on the complete spline in Data space.
Apply layer then leaf directives, shared then local,
group before slot before ID at each address. Effects, compositing and
clip scopes belong to the declaration. Require explicit leaf row addresses
when multiple record sources share a layer, even with matching roles,
slots or IDs. Changing the delegated source retires layer row selections
and their edits.

`GuideStyle` owns complete Color, finite positive CSS stroke width and closed
LinePattern. Its consuming edits are `color(value)`, `width(value)` and
`pattern(value)`, with paired `get_color()`, `get_width()` and `get_pattern()`
readers retaining their const-call capability. Edits validate the complete style;
its geometry remains owned by GuideSpec.
GuideSpec owns a horizontal, vertical, segment, infinite-line or band geometry
and independent optional paint/alpha/range/facet fields. The geometry
constructors need no paint. `style` supplies a complete GuideStyle, while color,
width, pattern, fill and alpha can be overridden separately. Omitted fields use
the effective receiver's estimate-reference stroke when preparing the scene; the
getters retain explicit presence, and explicit color/width/pattern fields replace
only their own components.
A mounted guide declaration in an Added single-element layer retains that
GuideSpec exactly through readback and re-adding. Readback/properties expose its
explicit fields; edits update the native guide fields without freezing omitted
receiver paint. The receiver's axes and theme supply projection and missing
paint, while explicit overrides, range policy and the original `FacetCell` address
stay with the declaration. Guide layers carry no scientific observation rows;
guide picks report no source rows or member keys.

An ordinary Line `PointLayer` has independent data and optional exact color, alpha
and radius. Automatic marks use MarkTheme supplemental radius/alpha and stable
accent slots. The complete point-layer-label text role remains unchanged by
automatic accent/mark alpha; explicit layer Color replaces text RGBA, explicit
alpha replaces text alpha, and radius affects only point geometry. Keys use the
final mark style, including its role, explicit color or explicit alpha.
Every layer consumes
its append position even with an exact paint. An unkeyed primary uses accent slot 0, first layer slot 1;
a categorically mapped primary uses no accent slot, first layer slot 0. Extension
does not cycle.

For `labels_at`, explicit `PointLabels` color and alpha take precedence over
the corresponding layer defaults without changing marker or guide paint.
An individual Text layout takes precedence over the group layout, which in
turn takes precedence over the layer's label layout.

PointLayer consumes `color(value)`, `alpha(value)` and `radius(value)` edits.
Its const readers `get_color()`, `get_alpha()` and `get_radius()` preserve optional
request presence. Radius and alpha coefficients validate immediately; color/alpha edits remain
infallible, with alpha editing retaining its const-call capability.

Without repel, PointLayer labels retain the position policy from `crates/lichtung-plot/src/plots/line.rs`: add final
radius plus resolved nominal gap to both projected coordinates, apply Rust
`f64::round()` to whole CSS pixels (halfway away from zero), then canonicalize.
Use horizontal Start, vertical Middle, zero rotation and Start-aligned lines.
Required visible labels contribute complete unclipped ink; do not clamp to root
origin or reinterpret the nominal gap as a painted-edge minimum.

With repel, the movement starts from the projected reference with authored
text placement applied. Color, alpha, and the layer's hue have no effect on
the leader pen. Its directive independently inherits the effective
`AnnotationTheme::get_label_leader`, disables the leader, or supplies a
complete Stroke. An arrow requires an enabled leader.

`BarPointLayer` owns independent category/value observations and optional
positioned series. Its explicit Color retains complete opacity, and its explicit
radius is positive. Only omission selects the theme's neutral path color with
supplemental alpha and the supplemental radius. It uses prepared bar centers,
plain circles/no outline and no layer legend. `get_color()` and `get_radius()`
return optional explicit values. Dumbbell
endpoint labels/Colors are constructor-owned; each exact RGBA supplies its literal
key, while Theme radius/shape/independent outline apply and the connector is separate.

`SignificanceMarkStyle` overrides positive CSS font size, closed weight and finite
nonnegative CSS gap only. Absence uses the complete Theme text role and Theme gap;
explicit Default is exactly 16px/Normal/8px. Stack, color, leading and bracket
geometry remain Theme-owned. Preserve this distinction through fonts, intrinsic
reserves, shelf packing, backend validation and capture. Frozen canonical brackets
retain selected tick height; no backend constant can reconstruct it.

Exact mark-style edits use `font_size(value)`, `weight(value)` and `gap(value)`;
paired readers are `get_font_size()`, `get_weight()` and `get_gap()`. Construction
and consuming edits validate the complete value; size remains positive u32 CSS
pixels and the readers remain const.

Typed significance targets use original category/series/facet identities, never
synthetic concatenated keys. Anchors use final prepared mark centers. The occupied
shelf interval includes span, centered complete label ink, tick and half-stroke
clearance. Fit must contain the complete bracket/text union.

Coefficient numeric labels use the selected estimate-detail role and a
center-relative gap: try `round(x+gap),round(y)` with Start, then `round(x-gap),round(y)`
with End, both vertical Middle and zero rotation. Do not add point radius. Attached
Coefficient significance uses its significance gap, not the numeric gap. Available,
unavailable, numeric and significance sources retain separate membership.

## Data-Alpha Values And Construction

`AlphaValues`, `AlphaEncoding` and closed
`AlphaSemantics::{Undeclared,Continuous,Categorical,Threshold}` are public scales-module values. Fields/tables/targets/preparation stay private. Values compare by complete
normalized content, not allocation identity. No application closure survives
construction into Plot/Canvas, layout, capture or Output.

| AlphaValues constructor | Required meaning |
| --- | --- |
| `new(name, values)` | Eager immutable finite [0, 1] coefficients, Undeclared; no inferred explanation |
| `linear(source, domain, range)` | Explicit continuous linear mapping |
| `log10(source, domain, range)` | Explicit continuous mapping in renderer log10 coordinates |
| `continuous(source, domain, f)` | Declared continuous custom rule, eagerly evaluated |
| `categorical(source, f)` | Complete first-observed raw category declaration/table |
| `threshold(source, boundaries, alphas)` | Complete ordered interval declaration |
| `select(indices)` | Selected occurrences with the unchanged complete declaration; repeated valid indices allowed |

These factories and `select` return Result. Numeric sources are NumericValues,
categorical sources CategoryValues, domains `(f64,f64)`, ranges `(f64,f64)` and
threshold boundaries/coefficients finite iterators. Readonly name, len, is_empty, get,
values and semantics expose content without mutable tables or renderer state.

Names are nonempty, already trimmed and control-free. Empty value arrays are
constructible; attachment preparation checks actual alignment/completeness.
Null/nonfinite mapped sources reject immediately with original source index.
Numeric members retain original finite values separately from clamped evaluation
keys, normalizing signed zero. `select` rejects out-of-range indices.

Continuous domains are explicit finite strictly increasing pairs. Constant source
data is valid; no inferred domain widening occurs. Log10 requires positive source
values/endpoints and finite distinguishable transformed endpoints. Finite values
outside a domain clamp; nonpositive Log values reject rather than clamp.
`crates/lichtung-plot/src/numeric/mapping.rs::normalized_fraction` is the shared overflow-safe owner
for alpha and continuous colors. Log mapping uses `crates/lichtung-plot/src/numeric.rs::log10`, not
the mathematical power-display primitive.

Evaluate the binary64 interpolation `(1-t)*a0 + t*a1`, retaining exact
endpoints and constant ranges. Ascending, descending, constant and zero-containing
ranges are valid within [0,1]. Quarters on [0,1] to [0,1] yield
`[0,0.25,0.5,0.75,1]`. No byte quantization occurs in scientific preparation.
All constructors, callbacks and direct inputs reject invalid coefficients.
Frozen vector paints retain the actual ratio, distinguishing 0.5 from 128/255;
byte-valued samples belong to the output device.

Custom continuous construction evaluates each distinct clamped source/required
representative coordinate once, in numeric order. Categorical construction
evaluates each raw category once, in first-observed order. Retain the whole finite
table, including unused evaluated coordinates. Equal current coefficients/examples do
not establish rule equality. Pooled construction followed by `select` preserves
the same declaration for multiple Plots.

Continuous representatives are original-domain endpoints, their `f64::midpoint`
and the two recursive quarter midpoints, deduplicated by normalized numeric
identity: at most five examples, not an inverse or inferred smooth ramp.
Thresholds have m finite strictly increasing boundaries and m+1 coefficients, with
`<b0`, `[b0,b1)`, ..., `>=last`; equality belongs to the right. Empty boundaries
and one coefficient mean `all values`. Numeric example/bound labels use the common
whole-set uniqueness engine before fonts; no fit-driven precision/entry dropping.

## Explicit Units And Actual Consumers

`point_alpha`, `line_alpha` and `fill_alpha` each replace one complete target
encoding, and return Result for checked input conversion. A fixed f64 may be
passed directly. Default is Theme; `AlphaEncoding::theme()` resets only that target.
The targets affect point fill, the admitted scientific stroke, or the admitted
area/body/cell fill after normal paint resolution. They do not affect independent
outlines, text, unlisted reference/chrome roles, PointLayer or BarPointLayer.

| Encoding | Binding contract |
| --- | --- |
| Theme | Use the owning complete role, with no mapped input or explanation |
| Fixed | One finite [0, 1] coefficient, without bound data or guide members |
| Observations | Full original input slots, including filtered/unavailable rows; not SourceRows diagnostic IDs |
| Single | Exactly one value, explicitly broadcast to actual units |
| Keyed | Actual series/aggregate selectors, optionally actual facet fields; no implicit row reduction |
| Bins | Exact Histogram lower/upper pairs and optional facet tuples |

`theme()` and `observations(AlphaValues)` are infallible value selections.
`fixed(f64)`, `single(AlphaValues)`, `keyed(CategoryValues columns, AlphaValues)` and
`bins(Bounds, CategoryValues facet columns, AlphaValues)` validate construction
and return Result. `is_theme()`, `get_fixed()` and `values()` inspect the private
choice; values are absent for Theme and Fixed. Actual scientific binding is checked during
preparation, not guessed by these constructors.

Keyed inputs require a nonempty set of uniquely named nonnull category columns,
lengths aligned with values and unique complete tuples. Canonicalize columns by
raw field name without changing tuple associations. Required fields are actual
series/aggregate keys; additional fields may only be the owner's actual facets.
Same-field group/hue keys collapse only after existing aligned-value validation.
No alias lookup, Unicode normalization, whitespace folding, partial-key matching
or fallback is allowed. Extra unused tuples are valid and create no marks/fonts.

Bin intervals are finite lower<upper pairs, unique by exact normalized endpoints
and facet tuple, with aligned lengths. Actual prepared edges must match exactly;
do not change bin selection or reduce sample alpha into bins. Signed zero has one
key identity. Single provides explicit broadcast for auto bins.

Every actual consumed unit resolves before fonts, including alpha zero. Unknown
fields, wrong binding kind/schema, duplicate tuples, length mismatch or missing
actual key is a Data error. Optional absent components still validate kind/schema
but produce no actual members or explanation. Supplied Raincloud observations
follow original points-domain row indices and actual point count through grouping,
not summary display order or synthetic Plot rows.

In the table, R means original observations/records, K keyed actual series or
aggregates, B exact bins, S Single only. Every admitted target also accepts Theme, Fixed
and Single. A dash means no setter capability; it does not synthesize a component.

| Family | Point alpha | Line alpha | Fill alpha |
| --- | --- | --- | --- |
| Scatter | R retained x/y points | — | — |
| Histogram | — | S optional KDE | B prepared bins |
| Density | — | K group/hue curve | K same curve area |
| Qq | R stable quantile-sorted observations | S optional reference | — |
| PointInterval | R available estimates | R uncertainty/caps | — |
| Coefficient | R available estimates | R present uncertainty | — |
| Forest | R available estimates | R present uncertainty | — |
| Line | R visible primary markers | K group/hue path | K complete configured band |
| Trajectory | R condition markers | K graphical-group path | — |
| Stackplot | — | — | — |
| LinePath | R visible markers | K group/hue under Hue, group under Neutral | — |
| Interaction | R condition estimates | K group/hue trace connector/uncertainty | — |
| Dumbbell | R paired endpoint fills | R pair connector | — |
| Heatmap | — | — | R eligible finite input cells |
| Bar | — | K present category/series uncertainty | K category/series body |
| HorizontalBar | — | K present category/series uncertainty | K category/series body |
| StackedBar | — | — | K category/series segment |
| StackedHorizontalBar | — | — | K category/series segment |
| Boxplot | R actual fliers/raw overlay | K category/series summary | K category/series box |
| Violin | R configured raw observations | K present inner summary | K category/series violin |
| Raincloud | R mandatory sampled/supplied strip | K inner summary/median | K category/series cloud |
| Regression | R retained observations | S fitted stroke | S configured band |
| Marginal | R central observations | — | K linked marginal densities |
| Matrix | R off-diagonal observations | — | K diagonal densities |
| Beeswarm | R packed observations | — | — |
| Waterfall | — | — | R input delta bodies |

These are exactly 17 PointAlpha, 17 LineAlpha and 15 FillAlpha family attachments.
Any has none. Existing marker/band/reference/availability policies remain in force;
point-only Coefficient data does not gain intervals. Scientific regrouping,
mean/first/last alpha and repeated-row equality as collective input are forbidden.

## Explanation And Retained Identity

Undeclared coefficients never acquire an explanation from names, cardinality or
numeric origin. Declared Continuous retains all required numeric
examples even when coefficients are equal or zero; Categorical/Threshold explains actual
consumed members in declaration order, including zero. Empty actual components
contribute no section. [Guide rules](08_GUIDE_SYSTEM.md) own projection, title,
member order, Shared compatibility and one-frame measurement.

`crates/lichtung-plot/src/decorations/legend/alpha.rs` prepares one immutable per-scope three-target
input containing full configured encodings, declarations and actual target/role/
unit members, independently of explanatory visibility. Hidden/Undeclared removes
guide text, not this identity or scientific validation. Child, content-height and
feedback keys compare complete normalized values, source slots and diagnostic IDs,
including unused custom evaluation coordinates. Equal output coefficients, extents,
hashes or Arc pointers alone are insufficient. Frozen drawing consumes final
per-unit paints and guide/text operands without rereading alpha sources.
