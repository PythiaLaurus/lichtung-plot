"""Maintain pinned third-party notice payloads; offline, never called by builds."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path
import subprocess
import tarfile

try:
    import tomllib
except ModuleNotFoundError:
    import tomli as tomllib


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def codec_notices(vendor: Path) -> dict[str, bytes]:
    """Retain the vendored licenses and source-specific attributions."""
    notices = {}
    for source in sorted(vendor.rglob("*")):
        if not source.is_file():
            continue
        name = source.relative_to(vendor).as_posix()
        data = source.read_bytes().replace(b"\r\n", b"\n")
        if source.name in ("LICENSE", "PATENTS"):
            notices[name] = data
            continue
        # File-level terms and contributor lists are not always present
        # in the top-level LICENSE. Retain the original comment in full.
        if source.suffix in (".c", ".h", ".cc", ".asm", ".inc"):
            comments = re.match(rb"(?:\s+|/\*.*?\*/|(?://|;)[^\n]*\n)+", data, re.S)
            rest = data[comments.end() if comments else 0:]
            if re.search(rb"(?i)copyright[^\n]*(?:\d{4}|\(c\))", rest):
                raise ValueError(f"review additional copyright in {name}")
        elif source.suffix in (".cmake", ".pl") or source.name == "CMakeLists.txt":
            comments = re.match(rb"(?:\s+|#[^\n]*\n)+", data)
        else:
            continue
        if comments and b"copyright" in comments[0].lower():
            notices[name] = comments[0].strip() + b"\n"
    return notices


# Source attributions beyond the standalone legal files. Changes to these
# archives need review even if their Cargo license expressions stay the same.
VIDEO_ARCHIVES = {
    ("openh264", "0.9.3"): "4a12b82c14f702c2cece4e0fc28896c6a6bed5317dc13448c86ac41df91a6f82",
    ("openh264-sys2", "0.9.10"): "b8de206369120cab1be98e587adad1389e2ec00b63c62cdb3c13238000c1290a",
    ("rusty_vp9", "0.3.0"): "46033a42db101a0d141e42e0ce93aa526dbd3ac1648acc787f07b52365a16d8d",
}
VPX_REFERENCE = {
    "AUTHORS": "4f7d19d35614f7e56c65cc4475b78fed0086d20af973c65f2ec5a201b1617225",
    "LICENSE": "8267348d5af1262c11d1a08de2f5afc77457755f1ac658627dd9acf71011d615",
    "PATENTS": "cc3273e0694ea5896145e0677699b53471b03ea43021ddc50e7923fbb9f5023c",
}


def video_notices(project, key, archive, add):
    """Read from the checksum-verified .crate, never from generated build output."""
    name, version = key
    prefix = f"{name}-{version}/"

    def read(path):
        stream = archive.extractfile(prefix + path)
        if stream is None:
            raise ValueError(f"missing video notice source: {prefix}{path}")
        return stream.read().replace(b"\r\n", b"\n")

    def retain(path, data):
        add(data, f"{name} {version} / {path}", [key])

    if name == "rusty_vp9":
        # The crate identifies libvpx-derived tables and ports but does not
        # identify a specific libvpx revision. Keep reference terms separate.
        for source in ("geom_tables", "prob_tables", "scan_tables"):
            path = f"src/{source}.rs"
            header = read(path).split(b"\n\n", 1)[0]
            if b"libvpx (BSD-3)" not in header:
                raise ValueError(f"review VP9 provenance: {path}")
            retain(path + " provenance", header + b"\n")
        for filename, expected in VPX_REFERENCE.items():
            path = project / "licenses/upstream" / f"libvpx-1.15.2-{filename}"
            data = path.read_bytes().replace(b"\r\n", b"\n")
            if digest(data) != expected:
                raise ValueError(f"review libvpx reference: {filename}")
            retain(f"libvpx v1.15.2 supplemental {filename}", data)
        return

    # The normalized manifests resolve the workspace authors and license.
    # Neither published Rust wrapper has a standalone wrapper LICENSE.
    retain("Cargo.toml (Rust wrapper authorship and license)", read("Cargo.toml"))
    if name == "openh264":
        doc = read("README.md")
        start = doc.index(b"### License\n")
        end = doc.index(b"\n[crates.io-badge]:", start)
        add(doc[start:end], "openh264 0.9.3 / README.md License (core and Rust wrappers)",
            [key, ("openh264-sys2", "0.9.10")])
        return

    # The reference binary test fixture describes a different distribution.
    # Harvest the source tree only, including non-host architecture headers.
    for path in ("upstream/LICENSE", "upstream/VERSION"):
        retain(path, read(path))
    count = 0
    for member in archive:
        if not member.isfile() or not member.name.startswith(prefix + "upstream/codec/"):
            continue
        path = member.name[len(prefix):]
        data = read(path)
        if b"copyright" not in data.lower():
            continue
        if path == "upstream/codec/processing/src/common/WelsVP.rc":
            line, = (line for line in data.splitlines() if b'"LegalCopyright"' in line)
            retain(path + " LegalCopyright (Windows-1252 to UTF-8)",
                   line.decode("cp1252").encode() + b"\n")
        else:
            header = re.match(rb"/\*.*?\*/|(?:;[^\n]*\n)+", data, re.S)
            if (not header or b"copyright" not in header[0].lower()
                    or b"copyright" in data[header.end():].lower()):
                raise ValueError(f"review OpenH264 file attribution: {path}")
            retain(path + " original header", header[0].rstrip(b"\n") + b"\n")
        count += 1
    if count != 311:
        raise ValueError(f"review OpenH264 source attributions: {count}")


def generate(project: Path, cargo_about: str) -> dict[str, bytes]:
    workspace = project.parents[1]
    lock_path = workspace / "Cargo.lock"
    lock = lock_path.read_bytes()
    inventory = {
        (p["name"], p["version"], p.get("source")): p
        for p in tomllib.loads(lock.decode())["package"]
    }
    toolchain = tomllib.loads((workspace / "rust-toolchain.toml").read_text())[
        "toolchain"
    ]["channel"]
    rust = subprocess.check_output(["rustc", "--version"], text=True).split()[1]
    if rust != toolchain:
        raise ValueError(f"notice toolchain mismatch: {rust} != {toolchain}")
    if subprocess.check_output([cargo_about, "--version"], text=True).strip() != "cargo-about 0.9.3":
        raise ValueError("notice harvesting requires cargo-about 0.9.3")
    report = json.loads(subprocess.check_output([
        cargo_about, "generate", "--manifest-path", str(project / "Cargo.toml"),
        "--config", str(project / "about.toml"), "--locked", "--offline", "--fail",
        "--format", "json",
    ], cwd=workspace))
    packages = {
        (entry["package"]["name"], entry["package"]["version"]): entry["package"]
        for entry in report["crates"]
        if entry["package"]["source"] is not None
    }
    if any(p["source"] != "registry+https://github.com/rust-lang/crates.io-index" for p in packages.values()):
        raise ValueError("review notice harvesting for non-crates.io dependencies")
    # The independent CLI uses the same notice union. Verify its actual
    # target-specific normal/build closure rather than assuming that a
    # shared workspace or lock implies notice coverage.
    targets = tomllib.loads((project / "about.toml").read_text())["targets"]
    for target in targets:
        tree = subprocess.check_output([
            "cargo", "tree", "--locked", "--offline", "-p", "lichtung-plot-cli",
            "--target", target, "-e", "normal,build", "--prefix", "none",
            "--format", "{p}",
        ], cwd=workspace, text=True)
        for line in tree.splitlines():
            name, version, *_ = line.split()
            key = (name, version.removeprefix("v"))
            if (key[0], key[1], None) in inventory:
                if name not in ("lichtung-plot", "lichtung-plot-cli"):
                    raise ValueError(f"unexpected first-party CLI dependency: {name}")
            elif key not in packages:
                raise ValueError(f"CLI dependency lacks notice coverage on {target}: {key}")
    texts: dict[str, tuple[bytes, set[str]]] = {}
    references = {key: set() for key in packages}
    choices = {key: set() for key in packages}

    def add(data: bytes, label: str, owners: list[tuple[str, str]]) -> None:
        # Preserve copyright and terms, normalizing only platform line endings.
        data.decode("utf-8")
        data = data.replace(b"\r\n", b"\n")
        key = digest(data)
        if key not in texts:
            texts[key] = data, set()
        texts[key][1].add(label)
        for owner in owners:
            references[owner].add(key)

    video_names = {name for name, _ in VIDEO_ARCHIVES}
    if {key for key in packages if key[0] in video_names} != set(VIDEO_ARCHIVES):
        raise ValueError("review pinned video notice sources")
    for key, package in sorted(packages.items()):
        root = Path(package["manifest_path"]).parent
        pinned = inventory[(key[0], key[1], package["source"])]
        cached = (
            root.parents[2] / "cache" / root.parent.name
            / f"{key[0]}-{key[1]}.crate"
        )
        if digest(cached.read_bytes()) != pinned["checksum"]:
            raise ValueError(f"registry package checksum differs: {key}")
        found = False
        with tarfile.open(cached) as archive:
            if key in VIDEO_ARCHIVES:
                if pinned["checksum"] != VIDEO_ARCHIVES[key]:
                    raise ValueError(f"review changed video source: {key}")
                video_notices(project, key, archive, add)
                found = True
            for path in sorted(root.rglob("*")):
                lower = path.name.lower()
                parent_names = (part.lower() for part in path.relative_to(root).parts[:-1])
                if not path.is_file() or not (
                    lower.startswith(("license", "licence", "copying", "copyright", "notice"))
                    or lower in ("unlicense", "authors", "authors.md", "authors.txt", "patents")
                    or any(part.startswith(("licenses", "licences")) for part in parent_names)
                ):
                    continue
                relative = path.relative_to(root).as_posix()
                data = path.read_bytes()
                original = archive.extractfile(f"{key[0]}-{key[1]}/{relative}")
                if path.is_symlink() or original is None or data != original.read():
                    raise ValueError(f"unverified registry notice: {key}/{relative}")
                add(data, f"{key[0]} {key[1]} / {relative}", [key])
                found = True
        if key == ("libwebp-sys", "0.9.6"):
            # The binding has a manifest MIT grant but no separate wrapper
            # LICENSE at this revision. Retain the published authorship and
            # grant alongside the C library's COPYING and PATENTS.
            with tarfile.open(cached) as archive:
                prefix = f"{key[0]}-{key[1]}/"
                vcs = json.load(archive.extractfile(prefix + ".cargo_vcs_info.json"))
                if vcs["git"]["sha1"] != "4007a323c1dcc4ad11d70ddadffc51ecfa1dbb5e":
                    raise ValueError("review libwebp-sys wrapper attribution")
                manifest = archive.extractfile(prefix + "Cargo.toml.orig").read()
                if tomllib.loads(manifest.decode())["package"]["license"] != "MIT":
                    raise ValueError("review libwebp-sys license")
                add(manifest, "libwebp-sys 0.9.6 / original wrapper manifest", [key])
                for filename in ("vendor/COPYING", "vendor/PATENTS"):
                    data = archive.extractfile(prefix + filename).read()
                    add(data, f"libwebp-sys 0.9.6 / {filename}", [key])
        elif key in (("emfsdk", "0.2.0"), ("emfsdk-derive", "0.2.0")):
            # Both published workspace members omit the repository-root MIT text.
            revision = "0a815bebf8c0b15a51badf6e3103f5ac45e58f5a"
            with tarfile.open(cached) as archive:
                prefix = f"{key[0]}-{key[1]}/"
                vcs = json.load(archive.extractfile(prefix + ".cargo_vcs_info.json"))
                manifest = tomllib.loads(archive.extractfile(prefix + "Cargo.toml").read().decode())
                if (vcs["git"]["sha1"] != revision
                        or manifest["package"]["license"] != "MIT OR Apache-2.0"):
                    raise ValueError(f"review upstream license supplement for {key}")
            upstream = (project / "licenses/upstream/emfsdk-0.2.0-LICENSE-MIT").read_bytes()
            if digest(upstream) != "7aa2790bf2195e534d12f9af7534f0a0606dad594eb13111f22b97618ab059db":
                raise ValueError("unverified emfsdk upstream license")
            add(upstream, f"{key[0]} 0.2.0 / upstream LICENSE-MIT at {revision}", [key])
            found = True
        elif key == ("flatbuffers", "25.12.19"):
            # Published Rust archive omits Google's repository-root LICENSE.
            # Retain that exact upstream text and every packaged Rust header.
            vcs = json.loads((root / ".cargo_vcs_info.json").read_text())
            if vcs["git"]["sha1"] != "7e163021e59cca4f8e1e35a7c828b5c6b7915953":
                raise ValueError("review FlatBuffers license supplement")
            upstream = (project / "licenses/upstream/flatbuffers-25.12.19-LICENSE").read_bytes()
            if digest(upstream) != "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30":
                raise ValueError("unverified FlatBuffers upstream license")
            add(upstream, "flatbuffers 25.12.19 / upstream LICENSE at 7e163021e59cca4f8e1e35a7c828b5c6b7915953", [key])
            with tarfile.open(cached) as archive:
                for path in sorted(root.rglob("*.rs")):
                    relative = path.relative_to(root).as_posix()
                    original = archive.extractfile(f"{key[0]}-{key[1]}/{relative}")
                    data = path.read_bytes()
                    if original is None or data != original.read():
                        raise ValueError(f"unverified FlatBuffers source: {relative}")
                    if data.startswith(b"/*\n * Copyright"):
                        end = data.index(b"*/") + 2
                        add(data[:end] + b"\n", f"flatbuffers 25.12.19 / {relative} original license header", [key])
            found = True
        elif key == ("npyz", "0.9.1"):
            # The pinned release states its two original copyrights and MIT
            # grant in the packaged README, rather than in a standalone file.
            with tarfile.open(cached) as archive:
                original = archive.extractfile("npyz-0.9.1/README.md")
                data = (root / "README.md").read_bytes()
                if original is None or data != original.read():
                    raise ValueError("unverified npyz original attribution")
                start = data.index(b"## License\n")
                add(data[start:], "npyz 0.9.1 / README.md License section", [key])
            found = True
        if not found:
            raise ValueError(f"no packaged legal text for {key}")

    # Also keep canonical fallback terms, but never use them instead of an
    # upstream copyright/COPYING/combined-license file collected above.
    for license in report["licenses"]:
        owners = sorted({
            (usage["crate"]["name"], usage["crate"]["version"])
            for usage in license["used_by"]
            if (usage["crate"]["name"], usage["crate"]["version"]) in packages
        })
        for owner in owners:
            choices[owner].add(license["id"])
        if owners and license["source_path"] is None:
            add(license["text"].encode(), f"cargo-about 0.9.3 canonical {license['id']} terms", owners)

    # polars-arrow's packaged LICENSE refers to a missing ../../LICENSE for its
    # MIT portions. The exact sibling release carries that upstream root text.
    arrow, core = ("polars-arrow", "0.55.2"), ("polars-core", "0.55.2")
    if arrow not in packages or core not in packages:
        raise ValueError("review the Polars license supplement after a dependency change")
    arrow_root = Path(packages[arrow]["manifest_path"]).parent
    core_root = Path(packages[core]["manifest_path"]).parent
    for root in (arrow_root, core_root):
        vcs = json.loads((root / ".cargo_vcs_info.json").read_text())
        if vcs["git"]["sha1"] != "d7488c71ecfbc77790292ff5b365b991c08380ce":
            raise ValueError("Polars supplement is not from the reviewed upstream commit")
    add((core_root / "LICENSE").read_bytes(), "polars-arrow 0.55.2 supplemental MIT: polars-core 0.55.2 LICENSE, same upstream commit", [arrow])

    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    rust_notice = (sysroot / "share/doc/rust/COPYRIGHT-library.html").read_bytes()
    rust_notice.decode("utf-8")
    manifests = [
        "Cargo.toml", "bindings/python/Cargo.toml",
        "crates/lichtung-plot/Cargo.toml", "crates/lichtung-plot-ndarray/Cargo.toml",
        "crates/lichtung-plot-polars/Cargo.toml",
        "crates/lichtung-plot-cli/Cargo.toml",
    ]
    manifest_digest = digest(b"".join(
        name.encode() + b"\0" + (workspace / name).read_bytes()
        for name in sorted(manifests)
    ))
    lines = [
        "Third-party notices for Lichtung Plot's native distributions",
        "Generated by third_party.py with cargo-about 0.9.3.",
        f"Cargo.lock SHA256: {digest(lock)}",
        f"Cargo manifests SHA256: {manifest_digest}",
        f"Rust toolchain: {toolchain}",
        f"Rust library notice SHA256: {digest(rust_notice)}",
        f"Notice policy SHA256: {digest((project / 'about.toml').read_bytes())}",
        f"Notice generator SHA256: {digest(Path(__file__).read_bytes())}",
        "",
        "This is a conservative union for the Python and independent CLI distributions",
        "on the three targets in about.toml, including",
        "build/proc-macro dependencies. Presence here does not assert binary linkage.",
        "Upstream license alternatives and copyrights remain unchanged; the project",
        "license does not relicense third-party components. Cargo-about's selected",
        "license families are listed below. All packaged legal files are retained,",
        "including alternatives and supplementary notices, with LF line endings.",
        "Text bodies are deduplicated only by their full SHA256, not by license name.",
        "Canonical terms supplement, never replace, the original attribution files.",
        "polars-arrow's MIT text is supplemented from the same Polars source commit.",
        "FlatBuffers retains its pinned upstream LICENSE and packaged source notices.",
        "npyz retains the two original copyright notices in its packaged README.",
        "See RUST-LIBRARY-LICENSE.html for Rust's complete standard-library notices.",
        "No Python providers, system fonts or system dynamic libraries are bundled.",
        "",
        "JPEG: this software is based in part on the work of the Independent JPEG Group.",
        "WebP: the bundled C codec's BSD terms and patent grant accompany the binding notices.",
        "",
        "MP4: mp4 (MIT) and OpenH264 built from source via openh264 and openh264-sys2.",
        "Rust wrappers: Ralf Biedert (BSD-2-Clause); see the packaged README and manifests.",
        "Cisco Systems, OpenH264 2.7.0.2610 (BSD-2-Clause); source revision:",
        "https://github.com/cisco/openh264/tree/1bca62311e447fd9c39fc93de2c4b96cd5ce971c",
        "The statically linked codec is built from source. Cisco's separate binary",
        "module is neither downloaded nor distributed here. Cisco describes its",
        "AVC/H.264 fee arrangement for its own binary: https://www.openh264.org/faq.html",
        "No patent coverage is asserted. Review distribution and intended use separately.",
        "",
        "WebM: rusty_vp9 (Mata Network, Apache-2.0) and oxideav-mkv.",
        "rusty_vp9 identifies tables and algorithms derived from libvpx, including",
        "src/inter.rs and src/encode/varpart.rs. Supplemental WebM Project notices:",
        "https://github.com/webmproject/libvpx/tree/v1.15.2 (reference revision only;",
        "the original extraction revision is unspecified). No libvpx library is linked.",
        "MKV: oxideav-ffv1 and oxideav-mkv. MOV: oxideav-prores and oxideav-mov.",
        "These Rust paths share oxideav-core. The listed oxideav crates use MIT.",
        "",
        "DEPENDENCIES",
        f"External crates: {len(packages)}",
        "",
    ]
    for key, package in sorted(packages.items()):
        if not choices[key] or not references[key]:
            raise ValueError(f"incomplete notice coverage: {key}")
        pinned = inventory[(key[0], key[1], package["source"])]
        lines.extend([
            f"{key[0]} {key[1]}",
            f"  Registry checksum: {pinned['checksum']}",
            f"  Upstream license expression: {package['license']}",
            f"  Harvested license families: {', '.join(sorted(choices[key]))}",
            f"  Notice text SHA256: {', '.join(sorted(references[key]))}",
            "",
        ])
    units = workspace / "crates/lichtung-plot/src/units"
    definitions = json.loads((units / "definitions.json").read_bytes())
    if definitions["pint"] != "0.26.2":
        raise ValueError("review the unit definition sources")
    lines.extend([
        "Unit definitions derived from Pint 0.26.2 (BSD-3-Clause).",
        "https://pypi.org/project/Pint/0.26.2/",
    ])
    for filename, expected in (
        ("LICENSE", "46e43fb463fe2e0e28b32c900bbbdb6f376959df3936e1c134566860a55b2112"),
        ("AUTHORS", "f4a11fb914899773f93c50af710b242880d37dd3d232d4b79914800c5910d391"),
    ):
        data = (units / "pint-0.26.2" / filename).read_bytes()
        source = definitions["resources"][f"pint-0.26.2.dist-info/licenses/{filename}"]
        if digest(data) != expected or source != {"bytes": len(data), "sha256": expected}:
            raise ValueError(f"review Pint 0.26.2 {filename}")
        add(data, f"Pint 0.26.2 / {filename}", [])
        lines.append(f"  {filename} SHA256: {expected}")
    cvd = workspace / "crates/lichtung-plot/src/theme/cvd"
    license_text = (cvd / "LICENSE-MIT").read_bytes().replace(b"\r\n", b"\n")
    if digest(license_text) != "f67884433d4d8a3196895ad084abca8456081975842da71a9bb01e7cd5d5c514":
        raise ValueError("review colorspacious 1.1.2 MIT license")
    add(license_text, "colorspacious 1.1.2 / LICENSE.txt", [])
    lines.extend([
        "Machado, Oliveira & Fernandes (2009), doi:10.1109/TVCG.2009.113.",
        "Matrices from https://github.com/njsmith/colorspacious/blob/v1.1.2/colorspacious/cvd.py",
        "Copyright (C) 2015 Nathaniel Smith <njs@pobox.com>.",
        f"  MIT license SHA256: {digest(license_text)}",
    ])
    # This source is shipped inside the core, outside the registry graph.
    pdf = workspace / "crates/lichtung-plot/src/output/pdf/writer"
    lines.extend([
        "Vendored pdf-writer 0.16.0 (MIT OR Apache-2.0), adapted for binary64 operands.",
        "Laurenz and Martin Haug, https://github.com/typst/pdf-writer",
    ])
    for filename, expected in (
        ("LICENSE-MIT", "508a77d2e7b51d98adeed32648ad124b7b30241a8e70b2e72c99f92d8e5874d1"),
        ("LICENSE-APACHE", "62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a"),
    ):
        data = (pdf / filename).read_bytes().replace(b"\r\n", b"\n")
        if digest(data) != expected:
            raise ValueError(f"review vendored pdf-writer {filename}")
        add(data, f"pdf-writer 0.16.0 / {filename}", [])
        lines.append(f"  {filename} SHA256: {expected}")
    vendor = workspace / "crates/lichtung-plot/native/vendor"
    lines.extend([
        "",
        "Vendored image encoders, built from the distributed sources:",
        "libaom 3.14.1, including license and patent terms.",
        "libavif 1.4.2, adapted for still collections and deterministic timestamps.",
        "OpenJPEG 2.5.4, adapted for ICC profiles with straight opacity.",
    ])
    codec_files = codec_notices(vendor)
    inventory_digest = digest("".join(
        f"{digest(data)}  {name}\n" for name, data in codec_files.items()
    ).encode())
    if inventory_digest != "77bdac5bb7588822f7975d982e24051c6ccf1246bca51a6e21a7ff77ef24d419":
        raise ValueError(f"review vendored codec licenses and attributions: {inventory_digest}")
    lines.append(f"  License and attribution inventory SHA256: {inventory_digest}")
    for name, data in codec_files.items():
        add(data, f"native/vendor/{name}", [])
    output = ("\n".join(lines) + "\n").encode()
    for key, (data, labels) in sorted(texts.items()):
        output += f"\n===== NOTICE TEXT {key} =====\n".encode()
        output += ("\n".join(sorted(labels)) + "\n\n").encode()
        output += data + (b"" if data.endswith(b"\n") else b"\n")
        output += b"===== END NOTICE TEXT =====\n"
    if lock_path.read_bytes() != lock:
        raise RuntimeError("Cargo.lock changed during notice harvesting")
    return {
        "THIRD-PARTY-NOTICES.txt": output,
        "RUST-LIBRARY-LICENSE.html": rust_notice,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo-about", default="cargo-about")
    parser.add_argument("--write", action="store_true", help="replace only the two generated notice files")
    arguments = parser.parse_args()
    project = Path(__file__).resolve().parent
    for name, data in generate(project, arguments.cargo_about).items():
        path = project / "licenses" / name
        if arguments.write:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        elif not path.is_file() or path.read_bytes() != data:
            raise SystemExit(f"stale notice: {path}; review and regenerate explicitly")
        print(f"{name}: SHA256 {digest(data)}")
