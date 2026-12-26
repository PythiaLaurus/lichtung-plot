"""Require both provider-free and full installed-wheel tests on each interpreter."""

import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def check(path: Path) -> None:
    suites = list(ET.parse(path).getroot().iter("testsuite"))
    if sum(int(s.get("tests", 0)) for s in suites) <= 0:
        raise SystemExit(f"{path}: no tests collected")
    for suite in suites:
        for key in ("skipped", "failures", "errors"):
            if int(suite.get(key, 0)):
                raise SystemExit(f"{path}: {key}={suite.get(key)}")


if __name__ == "__main__":
    directory, minimum, newer = sys.argv[1:]
    for version in (minimum, newer):
        for phase in ("lifecycle", "runtime"):
            check(Path(directory) / f"{phase}-{version}.xml")
