"""Package and consume the actual independent CLI with its native loader closure."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

try:
    import tomllib
except ModuleNotFoundError:
    import tomli as tomllib


TARGETS = (
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
)
ROOT = Path(__file__).resolve().parents[3]


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def version(root: Path) -> str:
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def clean_loader_environment() -> dict[str, str]:
    env = os.environ.copy()
    for key in tuple(env):
        if key.startswith(("LD_", "DYLD_", "PYTHON", "CARGO_")):
            env.pop(key)
    if os.name == "nt":
        system = Path(os.environ["SystemRoot"])
        env["PATH"] = os.pathsep.join(map(str, (system / "System32", system)))
    else:
        env["PATH"] = "/usr/bin:/bin"
    return env


def smoke(command: list[str], expected_version: str, env: dict[str, str] | None = None) -> dict:
    """Real command consumers, with only local source files and no provider imports."""
    with tempfile.TemporaryDirectory(prefix="lichtung-command-") as directory:
        root = Path(directory)
        sources = root / "inputs"
        sources.mkdir()

        def invoke(*args: str, succeeds: bool = True) -> bytes:
            result = subprocess.run(
                [*command, *args], cwd=root, env=env, capture_output=True, check=False,
            )
            assert (result.returncode == 0) == succeeds, (
                args, result.returncode, result.stderr.decode("utf-8", errors="replace")
            )
            if succeeds:
                assert not result.stderr
                return result.stdout
            assert result.stderr and not result.stdout
            return result.stderr

        assert invoke("--version").decode().strip() == f"lichtung-plot {expected_version}"
        families = json.loads(invoke("fonts", "list", "--json"))
        assert families and invoke("fonts", "list").decode("utf-8").splitlines() == families
        missing = "Lichtung unavailable family 28647359"
        reports = json.loads(invoke("fonts", "check", families[0], missing, "--json"))
        assert [report["requested"] for report in reports] == [families[0], missing]
        assert reports[1]["discovery"] in ("not_found", "undetermined")
        assert not invoke("template", "theme", "-o", "theme.toml")
        assert not invoke("check", "theme.toml")
        template = invoke("template", "line", "--input-mode", "xy")
        assert tomllib.loads(template.decode())["plot"]["kind"] == "line"
        assert b"xy, wide, indexed" in invoke("template", "line", succeeds=False)
        data = sources / "observations.csv"
        data.write_text("day,rain\n1,2\n2,4\n3,3\n", encoding="utf-8")
        recipe = sources / "figure.toml"
        recipe.write_text("""
recipe_version="0.7.0"
[bindings.observations]
path="observations.csv"
[plot]
kind="line"
size={width=640,height=400}
input.xy={binding="observations",x="day",y="rain"}
[output]
action="image"
image="figure.svg"
""", encoding="utf-8")
        declared = recipe.read_bytes()
        assert not invoke("check", "inputs/figure.toml")
        assert not (sources / "figure.svg").exists()
        layout = invoke("run", "inputs/figure.toml", "--action", "layout")
        report = json.loads(layout)
        assert report["viewport"]["width"] == 640
        assert report["viewport"]["height"] == 400
        assert report["paint_order"] and report["boundaries"]
        assert not invoke("run", "inputs/figure.toml", "--action", "layout", "-o", "layout.json")
        assert (root / "layout.json").read_bytes() == layout
        assert not (sources / "figure.svg").exists()
        assert not invoke("run", "inputs/figure.toml")
        svg = (sources / "figure.svg").read_bytes()
        assert svg.startswith(b"<svg") and b"<path" in svg and b"<text" not in svg
        (root / "badge.svg").write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20">'
            '<rect width="30" height="20" fill="red"/></svg>', encoding="utf-8",
        )
        assert not invoke(
            "composite", "inputs/figure.svg", "--overlay", "badge.svg",
            "--at", "-20", "-10", "--expand-canvas", "-o", "composite.png",
        )
        png = (root / "composite.png").read_bytes()
        assert png[:8] == b"\x89PNG\r\n\x1a\n"
        assert struct.unpack(">II", png[16:24]) == (660, 410)
        # Exercise native codecs with the loader environment used after relocation.
        # Use only local files and the command's own recipe reader.
        for suffix in ("avif", "jp2"):
            assert not invoke(
                "composite", "composite.png", "--overlay", "badge.svg",
                "--at", "0", "0", "-o", f"plate.{suffix}",
            )
        avif = (root / "plate.avif").read_bytes()
        assert avif[4:12] == b"ftypavif" and b"av1C" in avif
        jp2 = (root / "plate.jp2").read_bytes()
        assert jp2[:12] == b"\0\0\0\x0cjP  \r\n\x87\n" and b"jp2c\xffO" in jp2
        profiles = sources / "profiles.toml"
        profiles.write_text("""
