# User Guides

- [English guide sections](en/src/sections)
- [Chinese guide sections](zh-CN/src/sections)

These are peer editions with equivalent scope, not an original and a translation.

Each edition builds one main tutorial page, opening with real gallery images.
Click a thumbnail to reach its code walkthrough on that same page; use the
in-page contents menu for the rest. `src/index.md` assembles the authoring fragments
in `src/sections/`; those fragments are not separate tutorial pages. The
nonpublished Rust helper lives in `docs/book-helper/`, without a top-level `dev/`.

Install mdBook as an ordinary developer CLI:

```sh
cargo install mdbook --version 0.5.4 --locked
```

Install the matching wheel, NumPy, pandas, `polars==1.41.2` and
`polars-runtime-32==1.41.2` in the selected Python environment for the
full gallery. From the workspace root, cache dependencies for the offline
recipes with `cargo fetch --locked` on first use:

```sh
just book-check
LICHTUNG_PYTHON=/absolute/path/to/installed-wheel-environment/bin/python just book
```

Runnable examples need no directory argument and write to the working directory
by default. An optional argument redirects output. Gallery builds manage their
isolated output directories automatically.

Open `target/book/site/index.html`. `just book` first runs the catalog's examples
into fresh isolated directories, assembles the gallery grids and images, then
invokes official `mdbook build` for every edition. The shared visual landing page
links equally to each language's walkthroughs. The previous site is replaced only
after all editions build and their rendered anchors pass validation; old chapter
and case pages are not retained in the active site. No site is deployed.
The recipe also copies the real example sources and their shared output helper
alongside each guide. Excerpts use semantic source anchors, not another plotting program.

`just gallery` executes and assembles without building HTML. `docs/gallery.tsv`
owns case identities, owning packages, source names, required output files,
tutorial anchors/API references, showcase/reference placement and peer-language titles/descriptions;
it contains no plotting configuration. Twelve scientific workflows make all 25
families discoverable through actual figures and code. Numeric/text workflows,
both adapter examples and four Python workflows use the same execution path as
guide references without appearing as showcase cards.
The complete generated gallery stays under `target/book/`. The root and package
READMEs use selected outlined SVGs in `docs/readme-images/`. Each links to
its runnable source. Refresh the examples from a successful `just book`:

```sh
cp target/book/site/gallery/time-response/time_response.svg docs/readme-images/time-response.svg
cp target/book/site/gallery/distributions/distributions.svg docs/readme-images/distributions.svg
cp target/book/site/gallery/calibration/calibration.svg docs/readme-images/calibration.svg
cp target/book/site/gallery/ndarray/strided_heatmap.svg docs/readme-images/
cp target/book/site/gallery/polars/grouped_observations.svg docs/readme-images/
cp target/book/site/gallery/python-figures/scientific-composition.svg docs/readme-images/
```

For the command-line example, copy the [two inputs](../crates/lichtung-plot-cli/examples/response) into a fresh directory,
run the matching command there, then copy `response.svg` to `docs/readme-images/`:

```sh
lichtung-plot run response.toml
```

Generation records platform/toolchain, the lockfile and font policy. Fonts must be
preinstalled; tools never download data or fonts. A missing output fails the build
instead of reusing an earlier image. Structural checks do not prove prose equivalence.

Source downloads use `examples/<package>/...`; includes, API links and executions
use the same explicit allowlist of implemented packages. The TSV has eleven
columns, including the owning package; there is no core-only catalog fallback.
Python sources remain owned by `bindings/python/examples/`. Their examples run
with `-I -B` against an already-installed wheel selected by `LICHTUNG_PYTHON`,
not a source checkout import. Building the guide does not install that wheel or
its optional data providers. Python 3.10 or newer is required. Preserve-text SVG
and PNG downloads come from the same frozen Output as the outlined display SVG.

The scientific showcase uses synthetic or supplied illustrative data, clearly
marked in each figure and walkthrough. Its public-API theme lives beside the
examples in `crates/lichtung-plot/examples/support/gallery.rs`, not in renderer
defaults. Review actual images at full size and thumbnail scale, not just SVG syntax.
