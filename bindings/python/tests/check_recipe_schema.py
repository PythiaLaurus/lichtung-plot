"""Check that the installed reader and the published schema agree on a selector."""

import json
import os
from pathlib import Path
import subprocess
import sys
import sysconfig
import tempfile
import tomllib

from jsonschema import Draft202012Validator

import lichtung_plot as lp
from lichtung_plot.recipe import Recipe


def verify(schema_path: Path, cli: Path):
    published = schema_path.read_text(encoding="utf-8")
    assert Recipe.schema() + "\n" == published
    schema = json.loads(published)
    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema)
    text = """\
recipe_version = "0.7.0"
[bindings.data]
path = "measurements.csv"
[plot]
kind = "line"
input.xy = {binding="data", x={key="day"}, y="rain"}
"""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "measurements.csv").write_text("day,rain\n1,3\n2,4\n", encoding="utf-8")
        path = root / "rain.toml"
        path.write_text(text, encoding="utf-8")
        validator.validate(tomllib.loads(text))
        Recipe.read(path).check()
        subprocess.run([str(cli), "check", str(path)], check=True)

        # A positional selector would silently pick rain instead of day.
        ambiguous = text.replace('key="day"', 'key="day", index=1')
        path.write_text(ambiguous, encoding="utf-8")
        assert not validator.is_valid(tomllib.loads(ambiguous))
        try:
            Recipe.read(path)
        except lp.DataError:
            pass
        else:
            raise AssertionError("native reader accepted conflicting column selectors")


if __name__ == "__main__":
    name = "lichtung-plot.exe" if os.name == "nt" else "lichtung-plot"
    cli = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(sysconfig.get_path("scripts")) / name
    verify(Path(sys.argv[1]), cli)
