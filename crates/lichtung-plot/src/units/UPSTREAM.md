# Scientific definition sources

`definitions.json` contains a reviewed subset of the expressions in Pint
[0.26.2](https://pypi.org/project/Pint/0.26.2/) (`default_en.txt` and
`constants_en.txt`). See `pint-0.26.2/LICENSE` and `pint-0.26.2/AUTHORS`.
The `resources` section identifies both files and both notices by byte length
and SHA-256. Neither Pint nor an installed unit database is required at build
time or at runtime.

Imported records identify the original file and one-based line. `expression`,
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

## Measurement identities and conversion conditions

A recognized spelling can be used in its own unit even when a conversion
requires additional information. `dimension` retains semantic powers:
`Bd` counts modulation symbols per second; converting it to bit/s would
require an encoding. Pixels (`px`), printer dots (`dot`) and CSS lengths
(`CSS_px`) are distinct. One inch is 2.54 cm, so 254 ppi is 100 ppcm.
A printer's dpi supplies no pixel calibration. The `scientific-1` entries
`printer_dot`, `dots_per_inch`, `symbol` and `molecule` distinguish concepts
that the source omits or groups under the same spelling.

A factor listed in `contexts` represents an unresolved positive scale.
It cancels only against the same identity. For example, `ftHg_32F` and
`inHg_0C` share the same density, but `inHg_60F` requires a different
density. The source's approximate decimal values give no exact relation
to Pa. This rule also covers historical realizations, standard gas flow,
astronomical periods, X-ray lengths and heat conventions. Calendar intervals
retain their own identities. Qualified names such as `mil_6400`,
`US_beer_barrel` and `didot_2660` select specific definitions.

The `reviewed_expression` field gives the known part of a revised formula;
`symbols` retains all unresolved factors. In particular:

- Planck length retains the identity √(ℏG/c³). Planck time is that length
  divided by c. Bohr radius uses ℏ/(α mₑ c), with the CODATA 2022 identity
  for the fine-structure constant α. The atomic electric field uses the
  Hartree energy divided by elementary charge and Bohr radius.
- The conventional SI representation of the debye is 10⁻²¹/299792458 C·m.
  General electrostatic CGS expressions keep a separate charge identity.
  The explicitly named 1990 electrical units use the conventional Josephson
  and von Klitzing values 483597.9 GHz/V and 25812.807 Ω
  ([CIPM Recommendations 1 and 2, 1988](https://www.bipm.org/en/committees/ci/cipm/77-1988)).

- [FITS 4.0, p. 15](https://fits.gsfc.nasa.gov/standard40/fits_standard40aa-le.pdf)
  defines the jansky (Jy) as 10⁻²⁶ W m⁻² Hz⁻¹. Its decimal prefixes retain
  the power and inverse frequency factors of the spectral flux density.
- The parsec is exactly 648000 au / π, per [IAU 2015 Resolution B2, note 4](https://www.iau.org/static/resolutions/IAU2015_English.pdf).
  A light-year uses the Julian year of 365.25 days at 86400 seconds per day.
  The fixed Julian year is distinct from a calendar interval.
- The conventional SI equivalents of gauss, maxwell and oersted are
  10⁻⁴ T, 10⁻⁸ Wb and 1000/(4π) A/m respectively (NIST SP 811,
  Appendix B). The source Gaussian mechanical dimensions do not establish
  SI compatibility. No material permeability is assumed.

The supporting references for the additional groups are:

- SI-derived constants use the SI definitions and exact relations. For
  example, ℏ = h/(2π). `measurements` gives [CODATA 2022](https://physics.nist.gov/cuu/Constants/)
  identities, nominal SI values and standard uncertainties for the atomic
  mass constant, electron, neutron and proton masses, Newtonian constant of
  gravitation, the Rydberg constant and the fine-structure constant. A `cancel_only` factor may cancel against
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
  and any reference. `dBV` uses 1 V RMS. A sound pressure level uses
  20 log₁₀(p_rms / p_ref). The source `SPL` row provides the 20 µPa
  convention used in air. The profile also includes the 1 µPa convention
  used underwater. Specify `dB re 20 µPa` or `dB re 1 µPa`; a bare `SPL`
  supplies no reference. See [NIST SP 811, logarithmic quantities](https://nvlpubs.nist.gov/nistpubs/Legacy/SP/nistspecialpublication811e2008.pdf)
  and [NPL Good Practice Guide 133, pp. 17–18](https://eprintspublications.npl.co.uk/6121/1/mgpg133.pdf).
  The underlying pressure and averaging conditions stay fixed when the
  reference changes. Sound exposure uses a different physical quantity.

## Named conventions

- For natural gas, `US_therm` is 105480400 J and `EC_therm` is 105506000 J.
  See [NIST SP 811, Appendix B, note 24](https://nvlpubs.nist.gov/nistpubs/Legacy/SP/nistspecialpublication811e2008.pdf).
  An unqualified `therm` still needs its convention.
- `FDA_cup`, `FDA_tablespoon`, `FDA_teaspoon` and `FDA_fluid_ounce` use
  240, 15, 5 and 30 mL respectively. `FDA_ounce` is 28 g. These definitions
  apply to [US nutrition labels, 21 CFR 101.9(b)(5)(viii)](https://www.law.cornell.edu/cfr/text/21/101.9).
  US customary and imperial volumes retain their own names and values.
- [ITU-R V.574-5, §§6.6–6.7](https://www.itu.int/dms_pubrec/itu-r/rec/v/R-REC-V.574-5-201508-I!!PDF-E.pdf)
  uses `dBu` for both a voltage level and a field strength level.
  Specify `dBu_audio` (775 mV RMS) or `dBu_field` (1 µV/m). `dBµV` uses
  1 µV RMS, and `dBµW` denotes power relative to 1 µW. The voltage reference
  is the stated 0.775 V convention. A voltage alone cannot determine power
  without a relation to the load.
