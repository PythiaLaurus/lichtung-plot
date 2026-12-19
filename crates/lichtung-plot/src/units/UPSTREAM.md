# Scientific definition sources

`definitions.json` contains a reviewed subset of the expressions in Pint
[0.26.2](https://pypi.org/project/Pint/0.26.2/) (`default_en.txt` and
`constants_en.txt`). See `pint-0.26.2/LICENSE` and `pint-0.26.2/AUTHORS`.
The `resources` section identifies both files and both notices by byte length
and SHA-256. Neither Pint nor an installed unit database is required at build
time or at runtime.

Each record identifies its original file and one-based line. `expression`,
`parameters`, `aliases` and `symbol` retain the source spelling. These are
provenance; they do not determine the accepted language of a plot.
The reviewed coefficients and exponents are derived offline in dependency
order, interpreting decimal literals as fractions, with kg as the reference
for mass. The reference value is the input multiplied by `scale` and the
product of the factors in `symbols`, then increased by `offset`. Temperature
differences omit the offset. Empty `symbols` indicates a rational relation.

Review bases:

- `SI` and `SI-accepted`: [BIPM SI Brochure, ninth edition](https://www.bipm.org/en/si-brochure-9),
  chapters 2–4. Angles, counts and information retain auxiliary exponents.
  For becquerels, the source expression supplies the scale; the physical
  dimension is inverse time and the quantity is radioactive activity.
  An instrument count rate alone does not establish activity.
- `SP811`: [NIST SP 811, Appendix B](https://www.nist.gov/pml/special-publication-811/nist-guide-si-appendix-b-conversion-factors).
  Lengths use the international yard; masses use the avoirdupois pound.
  Thermochemical and International Table calories are distinct.
- `IEC`: [binary prefixes](https://physics.nist.gov/cuu/Units/binary.html);
  one byte is eight bits. `convention` covers fractions, counts and derived
  definitions with the conventions shown in their expressions.
- `symbol`: retain π symbolically. `CODATA-2022:m_u` is the dimensionless
  coefficient of the [atomic mass constant in kilograms](https://physics.nist.gov/cgi-bin/cuu/Value?u),
  1.66053906892(52) × 10⁻²⁷. Its measured value has uncertainty. Cancelling
  the same factor on both sides of a conversion does not require evaluating it.

A dimension match alone does not imply compatible quantities. `kind` records
additional restrictions; a missing restriction cannot resolve an ambiguous
measurement role.

## Reading the reviewed definitions

`spellings` lists accepted names for each atom. Some source aliases are
ambiguous: for example, a gallon must specify a system. `delta_spellings`
lists temperature intervals separately. Each `prefix_forms` entry pairs
symbols with short prefixes and names with long ones. Binary prefixes apply
to information; the `column` class only takes milli and centi. `reserved`
prevents an ambiguous token from being interpreted as a prefix combination.
`prefix_exceptions` also blocks specific competing splits. The `family` field
describes the physical quantity; its name alone does not establish equivalence.

Four `reviewed_expression` entries supersede their original source formulas:

- The parsec is exactly 648000 au / π, per [IAU 2015 Resolution B2, note 4](https://www.iau.org/static/resolutions/IAU2015_English.pdf).
  A light-year uses the Julian year of 365.25 days at 86400 seconds per day.
  Year variants in the table are fixed durations, not calendar arithmetic.
- The conventional SI equivalents of gauss, maxwell and oersted are
  10⁻⁴ T, 10⁻⁸ Wb and 1000/(4π) A/m respectively (NIST SP 811,
  Appendix B). The source Gaussian mechanical dimensions do not establish
  SI compatibility. No material permeability is assumed.

The supporting references for the additional groups are:

- SI-derived constants use the SI definitions and exact relations. For
  example, ℏ = h/(2π). `measurements` gives [CODATA 2022](https://physics.nist.gov/cuu/Constants/)
  identities, nominal SI values and standard uncertainties for the atomic
  mass constant, electron, neutron and proton masses, Newtonian constant of
  gravitation and Rydberg constant. A `cancel_only` factor may cancel against
  the same identity, never against a coincident decimal approximation.
- Metric, pressure, mechanical power, CGS and EMU conventions use the
  specified variants in SP 811. Conventional mmHg uses 13595.1 kg/m³ and
  standard gravity; a torr is 1/760 standard atmosphere. They differ.
  The [legacy US survey foot](https://www.nist.gov/pml/us-surveyfoot) is
  1200/3937 m, separate from the international foot.
- US liquid and dry volumes, avoirdupois and grain-based masses use
  [NIST Handbook 44, Appendix C](https://www.nist.gov/pml/owm/nist-handbook-44-current-edition);
  imperial capacity uses the [Weights and Measures Act 1985, Schedule 1](https://www.legislation.gov.uk/ukpga/1985/72/schedule/1).
  The selected US liquid gallon is 231 in³, the imperial gallon 4.54609 L.
- Typographic units distinguish [CSS absolute lengths](https://www.w3.org/TR/css-values-4/#absolute-lengths)
  from TeX lengths (The TeXbook, chapter 10). A CSS pixel here means the
  absolute length 1/96 in; the renderer's device scale is independent.
- The logarithmic records identify bases, factors for each quantity role,
  and any reference. The additional voltage and airborne sound pressure
  levels specify RMS references of 1 V and 20 µPa. These relations are
  separate from linear scales and affine offsets.
