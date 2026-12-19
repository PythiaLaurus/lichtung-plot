# Source builds and video distribution

This describes the default source configuration in this checkout. For a
particular release, check its lockfile, build settings, shipped notices and
actual binaries. A source inventory alone cannot establish runtime dependencies
or patent coverage.

## Building from source

Use the workspace Rust toolchain, Cargo, a target C/C++ compiler, assembler,
archiver and linker, plus a working CMake generator. The image build runs
`cmake --fresh` (CMake 3.24 or newer) and libaom requires Perl to generate
sources. These are source-build tools for the core, including when it is built
through the CLI or a Python sdist. A compatible prebuilt wheel or standalone
command does not run these build steps.

| Target in the notice inventory | Native source tools |
| --- | --- |
| Linux `x86_64-unknown-linux-gnu` | GCC/G++ or Clang/Clang++, target standard libraries and development headers, binutils or equivalent, and Make or Ninja for the chosen generator. |
| Windows `x86_64-pc-windows-msvc` | Visual Studio C++ Build Tools with the x64 MSVC tools and Windows SDK. Ensure CMake and Perl are on PATH. The image builder selects Ninja when available and no generator is specified, otherwise it uses CMake's configured or default generator. |
| macOS `aarch64-apple-darwin` | Xcode Command Line Tools or Xcode with Apple Clang/Clang++, the macOS SDK and Apple linker/archiver. Use an arm64-capable generator and toolchain. OpenH264 builds ARM64 NEON `.S` sources via the compiler driver. |

OpenH264 uses the Rust `cc` build helper independently of the image CMake
build. On x86/x86-64, `openh264-sys2` tries NASM and falls back to C++ when
NASM compilation returns an error. Setting `OPENH264_NO_ASM` skips that NASM
attempt. It does not disable the separate ARM64 assembly path. When targeting
another platform, configure the target compiler and SDK for both `cc` and
CMake. Inspect each final binary for runtime dependencies, including the C++
runtime and CRT; static codec archives alone do not establish static linkage of
the whole program.

## Which code encodes video?

- **MP4:** `mp4` 0.14.0 (MIT) writes the container. The H.264 encoder calls
  `OpenH264API::from_source()` using `openh264` 0.9.3 and `openh264-sys2`
  0.9.10. The latter builds static common, processing, decoder and encoder
  archives from the C++ and applicable assembly in its published package.
  This also describes the MP4 payload of the offline video player.
- **WebM:** `rusty_vp9` 0.3.0 (Apache-2.0) with `oxideav-mkv` 0.0.12.
  The Rust crate identifies several tables and algorithm ports from libvpx.
  Its `geom_tables.rs`, `prob_tables.rs`, `scan_tables.rs`, `inter.rs` and
  `encode/varpart.rs` give examples. The distribution retains supplemental
  [libvpx v1.15.2](https://github.com/webmproject/libvpx/tree/v1.15.2)
  AUTHORS, LICENSE and PATENTS. This is a reference revision; the exact
  revision used for those Rust tables and ports remains unconfirmed.
- **MKV:** `oxideav-ffv1` 0.0.11 and `oxideav-mkv` 0.0.12.
  **MOV:** `oxideav-prores` 0.1.3 and `oxideav-mov` 0.0.7.
  These three Rust video paths share `oxideav-core` 0.1.43. The listed
  OxideAV crates use MIT. The encoding paths require no external FFmpeg
  executable or native libvpx library. Browser playback depends on the
  browser's own media support.

## OpenH264 attribution and distribution review

The shipped `upstream/VERSION` identifies Cisco source revision
`1bca62311e447fd9c39fc93de2c4b96cd5ce971c`; the packaged `codec_ver.h`
reports `2.7.0.2610`. The [source LICENSE](https://github.com/cisco/openh264/blob/1bca62311e447fd9c39fc93de2c4b96cd5ce971c/LICENSE)
is BSD-2-Clause. It specifies retention of the copyright, conditions and
disclaimer in source distributions and reproduction in the documentation
and/or accompanying materials of binary distributions. File-level notices
also identify other contributors. The two Rust packages identify Ralf
Biedert and BSD-2-Clause in their manifests; the
[wrapper README](https://docs.rs/crate/openh264/0.9.3/source/README.md)
distinguishes the wrapper and the Cisco core.

[Cisco's FAQ](https://www.openh264.org/faq.html) states that its licensing
fee arrangement is for Cisco's own binary module and describes installation-time
download conditions. This project compiles the source. It does not fetch or
redistribute that module. The sys crate's `tests/reference/BINARY_LICENSE.txt`
describes the Cisco-provided binary. It is a test reference, not the license
text of this source build. No patent coverage is asserted here.

Before distributing a release, record the actual sources, enabled features,
targets, runtime libraries and notices for each artifact. Obtain separate
review of the distribution and intended use of each codec, including AVC/H.264,
in the relevant markets. Record any unresolved questions, including the
libvpx provenance above. Passing notice generation or media playback checks
does not settle these questions.

## Release checks

After reviewing dependency changes, use `just python-notices --write` and
`just python-notices` with the pinned Rust toolchain and cargo-about 0.9.3.
The generator records original texts by digest and includes build dependencies
and alternative terms. Verify `THIRD-PARTY-NOTICES.txt` and
`RUST-LIBRARY-LICENSE.html` against the Python sdist, each wheel and each
standalone CLI archive. For Cargo source packages, inspect the actual package
contents and resolved registry sources separately. Archive membership and
binary linkage are different checks.
