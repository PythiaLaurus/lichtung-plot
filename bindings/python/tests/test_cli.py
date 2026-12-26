"""Check that the installed entry point forwards arguments and command failures."""

import importlib.metadata
import os
import subprocess
import sysconfig
from pathlib import Path

from lichtung_plot.recipe import Recipe


def test_installed_command_and_native_template(tmp_path):
    name = "lichtung-plot.exe" if os.name == "nt" else "lichtung-plot"
    command = Path(sysconfig.get_path("scripts")) / name
    version = subprocess.check_output([command, "--version"], text=True)
    assert (
        version.strip()
        == f"lichtung-plot {importlib.metadata.version('lichtung-plot')}"
    )

    # A spaced output path must remain a single argument to the native parser.
    path = tmp_path / "line chart.toml"
    subprocess.run(
        [command, "template", "line", "--input-mode", "xy", "-o", path], check=True
    )
    assert path.read_text(encoding="utf-8") == Recipe.template("line", input_mode="xy")
    failed = subprocess.run(
        [command, "template", "line"], capture_output=True, check=False
    )
    assert failed.returncode != 0 and b"xy, wide, indexed" in failed.stderr