recipe_version="0.7.0"
[bindings.observations]
path="observations.csv"
[definitions.profile.plot]
kind="line"
size={width=320,height=240}
input.xy={binding="observations",x="day",y="rain"}
[frames]
items=[{use="profile",duration="0.20s"},{use="profile",duration="0.35s"}]
[output]
action="animation"
animation="profiles.mp4"
""", encoding="utf-8")
        assert not invoke("run", "inputs/profiles.toml")
        movie = (sources / "profiles.mp4").read_bytes()
        assert movie[4:12] == b"ftypisom" and b"avcC" in movie and b"mdat" in movie
        table = movie.index(b"stts")
        assert struct.unpack_from(">I", movie, table + 8) == (2,)
        assert struct.unpack_from(">IIII", movie, table + 12) == (1, 4, 1, 7)
        fractional = profiles.read_text(encoding="utf-8").replace("0.20s", "1/30s").replace("0.35s", "1/30s")
        profiles.write_text(fractional + 'animation_options={fps="30000/1001"}\n', encoding="utf-8")
        assert not invoke("check", "inputs/profiles.toml")
        assert not invoke("run", "inputs/profiles.toml")
        exact = (sources / "profiles.mp4").read_bytes()
        assert struct.unpack_from(">I", exact, exact.index(b"mdhd") + 16) == (30000,)
        assert struct.unpack_from(">III", exact, exact.index(b"stts") + 8) == (1, 2, 1001)
        data.unlink()
        error = invoke("check", "inputs/figure.toml", succeeds=False)
        assert b"observations.csv" in error and b"plot.input.xy.x" in error
        assert recipe.read_bytes() == declared
        return {
            "font_families": len(families),
            "template_sha256": digest(template),
            "layout_sha256": digest(layout),
            "svg_sha256": digest(svg),
            "composite_sha256": digest(png),
            "composite_dimensions": [660, 410],
            "avif_sha256": digest(avif),
            "jp2_sha256": digest(jp2),
            "mp4_sha256": digest(movie),
        }


def output(*command: str | Path) -> str:
    return subprocess.check_output([str(arg) for arg in command], text=True, errors="replace")


def cxx_requirements(symbols: str) -> list[str]:
    # Match auditwheel's manylinux_2_28 x86_64 system C++ runtime policy.
    allowed = {
        "GLIBCXX_3.4", *(f"GLIBCXX_3.4.{n}" for n in range(1, 25)),
        "CXXABI_1.3", *(f"CXXABI_1.3.{n}" for n in range(1, 12)),
        "CXXABI_FLOAT128", "CXXABI_TM_1",
    }
    required = set(re.findall(r"\b(?:GLIBCXX|CXXABI)_[\w.]+", symbols))
    assert required <= allowed, sorted(required - allowed)
    return sorted(required)


def linux_closure(binary: Path) -> dict:
    assert platform.machine() == "x86_64"
    assert os.confstr("CS_GNU_LIBC_VERSION") == "glibc 2.28"
    header = output("readelf", "-Wh", binary)
    assert "ELF64" in header and "Advanced Micro Devices X86-64" in header
    dynamic = output("readelf", "-Wd", binary)
    libraries = re.findall(r"\(NEEDED\).*?\[([^]]+)\]", dynamic)
    permitted = {
        "ld-linux-x86-64.so.2", "libc.so.6", "libgcc_s.so.1", "libm.so.6",
        "libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libstdc++.so.6",
    }
    assert libraries and set(libraries) <= permitted, libraries
    assert "(RPATH)" not in dynamic and "(RUNPATH)" not in dynamic
    symbols = output("readelf", "-WV", binary)
    versions = {
        tuple(map(int, v.split(".")))
        for v in re.findall(r"GLIBC_([0-9]+(?:\.[0-9]+)+)", symbols)
    }
    assert versions and all(v[:2] <= (2, 28) for v in versions), versions
    assert "GLIBC_PRIVATE" not in symbols
    loader = subprocess.check_output(
        ["ldd", str(binary)], env=clean_loader_environment(), text=True,
    )
    assert "not found" not in loader
    resolved = re.findall(r"(/[^\s]+)\s+\(", loader)
    assert resolved and all(path.startswith(("/lib/", "/lib64/", "/usr/lib/", "/usr/lib64/"))
                            for path in resolved), loader
    return {
        "libraries": libraries, "glibc_versions": sorted(versions),
        "cxx_versions": cxx_requirements(symbols), "loader": loader,
    }


def windows_closure(binary: Path) -> dict:
    assert platform.machine().lower() == "amd64"
    assert sys.getwindowsversion().build == 20348, "independent Windows acceptance requires Server 2022"
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    installation = output(vswhere, "-latest", "-products", "*", "-requires",
                          "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                          "-property", "installationPath").strip()
    assert installation
    tool, *_ = sorted(
        Path(installation).glob("VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe"), reverse=True
    )
    headers = output(tool, "/nologo", "/headers", binary)
    assert "8664 machine (x64)" in headers
    imports = output(tool, "/nologo", "/dependents", binary)
    libraries = re.findall(r"^\s+([a-zA-Z0-9_.-]+\.dll)\s*$", imports, re.MULTILINE | re.IGNORECASE)
    assert libraries
    system = Path(os.environ["SystemRoot"]) / "System32"
    for library in libraries:
        name = library.lower()
        assert not name.startswith(
            ("msvcr", "msvcp", "vcruntime", "ucrt", "api-ms-win-crt-")
        ), library
        assert (system / library).is_file() or name.startswith(
            ("api-ms-win-core-", "ext-ms-win-")
        ), library
    return {"libraries": libraries, "os_build": sys.getwindowsversion().build}


def macos_closure(binary: Path) -> dict:
    assert platform.machine() == "arm64"
    assert platform.mac_ver()[0].split(".")[0] == "15"
    assert output("lipo", "-archs", binary).strip() == "arm64"
    commands = output("otool", "-l", binary)
    assert "LC_BUILD_VERSION" in commands and re.search(r"\bminos 15\.0\b", commands)
    assert "LC_RPATH" not in commands
    libraries = [
        line.strip().split(" (compatibility version", 1)[0]
        for line in output("otool", "-L", binary).splitlines()[1:]
    ]
    assert libraries and all(
        lib.startswith(("/usr/lib/", "/System/Library/Frameworks/"))
        for lib in libraries
    ), libraries
    return {"libraries": libraries, "deployment_target": "15.0"}


def package(binary: Path, target: str, destination: Path, root: Path) -> dict:
    expected_version = version(root)
    name = "lichtung-plot.exe" if target == TARGETS[1] else "lichtung-plot"
    assert binary.name == name
    notices = root / "bindings/python/licenses"
    if not notices.is_dir():  # The PEP 517 sdist has licenses at its Python project root.
        notices = root / "licenses"
    member = root / "crates/lichtung-plot-cli"
    files = {
        name: binary,
        "README.md": member / "README.md",
        "LICENSE-MIT": member / "LICENSE-MIT",
        "LICENSE-APACHE": member / "LICENSE-APACHE",
        "THIRD-PARTY-NOTICES.txt": notices / "THIRD-PARTY-NOTICES.txt",
        "RUST-LIBRARY-LICENSE.html": notices / "RUST-LIBRARY-LICENSE.html",
    }
    stem = f"lichtung-plot-cli-{expected_version}-{target}"
    destination.mkdir(parents=True, exist_ok=True)
    archive = destination / (stem + (".zip" if os.name == "nt" else ".tar.gz"))
    if os.name == "nt":
        with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as packed:
            for relative, path in files.items():
                packed.write(path, stem + "/" + relative)
    else:
        with tarfile.open(archive, "x:gz") as packed:
            for relative, path in files.items():
                packed.add(path, arcname=stem + "/" + relative)
    with tempfile.TemporaryDirectory(prefix="lichtung-relocated-") as directory:
        relocated = Path(directory) / stem
        expected = {stem + "/" + relative for relative in files}
        if os.name == "nt":
            with zipfile.ZipFile(archive) as packed:
                assert set(packed.namelist()) == expected
                packed.extractall(directory)
        else:
            with tarfile.open(archive) as packed:
                assert {entry.name for entry in packed} == expected
                packed.extractall(directory, filter="data")
        hashes = {}
        for relative, path in files.items():
            data = (relocated / relative).read_bytes()
            assert data == path.read_bytes()
            hashes[relative] = digest(data)
        executable = relocated / name
        closure = {
            TARGETS[0]: linux_closure,
            TARGETS[1]: windows_closure,
            TARGETS[2]: macos_closure,
        }[target](executable)
        runtime = smoke([str(executable)], expected_version, clean_loader_environment())
    return {
        "filename": archive.name, "sha256": digest(archive.read_bytes()),
        "version": expected_version, "target": target, "files": hashes,
        "closure": closure, "runtime": runtime,
        "host": platform.platform(),
        "image_os": os.environ.get("ImageOS"),
        "image_version": os.environ.get("ImageVersion"),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    exercise = commands.add_parser("smoke")
    exercise.add_argument("--version", default=version(ROOT))
    exercise.add_argument("command", nargs=argparse.REMAINDER)
    distribution = commands.add_parser("package")
    distribution.add_argument("--binary", type=Path, required=True)
    distribution.add_argument("--target", choices=TARGETS, required=True)
    distribution.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args()
    if args.action == "smoke":
        command = args.command
        if command[:1] == ["--"]:
            command.pop(0)
        assert command
        command[0] = str(Path(command[0]).resolve())
        result = smoke(command, args.version)
    else:
        result = package(args.binary.resolve(), args.target, args.out_dir, ROOT)
        (args.out_dir / "cli.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
