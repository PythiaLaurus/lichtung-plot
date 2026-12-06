"""Exercise the installed wheel command through an ordinary venv and uv channels."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
if not (ROOT / "crates").is_dir():
    ROOT = ROOT.parents[1]
SMOKE = ROOT / "crates/lichtung-plot-cli/tests/accept_artifact.py"


def accept(wheel: Path) -> dict:
    uv = shutil.which("uv")
    assert uv is not None, "installation acceptance requires the pinned uv tool"
    with tempfile.TemporaryDirectory(prefix="lichtung-cli-install-") as directory:
        root = Path(directory)
        env = os.environ.copy()
        for key in ("VIRTUAL_ENV", "UV_PROJECT_ENVIRONMENT", "UV_PYTHON", "PYTHONPATH", "PYTHONHOME"):
            env.pop(key, None)
        env.update(
            UV_PYTHON_DOWNLOADS="never",
            UV_CACHE_DIR=str(root / "cache"),
            UV_TOOL_DIR=str(root / "tools"),
            UV_TOOL_BIN_DIR=str(root / "bin"),
        )
        python = sys.executable
        scripts = "Scripts" if os.name == "nt" else "bin"
        executable = "python.exe" if os.name == "nt" else "python"
        console = "lichtung-plot.exe" if os.name == "nt" else "lichtung-plot"
        base = [uv, "--no-config", "--offline"]

        def run(*args: str | Path) -> None:
            subprocess.run([*base, *map(str, args)], env=env, cwd=root, check=True)

        def providers_absent(interpreter: Path) -> None:
            subprocess.run(
                [str(interpreter), "-I", "-B", "-c",
                 'import importlib.util; '
                 'assert all(importlib.util.find_spec(n) is None for n in '
                 '("numpy", "pandas", "polars", "pyarrow")); import lichtung_plot'],
                env=env, cwd=root, check=True,
            )

        def exercise(*command: str | Path) -> dict:
            result = subprocess.check_output(
                [python, "-I", "-B", str(SMOKE), "smoke", "--", *map(str, command)],
                env=env, cwd=root, text=True,
            )
            return json.loads(result)

        venv = root / "venv"
        run("venv", "--python", python, venv)
        run("pip", "install", "--no-index", "--no-deps", "--python",
            venv / scripts / executable, wheel)
        providers_absent(venv / scripts / executable)
        installed = exercise(venv / scripts / console)

        project = root / "project"
        project.mkdir()
        (project / "pyproject.toml").write_text(
            '[project]\nname = "cli-consumer"\nversion = "0.0.0"\n'
            'requires-python = ">=3.10"\ndependencies = []\n',
            encoding="utf-8",
        )
        run("add", "--project", project, "--no-index", "--python", python, wheel)
        providers_absent(project / ".venv" / scripts / executable)
        in_project = exercise(*base, "run", "--project", project, "--no-sync", "lichtung-plot")
        assert installed == in_project, "uv project command output differs from the wheel command"

        run("tool", "install", "--no-index", "--python", python, wheel)
        providers_absent(root / "tools/lichtung-plot" / scripts / executable)
        tool = exercise(root / "bin" / console)
        assert installed == tool, "uv tool command output differs from the wheel command"

        return {
            "wheel": wheel.name,
            "python": sys.version,
            "uv": subprocess.check_output([uv, "--version"], text=True).strip(),
            "venv": installed, "uv_project": in_project, "uv_tool": tool,
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wheel", type=Path)
    args = parser.parse_args()
    print(json.dumps(accept(args.wheel.resolve()), indent=2))
