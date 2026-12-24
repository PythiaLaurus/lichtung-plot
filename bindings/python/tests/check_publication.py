"""Check native publication in a fresh environment containing only the wheel."""

import argparse
from hashlib import sha256
from importlib.metadata import distribution
from importlib.util import find_spec
import json
import os
from pathlib import Path
from struct import unpack_from
import sys
import xml.etree.ElementTree as ET


def main():
    if not __debug__:
        raise RuntimeError("Run without -O: publication checks require assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    os.environ["PATH"] = ""
    for provider in ("numpy", "pandas", "polars", "pyarrow", "PIL"):
        assert find_spec(provider) is None, f"Use a clean wheel-only venv; found {provider}"
    import lichtung_plot as lp

    dist = distribution("lichtung-plot")
    assert Path(lp.__file__).resolve() == Path(dist.locate_file("lichtung_plot/__init__.py")).resolve()

    # No text or axes: the check can run on a host with no fonts.
    mark = lp.Element.rect(8, 8, 32, 20).transform("figure_px")
    figure = lp.Drawing().size(96, 72).add(mark.fill(lp.Color(220, 50, 25))).render()
    svg = figure.encode("svg")
    root = ET.fromstring(svg)
    assert root.tag == "{http://www.w3.org/2000/svg}svg" and len(root)
    png = figure.encode("png", width=48)
    assert png.startswith(b"\x89PNG\r\n\x1a\n") and unpack_from(">II", png, 16) == (48, 36)

    files = {}
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    for device, data in (("svg", svg), ("png", png)):
        name = "still." + device
        files[name] = dict(device=device, bytes=len(data), sha256=sha256(data).hexdigest())
        if args.output:
            (args.output / name).write_bytes(data)
    print(json.dumps(dict(
        version=dist.version, platform=sys.platform, python=sys.version,
        direct=["svg", "png"], files=files,
    )))


if __name__ == "__main__":
    main()
