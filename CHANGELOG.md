# Changelog

## 0.8.0 — 2026-12-27

### Migration from 0.7

- Check keys used for grouping and discrete color. Each part of a tuple or
  interval must be a valid category key. For example, replace a `NaN` inside
  `("site", float("nan"))` with an explicit category before plotting.
- Keep `recipe_version = "0.7.0"`. Check recipes that use the new input
  modes with the updated [schema](specs/recipe-0.7.0.schema.json) and
  `lichtung-plot check figure.toml`. When generating a geometry template,
  choose the shape, for example `lichtung-plot template geometry --input-mode rects`.
- In Rust, `DensityResult::kernel()` now returns `Option<&Kernel>`.
  A supplied curve has no fitted kernel. Match `denominator()` on
  `DistributionMass::Count` or `DistributionMass::Weight` when present.
  For grouped histograms and densities in Python, select the original key
  with `stat_result(group=...)` or iterate over `render_with_results().results`.
- Check automatic limits on logarithmic and logit axes. The renderer now
  adds space around the observed marks in scale coordinates. A zero baseline
  still falls outside a log axis. Use a positive baseline when it represents
  the measurement, or use a scale that includes zero.

### Added

- Draw several marks from a single statistical calculation. Use `after_stat`
  for computed fields and `after_scale` for resolved aesthetics. Inspect the
  contributing observations on the rendered result or through picking.
- Compare raw samples, supplied distributions and empirical tails. Choose
  bin boundaries, normalization, kernel bandwidth, quantile intervals or
  shortest intervals. Plot individual events, time spans and OHLC records
  at their measured positions.
- Supply signed bar heights or absolute endpoints, including a matrix with
  one row per category and one column per series. Specify absolute bounds or
  distances for each cell. Stack independently sampled series and follow changes
  of sign without adding observations at interpolated crossings.
- Plot set intersections with UpSet, Euler and Venn diagrams. Display
  stage quantities, indicators, calendar values, folded time series and
  waffle counts. Inspect confusion matrices and supplied partial dependence
  or individual response curves without fitting a prediction model.
- Fit scatter and data ellipses to paired observations or supply a center
  and covariance matrix. Choose per-cell and marginal plots such as an
  empirical distribution on the diagonal or quantile dots beside paired data.

### Fixed

- Picking a fitted axis in a reserved canvas slot preserves its panel and
  tick identity. Marginal dots and rug marks follow the measurement axis
  of the panel where they are drawn.
- Violin sticks meet the visible outline after axis transformation. Open
  breaks hide the corresponding parts of a waterfall or beeswarm while
  preserving the contributing rows.

## 0.7.0 — 2026-12-22

### Migration from 0.6

- Color keys use the field name and unit. Unnamed Python color vectors and
  plain heatmap grids omit placeholder titles. `NumericValues.measured` now
  defaults to an empty name; pass `name=` to identify the measurement.
  Python `color_label(None)` frees the title row; `color_label("")` keeps
  one blank line. A later string or `Text` restores the heading.

- A single heatmap now matches its colorbar to the cell array. Set
  `GradientLengths.heatmap_fraction` to `None` for compact sizing. Adjust
  `thickness` separately from ordinary legend keys. To hide the new tick
  marks, set `LegendTheme.colorbar_tick_direction` to `None`. Automatic
  continuous labels adapt to the available length; set positions or an
  exact count on `ContinuousColorScale` for a fixed set.
- Set `recipe_version = "0.7.0"`, use the [0.7 schema](specs/recipe-0.7.0.schema.json)
  and run `lichtung-plot check figure.toml`. Review any units previously
  attached as text to a color channel or secondary axis. Use a scientific
  unit for a measurement and `NumericUnit` for literal formatting.
- In Rust, `ColorChannel::unit` and `result_unit` on `AxisOptions` and
  `SecondaryAxis` now return `Result`. Use `?` to handle invalid declarations.
  Unit queries return `Unit` references; use `expression()` for the author’s
  spelling. Read secondary-axis settings with `get_transform()` and
  `get_result_unit()`. In Python use `.expression` on a returned `Unit`.
- Arrow, Parquet and Astropy integer columns now report a data error if a
  plotted value would lose precision in binary64. For example, `2**53 + 1`
  remains valid as a row ID or table cell. To plot small changes in a large
  counter, subtract an integer origin before converting to floating point.
- For constant responses, R² is undefined. Rust `ols`, `ols_with_operation`
  and `FitDiagnostics::r_squared()` now use `Option<f64>` for this value;
  Python returns `None`. The coefficients and predictions remain available.
- Code that enumerates bar input modes should handle `estimates_with_intervals`.
  Use this mode for an interval that can exclude the estimate. The original
  error-bar mode still requires the interval to contain it.
- Rust frame `duration()` and `VideoTiming::source_duration` now return
  `FrameDuration`. Existing `std::time::Duration` inputs still work. Use
  `to_duration()?` or `as_nanos()?` for an exact whole-nanosecond result.
  Python's `duration_fraction` preserves every hold. Reading `duration_ns`
  raises `DataError` for fractional nanoseconds.
- A Python date query can return `lichtung_plot.data.Date` outside years
  1–9999. Dates within that range still come back as `datetime.date`.

### Added

- Keep measurements in their original units and choose how to display them.
  Set a fixed target, choose a prefix from the data or visible window, or
  supply a `Quantity` for a limit. Reuse measurements across secondary
  axes, scales, tables, panels, recipes and finite frame sequences.
- Convert ratios and levels with explicit references, distinguish temperature
  points from differences, and select physical relations such as vacuum
  wavelength to frequency. Propagate uncertainties and densities. The
  [spectrum example](crates/lichtung-plot/examples/spectral_density.rs)
  shows why a finite band and a point sample use different conversions.
