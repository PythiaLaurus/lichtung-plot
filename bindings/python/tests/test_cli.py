"""The ordinary installed command uses the same native implementation."""

import importlib.metadata
import json
import os
from pathlib import Path
import struct
import subprocess
import sysconfig

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.recipe import Recipe


def command_path():
    name = "lichtung-plot.exe" if os.name == "nt" else "lichtung-plot"
    path = Path(sysconfig.get_path("scripts")) / name
    assert path.is_file(), f"installed command missing: {path}"
    return path


def invoke(*args, cwd=None, succeeds=True):
    result = subprocess.run(
        [str(command_path()), *(str(arg) for arg in args)],
        cwd=cwd, capture_output=True, check=False,
    )
    assert (result.returncode == 0) == succeeds, result.stderr.decode("utf-8", errors="replace")
    if succeeds:
        assert not result.stderr
    else:
        assert result.stderr
    return result


def test_installed_command_and_native_template(tmp_path):
    assert invoke("--version").stdout.decode().strip() == (
        f"lichtung-plot {importlib.metadata.version('lichtung-plot')}"
    )
    assert invoke("template", "line", "--input-mode", "xy").stdout.decode() == Recipe.template(
        "line", input_mode="xy"
    )
    assert b"xy, wide, indexed" in invoke("template", "line", succeeds=False).stderr
    path = tmp_path / "theme.toml"
    assert not invoke("template", "theme", "-o", path).stdout
    assert path.read_text(encoding="utf-8") == Recipe.template("theme")
    assert not invoke("check", path).stdout


def test_installed_font_reports_match_native_queries():
    text = invoke("fonts", "list").stdout.decode("utf-8").splitlines()
    listed = json.loads(invoke("fonts", "list", "--json").stdout)
    assert text == listed == lp.text.font_families()
    missing = "Lichtung nonexistent family 87457323"
    requests = [missing] + listed[:1]
    reports = json.loads(invoke("fonts", "check", *requests, "--json").stdout)
    native = lp.text.check_fonts(requests)
    assert len(reports) == len(native)
    for report, expected in zip(reports, native):
        assert report["requested"] == expected.requested
        assert report["family"] == expected.family
        assert report["discovery"] == expected.discovery
        assert report["support"] == expected.support
        assert len(report["variants"]) == len(expected.variants)
    assert b"exclusively" in invoke("fonts", "check", "--all", missing, succeeds=False).stderr


def test_installed_recipe_actions_use_the_native_report_and_actual_destination(tmp_path):
    sources = tmp_path / "sources"
    sources.mkdir()
    (sources / "data.csv").write_text("day,mean\n1,3\n2,4\n", encoding="utf-8")
    path = sources / "figure.toml"
    path.write_text("""
recipe_version="0.7.0"
[bindings.observations]
path="data.csv"
[plot]
kind="line"
input.xy={binding="observations",x="day",y="mean"}
[output]
action="image"
image="declared.svg"
""", encoding="utf-8")
    recipe = Recipe.read(path)
    assert not invoke("check", path, cwd=tmp_path).stdout
    from lichtung_plot.output import PublicationSpec

    spec = PublicationSpec.nature(1)
    native = recipe.build().render().publication_report(spec)
    cmd = ("publication-report", path, "--preset", "nature", "--columns", "1")
    printed = json.loads(invoke(*cmd, "--json", cwd=tmp_path).stdout)
    assert printed["spec"]["dpi"] == spec.dpi == 450
    assert printed["sample_width_px"] == native.sample_width_px
    assert printed["sample_height_px"] == native.sample_height_px
    local = printed["coverage"]["local_checks"]
    assert local["text_contrast"]["measured"] == native.local_coverage("text_contrast").measured
    assert local["mark_contrast"]["measured"] == native.local_coverage("mark_contrast").measured
    assert local["mark_visibility"]["measured"] == native.local_coverage("mark_visibility").measured
    assert local["color_scale"]["measured"] == native.local_coverage("color_scale").measured
    assert local["color_separation"]["measured"] == native.local_coverage("color_separation").measured
    assert local["guide_match"]["measured"] == native.local_coverage("guide_match").measured
    assert local["source_values"] == "not_performed"
    assert printed["max_pixel_contrast"] == native.max_pixel_contrast
    assert not invoke(*cmd, "--raster-width-px", 32769, succeeds=False).stdout
    report = recipe.run(action="layout")
    assert invoke("run", path, "--action", "layout", cwd=tmp_path).stdout.decode("utf-8") == (
        report.to_json() + "\n"
    )
    assert not (sources / "declared.svg").exists()
    selected = tmp_path / "selected.json"
    assert not invoke("run", path, "--action", "layout", "-o", selected).stdout
    assert selected.read_text(encoding="utf-8") == report.to_json() + "\n"
    assert not invoke("run", path, cwd=tmp_path).stdout
    output = recipe.build().render()
    assert (sources / "declared.svg").read_bytes() == output.encode("svg")
    original = path.read_bytes()
    (sources / "data.csv").unlink()
    error = invoke("check", path, succeeds=False).stderr.decode("utf-8")
    assert "plot.input.xy.x" in error and "data.csv" in error
    assert path.read_bytes() == original


def solid(width, height, color):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<rect width="{width}" height="{height}" fill="{color}"/></svg>'
    ).encode()


def test_installed_composite_preserves_order_and_flat_sampling(tmp_path):
    base = tmp_path / "base.svg"
    base.write_bytes(solid(100, 60, "white"))
    photo = tmp_path / "photo.png"
    photo.write_bytes(ImageAsset.from_svg_bytes(solid(20, 10, "red")).compose([]).encode("png"))
    label = tmp_path / "label.svg"
    label.write_bytes(solid(8, 8, "blue"))
    path = tmp_path / "assembled.png"
    assert not invoke(
        "composite", base,
        "--overlay", photo, "--box", "-20", "-10", "20", "10",
        "--fit", "cover", "--position", "bottom", "--image-rendering", "crisp-edges",
        "--overlay", label, "--at", "0", "0", "--anchor", "top_left",
        "--expand-canvas", "--png-compression", "fast", "-o", path,
    ).stdout
    comp = lp.compose(base, [
        Placement(photo, box=(-20, -10, 20, 10), fit="cover", position="bottom", image_rendering="crisp-edges"),
        Placement(label, at=(0, 0), anchor="top_left"),
    ], expand_canvas=True)
    assert path.read_bytes() == comp.encode("png", compression="fast")
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (120, 70)
    original = path.read_bytes()
    invoke("composite", base, "--overlay", photo, "--box", 0, 0, 10, 10,
           "--anchor", "center", "-o", path, succeeds=False)
    assert path.read_bytes() == original

def test_composite_pictex_rejects_visible_assets_before_install(tmp_path):
    base = tmp_path / "base.svg"
    base.write_bytes(solid(96, 72, "black"))
    target = tmp_path / "plate.tex"
    target.write_bytes(b"previous")
    args = ("composite", base, "--overlay", base, "--at", 0, 0)
    result = invoke(*args, "--pictex-mode", "color_package", "--text", "document",
                    "-o", target, succeeds=False)
    assert b"PiCTeX page 1: item" in result.stderr and b"image" in result.stderr
    assert target.read_bytes() == b"previous"
    result = invoke(*args, "--pictex-mode", "pure", "-o", tmp_path / "bad.svg", succeeds=False)
    assert b"--pictex-mode requires .tex" in result.stderr
