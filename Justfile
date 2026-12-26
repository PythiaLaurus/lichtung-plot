set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

python := env_var_or_default("LICHTUNG_PYTHON", "python3")
maturin := env_var_or_default("LICHTUNG_MATURIN", "maturin")
cargo_about := env_var_or_default("LICHTUNG_CARGO_ABOUT", "cargo-about")

# Format Rust sources.
fmt:
    cargo fmt --all

# Check Rust formatting without modifying files.
fmt-check:
    cargo fmt --all -- --check

# Compile and lint every workspace member and target with warnings denied.
lint:
    cargo clippy --locked --offline --workspace --all-targets -- -D warnings

# Run every member's library, integration, and example targets (excluding doctests).
test:
    cargo test --locked --offline --workspace --all-targets

# Run public examples and compile-fail API boundaries.
test-doc:
    cargo test --locked --offline --workspace --doc

# Build API documentation with warnings denied.
docs:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --offline --workspace --no-deps

# Regenerate the published schema from the native declaration tables.
recipe-schema:
    mkdir -p target
    cargo run --locked --offline -q -p lichtung-plot --example recipe_schema > target/recipe-schema.json
    mv target/recipe-schema.json specs/recipe-0.7.0.schema.json

# Check that the published grammar is precisely the native projection.
recipe-schema-check:
    mkdir -p target
    cargo run --locked --offline -q -p lichtung-plot --example recipe_schema > target/recipe-schema.json
    cmp target/recipe-schema.json specs/recipe-0.7.0.schema.json

# Validate the same structural fixtures with the installed native reader.
recipe-schema-fixtures:
    "{{python}}" -I -B bindings/python/tests/check_recipe_schema.py specs/recipe-0.7.0.schema.json

# Verify renderer, adapter and shared command packages, excluding the Book helper.
package:
    cargo package --locked --offline -p lichtung-plot -p lichtung-plot-ndarray -p lichtung-plot-polars -p lichtung-plot-cli --allow-dirty

# Require compatible registry ranges at their locked minimum; exact only by policy.
deps-check:
    #!/usr/bin/env bash
    set -euo pipefail
    "{{python}}" -I -B - <<'PY'
    import json, subprocess, sys
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline", "--all-features"],
        check=True, capture_output=True, text=True).stdout)
    exact = meta["metadata"]["dependency-policy"]["exact"]
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    problems, used_exact = [], set()
    for name, reason in sorted(exact.items()):
        if not isinstance(reason, str) or not reason.strip():
            problems.append(f"dependency-policy.exact.{name}: rationale must be a non-empty string")
    for member in meta["workspace_members"]:
        package = packages[member]
        resolved = {}
        for dep in nodes[member]["deps"]:
            target = packages[dep["pkg"]]
            resolved.setdefault(target["name"], set()).add(target["version"].split("+")[0])
        for dep in package["dependencies"]:
            if not (dep["source"] or "").startswith("registry+"):
                continue
            where = f'{package["name"]} -> {dep["name"]} {dep["req"]}'
            versions = resolved.get(dep["name"], set())
            if len(versions) != 1:
                problems.append(f"{where}: resolved {sorted(versions)}")
                continue
            locked, = versions
            operator, minimum = dep["req"][:1], dep["req"][1:]
            if operator == "=":
                used_exact.add(dep["name"])
                if dep["name"] not in exact:
                    problems.append(f"{where}: exact requirement outside dependency-policy.exact")
            elif dep["name"] in exact:
                problems.append(f"{where}: dependency-policy.exact requires an exact pin")
            elif operator != "^":
                problems.append(f"{where}: expected a compatible (caret) range")
            if operator in ("=", "^") and minimum != locked:
                problems.append(f"{where}: minimum differs from locked {locked}")
    problems += [f"dependency-policy.exact lists unused {name}" for name in sorted(set(exact) - used_exact)]
    print("\n".join(problems) or f"dependency requirements follow the policy ({len(used_exact)} exact)")
    sys.exit(1 if problems else 0)
    PY

# Exercise the shared native command implementation.
test-cli:
    cargo test --locked --offline -p lichtung-plot-cli --test commands

