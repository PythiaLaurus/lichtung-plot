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
rounded result for non-rational relations.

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

## Sources, configuration and preparation

A source declaration interprets otherwise bare inputs on its actual role.
An existing column unit takes precedence over inherited defaults. A
conflicting declaration is an error. An explicit target never supplies a
missing source. Keep per-field measurements with the original keys, slots
and validity through selection, duplication, mapping and rebinding.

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

Retain original observations, author settings, keys and validity. Convert
a private working view. Preserve the producer's calculation space and the
meaning of supplied estimates. Transform positions, intervals, differences,
areas and probability densities according to their actual roles. A change
of density variable must preserve mass. Formatting and layout consume the
resolved values. Frozen output keeps its effective units and projections
even when a later operation makes a different selection.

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

Reading and remounting retain the length, reference, corner and target.
A full recipe serializes this declaration, including a portable unit
definition when bound. Style transfer preserves the receiver's distance.
Rebuilds measure again on the receiving axes. Frozen replay retains the
measured geometry and text, and placement on a frozen projection uses
that panel's captured effective unit.