- Inspect units on computed fields, preserve the reference for a fitted
  kernel bandwidth and keep the original calculation when rebinding sample
  recipes. For example, 10 mm bins still span 1 cm after switching to a
  column measured in centimetres.
- Use measured `ndarray` views, Polars columns and typed SI values from
  `uom` with the `lichtung-plot-ndarray` feature `uom`.
- Mark a measured position with `Quantity` coordinates or add a local
  `scale_bar`. A frozen projection uses the receiving panel's units and
  physical conversion rules. Linked panels can share a physical range
  while retaining different local units and ticks.
- Bind Pint or Astropy quantities, Pint-Pandas columns and PyArrow arrays
  and tables. The [Python reference](bindings/python/REFERENCE.md#bind-measurements-and-arrow-columns)
  lists the supported versions and explains how to preserve masks and units.
- Select CSV and TSV column types and null tokens by header or position,
  including negative indices in a file without a header.
- Read a versioned `org.lichtung.plot.unit` field from Parquet. Use
  `Unit::to_arrow_metadata()` to preserve local definitions and logarithmic
  references. CF temperatures retain an unspecified role if the producer
  did not distinguish readings from differences.
- Specify an exact frame hold such as `1/30s` or a video rate such as
  `30000/1001` in a recipe. Use `FrameDuration` and `FrameRate` in Rust,
  or `fractions.Fraction` in Python. See the
  [format-specific timing rules](docs/en/src/sections/output.md).
- Select the weekday and starting week for calendar ticks. Choose how
  repeated or missing local times are treated. Interpret supported CF
  elapsed times relative to their recorded epoch.
- Embed text from variable TrueType and CFF2 fonts in PDF. The renderer
  retains source text for shaped clusters and assembled math symbols.
  Outlines remain the default. See the [reader comparison](crates/lichtung-plot/tests/output/pdf/extraction.md)
  for differences in Arabic ligatures, line breaks and degree signs.
- Adjust `Theme` for paper, screen, presentations or posters with `for_reading`.
  Check the frozen figure at a target width with `Output.publication_report`
  in Python or `Output::publication_report` in Rust (preset default whole-page
  sampling density: 450 DPI for Nature/CHI, 300 DPI for Science/custom; local
  and static coverage across `text_contrast`, `mark_contrast`, `mark_visibility`,
  `color_scale`, `color_separation` and `guide_match`). Use `lichtung-plot
  publication-report response.toml --preset nature --columns 1` to inspect a
  recipe without publishing its images. The
  [reading sizes example](bindings/python/examples/reading_sizes.py) compares
  six layouts and shows what happens when a two-column figure is reduced.
- Set major and minor tick directions independently on each axis. Use
  `outward`, `inward` or `both` in Python and recipes.
- Distinguish groups with 12 built-in point shapes, with 11 optically balanced
  shapes in the automatic auxiliary cycle (filled circles, squares, diamonds
  and upward triangles, open `plus`/`cross`/`asterisk` strokes, and
  `hollow_circle`/`hollow_square`/`hollow_triangle_up`/`hollow_diamond`
  outlines), alongside downward triangles and custom paths. Use
  `LegendSpacing.section_gap` to separate sets of keys, and style panel
  identifiers with `panel_tag`.
- Accept direct values via Rust `From`/`Into` on wrapper and `Option` setters
  across the core, ndarray and Polars crates, and ergonomic Python shorthand
  unions (`Color | OpaqueColor | str`, `NumericFormat | str | None`,
  `QualitativePalette` or `CategoricalColorMap` directly in
  `categorical_color_scale`, `SequentialGradient` directly in
  `continuous_color_scale` and `PixelData.scalar`, `(min, max)` tuple
  `ColorDomain`, `str` in `Table.column_position_unit`, and
  `QualitativePalette.named_ids()`).

### Changed

- Automatic sequential, diverging, cyclic and categorical color scales are
  selected for their mounted role and resolved panel surface, with opaque
  default primary points (`alpha = 1.0`) and adaptive backdrop-colored point
  outlines, paired line-and-band colors, automatic unused auxiliary point
  shapes (11 interleaved topologies), line patterns (4) and low-frequency
  bar hatches (6) with inset separator borders when grayscale or CVD
  separation is close, same-auxiliary-slot lightness stratification at high
  cardinality, and single-accent default colors for position-encoded bars.
  Explicitly supplied gradients, palettes, alphas and overrides are preserved.
- Automatic heatmap sizing accounts for each visible column label and
  for rotated row labels. Fixed widths still require distinguishable labels.
- Rotated legend titles use their projected width. Combined color keys
  preserve uneven bin widths, including narrow intervals.
- Forest and coefficient plots now use a dashed gray reference line
  (`#808080`). Explicit reference-line styles take precedence.
- Publication, Nature, Science and CHI have updated typography and styling.
  Ordinary, grouped and stacked bars, histogram bins, waterfall bars and their
  legend keys omit outlines by default.
  Titles and subtitles center on the plot frame when space permits.
- Legend symbols align with the first line of text. Longer line samples show
  dash patterns. Default point keys are opaque; explicit colors with alpha
  and data mappings retain their transparency. An empty frame marks a fully
  transparent sample in an automatic opacity legend.
- Legend titles center over their sections by default. Categorical and
  multi-component color headings now honor title alignment and visibility.
  Horizontal entries
  keep symbols closer to their labels, and adjacent size and color scales
  use the same font-relative section gap as other legends.

### Fixed

- Automatic tick rotation now works on generated numeric axes. Labels with
  individual units follow the same angle as the rest of the tick group.
- Automatic numeric ticks avoid frame corners even with explicit limits,
  a target count or a maximum count. Decimal labels retain the precision of
  the grid, including quarter steps such as 1.25 and 1.75.
- Tick labels stay centered on their marks, including endpoints and dates.
  Built-in major tick formats keep repeated units with their values by default.
- Heatmap highlights stay inside their cells. Scale bars leave room for the
  entire label, and channel legends reserve space for their actual symbols
  and text.
- Least-squares fits retain variation between adjacent floating-point
  responses. Exact straight lines have zero residuals even at extreme
  scales, and small nonzero residuals still contribute to confidence bands.
- Kernel density estimation now preserves the scale of small nonconstant
  samples. Automatic bar ranges include the estimate even when both
  interval endpoints lie on the same side of it.
- Calendar ticks handle repeated hours and skipped dates. Symmetric log
  scales reject bases at or below one; ordinary logarithmic color scales
  also support positive bases below one.
- Natural page sizing accounts for wrapped axis titles. WebP and TIFF
  honor an explicit background matte, and JPEG 2000 records resolution
  in both capture and display metadata.
- Automatic unit and factor exponents now typeset with structured superscript
  runs (`TextRun::Superscript`) and canonical Unicode `alt_text`, avoiding
  missing `U+2070`–`U+207B` glyphs on fonts such as Arial and Helvetica.
  Local tick alignment now quantizes consistently, and post-estimate gutter
  updates retain monotonic four-side axis endpoint envelopes.

## 0.6.0 — 2026-12-20

### Breaking changes

- Update existing 0.5.0 recipes to `recipe_version = "0.6.0"` and use
  `specs/recipe-0.6.0.schema.json` for editor validation. Run
  `lichtung-plot check figure.toml` to check the updated file.
- Building the Rust core, CLI or Python package from source now requires
  C11 and C++17 compilers, CMake 3.24 or newer, a compatible build tool,
  and Perl 5. The prebuilt wheels and CLI include the encoders. See
  [source builds and video distribution](docs/codec-distribution.md)
  for platform requirements and the OpenH264 licensing notes.
- Element tiles now reject visible content that would be lost, including
  embedded images, live text and child clips. For an image cell, use
  `Paint::tile_image` in Rust, pass an `ImageAsset` to `Paint.tile` in Python,
  or set `asset` directly on the tile in a recipe.

### Added

- Export a figure as PDF, PostScript, EPS, PGF or PiCTeX. Keep the exact
  paper dimensions, crop and padding when changing formats. Use outlined
  text by default in PDF, or request embedded, searchable text for supported
  fonts and scripts. Add document metadata, bookmarks, descriptions and
  structural tags to a PDF.
- Choose vector-only delivery to detect bitmap content before writing.
  Mixed output keeps vector marks and samples deferred fields locally at
  300 DPI by default. Set `raster_dpi` to change that resolution. A PGF
  bundle packages `figure.pgf` with its image resources in one ZIP.
- Export compressed SVG (`svgz`), JPEG, WebP, TIFF, GIF, AVIF, JPEG 2000
  (`jp2`), BMP, PPM, SGI, raw RGBA, PSD, EMF, WMF and PICT. Choose a merged
  PSD or retain editable visibility for pixel layers and groups.
- Collect figures with `Pages` to write a report, a multipage TIFF or
  an untimed AVIF image collection with a chosen cover. Each occurrence
  captures its source when added. Keep repeats, replace a page by name or
  index, or publish separate images with a ZIP manifest.
- Give each figure a display duration in `Frames`. Share axis ranges and
  align panels across configurations, or replay already rendered outputs.
  Export APNG, animated GIF, WebP or AVIF, and silent MP4, WebM, MKV or MOV.
  Keep the original timing or request a fixed video frame rate.
- Share a static figure as a self-contained HTML document, or a finite
  sequence as an offline player with pause, seek and replay controls.
  Notebook display chooses SVG or PNG from one rendering.
- Store page and frame collections, named occurrences, layout targets and
  device settings in recipes. The CLI and Python `Recipe.run` accept
  `pages` and `animation` actions alongside `image` and `layout`.
- Inspect frozen paint order and resources with `publication_page()`,
  and send a job to a caller-supplied device. Inspect stream progress or
  which files were written when a delivery fails.
- Review sampled palettes with color-vision simulations, perceptual
  distances and contrast checks. Preview a simulation on a frozen figure.
- In Python, pass `name=` to `Canvas.panel` or `Canvas.reserve` when
  addressing a grid cell by row and column. `name_panel` remains available
  for cells that already exist.

## 0.5.0 — 2026-12-19

### Breaking changes

- Advance the native recipe grammar and JSON Schema to `recipe_version = "0.5.0"`
  (`specs/recipe-0.5.0.schema.json`). Update existing `0.4.0` declarations'
  `recipe_version` to `"0.5.0"`.
- Replace `FacetCell.get_single()` and `get_grid()` with the `single_level`
  and `grid_levels` properties in Python, or `single_level()` and
  `grid_levels()` in Rust. Each level is a `FacetKey`; use `get_raw()` for
  its original key. A pair passed to `facet` selects a row and column.
  Use `FacetCell.single(pair)` (Rust: `FacetCell::single(pair)`) when the
  pair itself is one key.

### Added

- Compose immutable `Text` runs, paired scripts and native formulas, or
  import mathtext, Presentation MathML, Markdown and HTML explicitly.
  Measure local lines, baselines and ink with `Text::measure()` (Python:
  `Text.measure()`). Fractions, roots, accents and stretchable delimiters
  use installed fonts. Align equations and matrix cells, and let long
  formulas wrap at `\allowbreak` or selected outer operators with `MathBreaks`
  (Python: `math_breaks`). Set `MathDirection` (Python: `math_direction`)
  independently of paragraph direction. Plain strings remain literal.
- Use rich text and formulas in Plot and Canvas titles, subtitles and
  captions, Canvas headers and row titles, both fields of a TextPanel, and
  primary, secondary and floating axis titles. Guide titles and layer
  legend labels also retain their run styles and descriptions.
- Use rich panel notes, messages on fully missing Heatmap rows and
  Waterfall total names. The formatted total stays outside the name's
  scripts and description.
- Put a formula in a common numeric explanation, including one returned by
  a set formatter. Individual formatted labels remain literal.
- Pair exact positions with `Text` in `x_ticks` and `y_ticks`, including
  timestamps a nanosecond apart. Existing `AxisTick` strings stay literal.
- Place, edit and extract rich text elements. Formula rules participate in
  picking and stay with the glyphs in frozen fragments.
  Preserve-text SVG keeps selectable tokens where representable
  and identifies any glyph assembly that requires outlined SVG or PNG.
- Opt into `TimeFormat::concise()` (Python: `TimeFormat.concise()`) for
  generated date and instant ticks. Share date and zone context in a measured
  axis note, localize labels with a supported BCP 47 tag, and customize
  ordinary, boundary and context patterns from years to fractional seconds.
  Portable recipes retain the policy. Existing defaults and handwritten tick
  labels are unchanged.
- Nest canvases, reserve slots and place items across grid cells or freely
  within a panel. Size tracks by content, fixed lengths, weights, bounds or
  aspect ratio. Align plot areas, allocated boxes or first text baselines.
- Place axes, tick bands, grids, legends and color bars independently.
  Borrow a panel's scale for a second axis or grid. Share a range across
  panels and optionally synchronize ticks and formatting.
- Anchor insets and annotations to panel rectangles or data coordinates.
  Inspect the final composition with `render_for_picking()`; each placed
  copy has its own `placement_index`.
- Combine plots by original key with `facet_series`, or use `facet_map`
  to draw each panel from its own observations. Select panels by key,
  edit them together, and compute subtotals and totals from the source
  rows. `FacetMargin.total()` in Python and `FacetMargin::total()` in Rust
  distinguish a total from a category named `"all"`.
- Choose separate row and column variables for a rectangular Matrix,
  omit the upper triangle with `corner`, and override individual pairs.
  Customize the joint plot and both margins of a Marginal plot while
  keeping their measurement axes aligned.
- Add a `Table` from typed columns or hand-written rows. Span cells, keep
  missing cells distinct from empty strings, and inspect the original row
  and field when picking a cell. Align table columns with a plot or mount a
  table beside it.
- Name panels in a mosaic, add automatic panel tags, collect repeated
  axes and titles, and link a zoomed panel to its source. Connect two
  projected positions, frame or repel labels, and position significance
  brackets using the supplied comparisons.
- Place a measured `FormulaBox` among text runs. The optional `LocalLatex`
  workflow uses caller-provided Tectonic 0.15.0, cached resources and
  Ghostscript 10. Lay out text along a path and extract its drawn outlines.
- Rebuild nested layouts, independent components and mapped panel edits
  from Full recipes. Apply a compatible Style while keeping the recipient's
  data and layout, or save a Canvas Layout with slots to fill later.
  Full recipes preserve explicit and default themes separately. During
  preparation a child without an explicit theme inherits its actual parent's
  effective theme before considering its own default.
- In a composition recipe, select a drawn fragment again after rebinding
  its source, or supply an already frozen fragment. A placement can borrow
  its scientific projection from a different frozen panel while keeping its
  target on the base figure.

## 0.4.1 — 2026-12-10

### Fixed

- Depend on serde 1.0.230. The 0.4.0 crates required exactly serde 1.0.229,
  which upstream has since yanked, so new Rust projects could not resolve
  `lichtung-plot` 0.4.0 or its adapters. Rendering, recipes and APIs are
  unchanged; the 0.4.0 Python distributions were not affected.

## 0.4.0 — 2026-12-10

### Added

- Select and read an actual numeric format using `NumericTarget` /
  `numeric_format(..., target=...)`. The specialized setters use the same
  format slots; clearing with None restores the role's native default.
- Configure Heatmap cell-value and Coefficient estimate-label visibility
  independently of their numeric format. A hidden label retains its override.
- Configure numeric guide formatting independently for point, line, and fill
  opacity channels via `point_alpha_label_format`, `line_alpha_label_format`,
  `fill_alpha_label_format`, and matching `NumericTarget` variants, including
  shared-guide policy equality, measured explanations, and portable recipe/style
  round-trips.
- Format the generated ticks of both Matrix axes for one original variable key,
  including natural-size track minimum and gutter accounting. Read, clear and
  transfer each policy independently through Rust, the adapters, Python and
  portable recipes.
- Add precision temporal axis support (`DateValues`, `TimeValues`,
  `DurationValues`, `Timestamp`, `TimeZone`, `LocalTimestamp`, `AxisValue`,
  `AxisBound`, `AxisWindow`, `TimeFormat`, `TimeTicks`, `TimeTickContext`,
  `CalendarUnit`) with exact integer-difference projection, IANA/fixed-offset
  timezone and DST fold/gap validation, calendar/elapsed/callback tick
  generation, exact temporal shared `range_group` reconciliation, native
  Polars/ndarray/Python admissions (rejecting naive datetimes), and typed
  recipe/schema round-trips.
- Add continuous nonlinear axis scales (`AxisScale::Log`, `SymLog`, `Asinh`,
  `Logit`, `Function`), visual axis reversal (`x_reversed`, `y_reversed`),
  open-interval axis breaks (`AxisInterval`, `x_breaks`, `y_breaks`) with spine
  slash marks and polyline/guide splitting, minor ticks (`MinorTicks`,
  `x_minor_ticks`, `y_minor_ticks`, `x_minor_tick_format`, `y_minor_tick_format`,
  `NumericTarget::X_MINOR_TICK` / `Y_MINOR_TICK`), aspect ratio constraints
  (`Aspect::Auto`, `Equal`, `Ratio`), and infinite reference lines & shaded
  reference bands (`GuideSpec::line`, `x_band`, `y_band`, `LineSpace::Data` /
  `Projected`, `GuideRangeEffect`, overflow-safe exact clipping, facet targeting
  and `target="all"` broadcast). Replaced `Forest::scale` / `plot.axis_scale`
  with unified `x_scale` / `[plot.axes.x].scale` across Rust, adapters, Python,
  and recipes.
- Add secondary axes (`AxisSide::{Bottom, Left, Top, Right}`, `AxisRef::secondary`,
  `UnitTransform::{Affine, Reciprocal, Function}`, `AxisOptions`,
  `SecondaryAxis::{converted, independent}`), joint 2D coordinates (`Domain2D`,
  `Inverse2D` 5-outcome inversion, `CoordinateFrame`, `Coordinates::{cartesian,
  affine, curvilinear, curvilinear_forward_only, custom, triangulated}`,
  `CoordinateGrid` overlays, `FloatingAxis` with break splitting & normal ticks,
  `Plot::scatter_points`), multi-scale sharing & channels (`Canvas::range_group_with`
  supporting `X`, `Y`, and `Secondary` with `RangeShare::{Domain, Ticks}`,
  `ScaleChannel` non-`str` enum, `ScaleRef`, `ScaleShare::{Full, Domain}`,
  `scale_group`, `SizeScale` / `point_size`, `WidthScale` / `line_width`,
  `ColorChannel` / `point_color` with rendered bubble/width/colorbar guides),
  and owner-addressed `NumericTarget` variants (`secondary_tick`,
  `secondary_minor_tick`, `floating_tick`, `floating_minor_tick`,
  `point_size_label`, `line_width_label`, `color_label` with `owner=ScaleRef`).
- Add general 2D `Drawing`, `Layer`, `Element`, `Path2D`, `Polygon`,
  `MultiPolygon`, `Geometry2D`, and `PixelData` (`scalar` with `rgba`/`values`
  interpolation stage and `rgba8`), compound `Paint` (solid, linear/radial
  gradients, hatch and tile patterns), custom vector `Stroke` & `PointShape`,
  W3C blend modes and isolated group compositing opacity, pass-major
  `PathEffect` stacks, mixed coordinate `Transform2D` (adaptive nonlinear
  subdivision, `before`/`after` affines, secondary-axis routing), directed
  multi-turn arcs (`Path2D::arc` / `Element::arc`), curved connections
  (`CurveShape` / `Element::curve`), `Plot::into_drawing` / `as_drawing()`, and
  operation-memoized `Element::custom` per-row and per-group hooks.
- Add the typed scientific object model (`ElementRole`, `ElementRef` with birth
  identity, `ElementSelection`, `MemberKey`, `ElementInfo`, 53-field
  `ElementProperties` with strict non-`str` enums and zero `**kwargs`),
  atomic batch editing (`edit_elements`, `replace_element`, `move_element`,
  `remove_element`), GC-safe closed-environment declaration readback
  (`read_element`), and same-frame hit testing (`render_for_picking()` /
  `PickFrame`).
- Add raw-key targeted overlays (`overlay`, `add_with`, `ViewTarget`, literal
  `facet="all"` vs `target="all"` broadcast, `split` resolved strictly from the
  overlaid source's own data, `axis_in`, independent secondary-axis
  auto-creation/reuse and atomic rejection of converted secondary axes), direct
  placement of `Element`, `Layer`, geometry, `DrawnElement`, and adapter
  `LayerAdapter` values across `add`, `Canvas::panel`, and `Output::compose`,
  frozen `DrawnElement` extraction (`output.drawn_element(...)` including
  `row_id`/`row_slot`/`group`/`member` sub-member selection, and
  `select_drawn(DrawnSelector)` forwarded on `Output`, `Composite`, and Python
  `lichtung_plot.elements.DrawnSelector` with `side`/`axis`/`element_path`/
  selection narrowing, exact clipped ink bounds, known-empty zero-size fragments
  that do not expand the canvas, and isolated blended-group single-child
  fidelity checks), and acyclic composition recipe DAGs (`[sources.<name>]`,
  `drawn = { source, selector }`, and direct `frozen = { binding }` bindings).
- Add color spaces (`ColorSpace` covering `srgb`, `srgb_linear`, `hsl`, `hsv`,
  `hsluv`, `oklab`, `oklch`, D50 Bradford `cielab`/`cielch`, and `display_p3`),
  `HueDirection`, `GamutPolicy` (`reduce_chroma`, `clip_rgb`, `error`), vetted
  static namespaced named color catalogs (`css:` 148 W3C CSS Color 4, `xkcd:`
  949 CC0 1.0, `crayon:` 120 Seaborn 0.13.2 BSD-3-Clause; strict namespace
  lookup with no cross-catalog fallback), premultiplied-alpha mixing, HLS
  `desaturate`/`saturate`, palette and gradient generators/transforms (`hls`,
  `husl`, `named`, `sample`, `light`, `dark`, `blend`, `cubehelix`,
  `from_hues`, `at`, `reversed`, `truncated` preserving interior stops and
  returning `SequentialGradient` for off-center diverging slices, `concat`),
  scalar `Normalization` (`linear`, `log` rejecting non-positive inputs rather
  than coercing to `under`, `symlog`, `asinh`, `power`, `two_slope`,
  `control_points`, `cyclic`, `binned`, and non-portable `function`),
  `ColorExtremes` (`under`/`over`/`missing`), and multi-component
  `ComponentColorScale` (`table` with `[ny, nx, 3|4]` row-major LUTs,
  `cells` and single-pass working-space `bilinear` sampling without intermediate
  RGB8 rounding, and square/circular radial clamping without prior square
  clamping; `combine` with `srgb_add`/`srgb_sub` and exact float alpha
  products), adaptive SVG `<linearGradient>` stop subdivision (`<= 0.5/255`
  RGB8 error) for non-sRGB and composite (`truncated`/`concat`) gradients,
  discrete `binned` colorbar quads with full boundary ticks and `under`/`over`
  caps across `Heatmap`, `Beeswarm`, and `Scatter`, wired across
  `ColorChannel::components` (portable recipe inline table `values = { c0, ... }`),
  `PixelData::components` (rejecting transposed/mismatched grid shapes), joint
  valid-tuple auto-domain training, both Rust adapters (`elements::LayerAdapter`,
  `elements::pixel_data_components`, `PlotAdapter` channel forwarding), Python
  bindings/stubs (with GC-safe projection-only frozen roots, `Normalization`/
  `ComponentColorScale` parameter readback, and `DataValue::axis` temporal
  readback), portable `0.4.0` recipes/schema, and 2D square/circle + 3+ component
  multi-bar guides with independent `ScaleRef::component(i)` formatting.

### Breaking changes

- Replace `HeatmapAnnotations::Values(f)` with
  `annotations(true).cell_value_format(f)` in Rust. Python changes
  `annotations(f)` to `annotations(True).cell_value_format(f)`, and
  `annotations("hidden")` to `annotations(False)`. Migrate
  `estimate_labels(f)` to `estimate_labels(true).estimate_label_format(f)`
  (Python `True`). No explicit format is needed to show either label set.
- Recipe version 0.4.0 represents `heatmap_annotations` and
  `estimate_labels` as booleans, with format overrides in
  `cell_value_format` and `estimate_label_format`. To migrate 0.3.0
  declarations, separate the old coupled format from visibility and change
  `recipe_version` to `"0.4.0"`.

## 0.3.0 — 2026-12-06

### Added

- Canvas grid anchors can retain unique names and deliberate spanning
  reservations. Name and coordinate selectors resolve to the same scientific
  declaration. `slots()` reads the actual footprint and fill state.
- Native Plot captures from both adapters and TextPanel values can be placed
  directly with `panel`; Python prose uses `panel(row, column, title=..., body=...)`.
- `range_group` accepts both named and numeric anchors for horizontal domain
  sharing. Rust uses `coordinates::AxisRef::X`; `AxisRef` also replaces
  `CoordinateAxis` in the existing numeric and tick callback APIs.
- Frozen `LayoutReport` values expose native allocations, grid occupancy,
  plotting regions, and actual closed paint batches and adjacent references.
  `RectRef` resolves semantic rectangles against the same accepted layout.
- Canvas panels accept local images, owned `ImageAsset` values and frozen
  `Output` values. Fixed frames and object-fit/position use the actual grid
  allocation. SVG drawing dependencies are sealed locally; embedded PNG
  samples retain their source color declarations and alpha. Frozen native
  content keeps its original glyphs, clipping and selectable text.
- Compose sealed images, native figures and frozen outputs by CSS points,
  actual layout rectangles, reserved slots or closed native paint boundaries.
  Composite chains retain their first coordinate origin and prior clipping;
  Canvas can borrow a spanning reservation without filling the grid slot.
- Publish SVG and PNG through `save_with`, immutable encoded bytes, or
  caller-owned binary streams. Read immutable sRGB pixel buffers and fill
  checked caller-owned pixel storage, including row padding and signed stride.
- Select a publication rectangle, a native layout reference or actual tight
  content bounds, with absolute or root-layout padding. SVG, PNG, streams
  and pixels share the framing and structural-paper/matte policies.
- Capture and restore complete independent Theme declarations through native
  TOML Recipe objects, retaining exact spacing, opacity and font selections.
- Capture editable plot recipes with original input modes, named local or
  in-memory bindings, dynamic column selections, and actual row/cell and
  generated-dimension relationships. Recipes retain native scientific,
  formatting, annotation and visual declarations.
- Complete, style-only and fillable-layout recipes restore actual scientific
  declarations, appearance inheritance and named Canvas footprints. Style
  transfer is transactional and retains target data, prose and scientific
  calculations. Composition plans retain their actual base and ordered steps.
- All 25 plot families support native Recipe reconstruction. Read CSV, TSV,
  JSON, NPY, NPZ and Parquet directly through the ordinary core installation.
  Preserve exact original keys, including generated-column integer selectors,
  row/cell relationships, logical column order and independent supply domains.
- Reuse named definitions with explicit binding maps; inspect and edit actual
  role requirements and default sources. Check local declarations and data,
  or run the image or native-layout action with call-local destinations.
- Generate the published JSON Schema and 72 commented task templates from the
  native declaration grammar. The command `lichtung-plot` shares fonts list/check,
  composite, run, template and check with the Python installation.
- Add the `lichtung-plot-cli` library and executable package, ordinary Python
  console entry point, and build and acceptance tooling for independent command
  archives on the three target platforms.
- Provide peer English and Simplified Chinese root READMEs with shared
  outlined SVG examples from the executable gallery.

### Breaking changes

- Remove the operation-wide `work_limit` and `memory_limit_bytes` parameters in
  Rust and Python, along with their cumulative accounting and diagnostic resource
  variants. Operations retain cancellation, fallible storage, concrete device
  and scientific limits, and the same atomic publication lifecycle.
  Remove these two arguments at call sites; retain the cancellation token and
  handle actual scientific or device errors when an operation cannot complete.
- Replace Rust `CoordinateAxis` with `AxisRef` for numeric/tick callbacks
  and shared horizontal-domain declarations. For example, use
  `coordinates::AxisRef::X`. Python callback contexts retain their
  existing `"x"` and `"y"` values.

### Fixed

- Raster capacity limits apply to actual target samples and decoded raster
  resources, rather than rejecting large vector roots before downsampling.

- Default unanchored automatic numeric ticks use the actual frame and tick
  geometry to avoid the visible corners without changing the display domain.
  Labels and grid lines follow the same eligible tick positions. Configured
  ranges, anchored baselines and explicit tick sources retain endpoint semantics.
- Resolve a captured label alias only for its actual original key and source
  display name. Native I/O errors retain the actual adopted input path and
  original OS error code; encoding failure preserves the target before path access.

## 0.2.0 — 2026-12-05

### Fixed

- Python `inspect.signature(TextEllipsis)` now reports the actual Unicode
  marker and one-line defaults.
- Both Rust adapters expose native preflight, label and facet queries, and
  supplied Raincloud hue title customization without ending source lookup.
- Natural facet, Matrix and estimate-family sizing includes measured gutters,
  mark-panel clearance and unavailable-row text.
- Exact duplicate pandas labels report matching original column positions.
  Member-address errors preserve arbitrary-size and negative integers.
- Replacing a plot or Canvas label policy retains captured display projections.
  Direct native Scatter columns retain their original source and field.
- Bootstrap cell streams and sampling-unit ordering use complete original keys,
  independent of display aliases or private renderer projections.
- Natural-height plots, facets and Canvas panels share a measured horizontal
  axis envelope, avoiding cyclic height and tick-gutter assignments.
- Original pandas captures revalidate all bound fields before committing.
  Scientific and supplemental bindings preserve actual category, series,
  facet and member identities across independent captures and native readback.
- PNG sizing and opacity composition preserve binary64 operands, including
  neighboring values on opposite sides of a raster or alpha rounding tie.
- Scientific density profiles retain distinct representable nodes and actual
  normalizing values. Independently requested regional results prepare only
  the selected scientific region and the groups required by its normalization.
- Native font checks and generic family selection retain the actual host
  preferences and discovered source identities.
- Scientific budget refusals retain their data-error classification within
  independent preparation and drawing requests.
- Ordinary automatic continuous axes add margins to the actual data and mark
  extents before selecting ticks, avoiding unnecessary empty space and
  common coincident ticks at the frame corners. Explicit windows and anchored
  baselines retain their semantics.

### Changed

- Color, theme roles, and scientific alpha bindings retain finite opacity coefficients
  in [0, 1]. Rust Color and alpha setters validate these values and return Result;
  direct Rust fixed alpha values do not create a bound variable. Migrate old alpha
  bytes explicitly by dividing by 255. SVG preserves the full coefficient;
  raster composition samples the completed pixel.
- Python alpha setters accept direct values, `fixed=`, `single=`, mapping
  keywords, and `None` for reset. Use `scales.Alpha` for independent key/column/bin
  bindings and reusable native encodings. Replace Python wide-input suffix
  methods with `data.Wide.cells(values)` or `Wide.columns()`.
- Alpha readback retains original numerical and categorical sources, complete
  mapping declarations, and ordered selector/bound tables. Native owning
  value getters distinguish missing slots, signed zero and exact raw keys,
  including arbitrary-size integers and nanosecond temporal identities.
  Mapped Python alpha values retain the original bound field name and its
  source selection when selected or repeated, without exposing internal lookup
  names.
  Direct alpha coefficients also retain their original numeric source, including
  signed zero independently of the normalized opacity coefficient. Both Rust
  adapters preserve capture identity and original field positions in their
  record, rectangular, geometry and alpha bindings.
  Python wide bindings, facets, independent point layers, bands, highlights
  and opacity selectors now retain the actual foreign source selection
  through their native projections.
- Native nullable arrays retain their actual rank and element type. Exact
  date, instant and duration columns preserve calendar and nanosecond values
  independently of missing slots.
- Estimate availability retains its original Boolean or categorical
  declaration, ordered mapping and source capture.
- Original input roles, immutable layer snapshots, and source member
  relations are readable across all current native plot families and Canvas
  placements, including wide variables, supplied histogram and raincloud
  geometry, and explicit opacity bindings.
- Python supplied significance results use one attached or pairwise setter,
  with literal `facet`, per-result `split`, or paired
  `split_row`/`split_column` scope keywords. The optional independent `data`
  argument replaces the old facet/grid/from-data suffix methods.
- Reference guides and ordinary bar point layers support independent optional
  paint and dimension overrides. Finite off-window guide portions are clipped
  before projection without expanding the scientific range.
- Supplied histograms require only bin edges, heights and a declared statistic.
  KDE and rug are independently optional and retain their own source columns.
  Migrate Python `bin_density=` to `bin_height=..., bin_stat="density"`;
  Rust uses `HistogramGeometry::bins` followed by optional `kde` and `rug`.
  The authored bin statistic and supplied values cannot be re-normalized by
  sample-only options.
- Specialized Rust and Python types now live in their functional modules,
  including `coordinates`, `data`, `elements`, `formatting`, `layout`,
  `plots`, `scales`, `stats`, `style`, `text`, and `theme`.
  Rust adapters retain the same native relative paths; their own binding
  types live in `binding` and their layer/result producers in `elements`.
  Python's precise owner classes and borrowed callback-view types have
  canonical public paths, while plot construction functions remain at root.
  Rust also exposes specialized guides and output configuration modules.
- A single `style::LinePattern` serves all native stroke consumers. Migrate
  Rust `StrokePattern::LongDash` to `LinePattern::Dashed` and Python
  `"long_dash"` to `"dashed"`. The original dash lengths are preserved.
- Replace both heatmap highlight setters with `highlight_cells` on all
  frontends. Python `y_labels` now also accepts the former `row_labels`
  input modes, retaining the original rectangular axis identities.
- Built-in themes draw legends without a container background or outline, and
  heatmap cells and annotated missing rows without normal outlines. Explicit
  frames, outlines, highlights, missing keys and missing crosses stay available.
- Construct a single source-ordered path with `Plot::line_path(x, y)`,
  adapter `LinePath::new/from_data` or Python `line_path(x=..., y=...)`.
  Rust grouped paths use `line_path_grouped` and
  `LinePath::grouped/grouped_from_data`; Python retains its explicit `group=`.
  Line, LinePath and Interaction use `show_markers(bool)`.
- Beeswarm accepts category and value alone, using the theme point color.
  Rust `Plot::beeswarm_colored` and adapter `Beeswarm::colored/colored_from_data`
  select numeric colors or a complete fixed Color. Python's `color=` is
  optional. Only numeric colors train and contribute a continuous color guide.
- Plot, Canvas and both Rust adapters can freeze an Output using `render()`
  without writing a file. Python Plot and Canvas also expose `preflight()`.
- Python `svg_preserve_text(path)` becomes `svg(path, preserve_text=True)`.
  Replace `png_with_options(path, PngOptions(...))` with the corresponding
  `png(path, dpi=..., width=..., height=..., scale=..., compression=...)`
  keywords (one sizing argument at a time). Source sizing uses `scale=1`
  or `png_preview(path)`. The Rust output options remain available.
- Exact physical page requests use Rust `size_with_unit(w,h,layout::SizeUnit)`
  or Python `size(w,h,unit="mm")`. Output width/height now return `f64`
  (Python float) CSS dimensions; use `physical_size` to read the original
  request. Existing integer sizing setters retain their semantics.
  Raster sampling uses the exact original size and aspect ratio before rounding.
- Plot, Canvas and adapters retain independent explicit and construction-default
  themes. Use `theme(None)` or `default_theme(None)` to clear one slot,
  and `get_theme()` / `get_default_theme()` to inspect the authored values.
  Rust `Theme::with_context` and Python `Theme.context(theme)` capture defaults
  for new owners; rendering and copies preserve their captured configurations.

- Physical layout spacing uses one `layout::Length` (em, px or allocated
  panel short side), four-sided `Insets` and row/column `GridGap`.
  Root and external tracks use em or px. Legend padding, placement,
  axis clearance and annotation spacing consume their actual physical sides.
- Discrete, continuous and opacity guides coordinate by original field,
  category and interval identities across actual contributing layers and panels.
  Guide display aliases do not merge different original identities.
- `render_with_results()` freezes the ordinary Output together with the
  current family's actual scientific values. Independent `stat_result()`
  reads the corresponding native result without fonts or layout. Histogram
  bins, density curves, Q-Q pairs, regression fits, bar/interaction/estimate
  summaries, Waterfall changes, Boxplot summaries, Violin profiles and
  Raincloud geometry retain their actual fields, domains and source members.
  Marginal and Matrix expose the actual density regions. Supplied results do
  not invent sample counts, intervals or parameters; ordinary render need
  not retain the extra scientific member index.
- Native errors carry immutable typed diagnostics and actual context. Python
  keeps its DataError, RenderError and built-in lookup exception classes and
  preserves original application exception chains.
- Each long operation accepts cancellation and native memory/work budgets.
  Rust uses `operation::OperationOptions` and `*_with_operation`; Python
  uses `cancel=`, `memory_limit_bytes=` and `work_limit=`. A failed operation
  does not invalidate earlier frozen outputs.
- List installed font families or check actual selected family variants using
  `font_families` and `check_fonts`. Python accepts `family=` with a
  single name or an ordered list and exposes complete native support reports.


## 0.1.0

The first coordinated Rust and Python release.

### Included

- A standalone Rust renderer with 25 scientific plot families, facets, Canvas
  composition, themes, text layout and caller-supplied inferential annotations.
- Frozen rendered scenes with outlined SVG, preserve-text SVG and PNG output.
- Independent ndarray and eager Polars adapters consuming the renderer's public API.
- A typed Python package with native list/tuple, NumPy, pandas and eager Polars
  input routes, reusable Plot/Canvas owners and immutable configuration values.
- Peer English and Chinese guides with runnable synthetic examples.

### Requirements And Limits

- Rust 1.96; ordinary CPython 3.10 or newer with an `abi3-py310` extension.
  PyPy and free-threaded Python are not certified.
- Binary platforms and minimum OS/libc versions remain subject to artifact
  verification and release approval; no complete platform matrix is claimed yet.
- NumPy, pandas and Polars are optional input providers. The Python Polars bridge
  requires `polars==1.41.2` and `polars-runtime-32==1.41.2`, without PyArrow.
- Callers install fonts covering their visible text. The renderer never downloads
  fonts or assets and does not perform application inferential analysis.

Local build results do not certify unverified platforms or authorize publication.