# Compare physical conversions, axis placement and replacement requirements.
test-units:
    cargo test --locked --offline -p lichtung-plot --no-fail-fast --lib \
        --test lines --test recipes --test distributions --test estimates --test layout --test composition -- \
        units:: measurements:: measurement_format:: cf_time:: calendar_tests:: scale_bar:: bar_range:: \
        animation::tests::measured_ animation::tests::physical_ranges:: composites::projected_ table::alignment::tests:: table_alignment_replays_ \
        physical_pages_keep_exact_viewport height_uses_natural_width natural_columns_reserve_ \
        numeric::affine:: stats::regression:: kde_and_support_follow_ only_singletons_and_constant_ \
        normalization::tests:: logarithmic_axes_require_ reversed_log_axis_preserves_ \
        wide_temporal_projection_ calendar_keys_rebuild_across_the_full_native_year_range \
        faceted_page_requests_survive_ cf_reference_replays_ parquet_measurements_ color_log_recipe_keeps_ \
        composites::layer_axis_borrows_ composites::mixed_text_projection_

# Enable uom only on the adapter that consumes typed SI values.
test-unit-adapters:
    cargo test --locked --offline -p lichtung-plot-ndarray -p lichtung-plot-polars \
        --features lichtung-plot-ndarray/uom --test units --test table --test bar_intervals --test distribution_units

# Exercise native output and all PDF shaping cases (local DejaVu Sans and Serif 2.37).
test-output:
    just _output pdf::embedded::

# Use the host's default face for PDF matrix checks on runners without DejaVu.
test-output-portable:
    just _output embedded_text_uses_each_frozen_glyph_matrix_

_output embedded:
    cargo test --locked --offline -p lichtung-plot --lib --test output -- \
        orchestrator::artifacts:: pdf::embed:: {{embedded}} explicit_matte_reaches_ jp2_dpi_sets_ \
        rational_seconds_survive_ rational_cadence_ decimal_seconds_keep_ video_recipe_keeps_ \
        output::raster::timed::tests:: timed_avif_ offline_frames_keep_

# Exercise canonical font discovery, selection and retained-face use contracts.
test-font:
    cargo test --locked --offline -p lichtung-plot --lib font::canonical::tests::

# Build the mixed Python package with already-installed maturin and Python.
python-build:
    env -u PYO3_BUILD_EXTENSION_MODULE -u PYO3_NO_PYTHON -u PYO3_CONFIG_FILE PYO3_PYTHON="{{python}}" "{{maturin}}" build --manifest-path bindings/python/Cargo.toml --locked --offline --release --interpreter "{{python}}"

# Test an installed wheel; isolated mode excludes source-tree package imports.
python-test *args:
    "{{python}}" -I -B -m pytest -q bindings/python/tests {{args}}

# Check installed declarations and public type boundaries, without API reflection.
python-typing:
    "{{python}}" -I -B bindings/python/tests/check_typing.py

# Use the PEP 517 source producer, including its projected-lock validation.
python-sdist out="target/python-sdist":
    LICHTUNG_MATURIN="{{maturin}}" "{{python}}" -I -B bindings/python/_build_backend.py --out "{{out}}"

# Inspect an actual archive against this checkout; never install or rebuild it.
python-artifact archive platform="" output="-":
    "{{python}}" -I -B bindings/python/check_artifact.py "{{archive}}" --platform "{{platform}}" --output "{{output}}"

# Offline maintainer-only notice verification; --write explicitly regenerates.
python-notices *args:
    "{{python}}" -I -B bindings/python/third_party.py --cargo-about "{{cargo_about}}" {{args}}

# Check peer tutorial anchors, image-to-code links and executable source includes.
book-check:
    cargo run --locked --offline -p lichtung-plot-book -- check

# Execute the gallery once and assemble fresh sources/artifacts for both Books.
gallery:
    cargo run --locked --offline -p lichtung-plot-book -- gallery

# Generate the gallery and build both single-page guides with the installed mdBook.
book:
    cargo run --locked --offline -p lichtung-plot-book -- build

# Run Rust/source workspace verification; installed-wheel checks are separate.
verify: fmt-check lint deps-check test test-doc docs book-check recipe-schema-check package
