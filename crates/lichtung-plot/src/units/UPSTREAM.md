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
