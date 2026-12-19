# Native image encoders

The following source subsets are distributed with the crate. File paths
under each versioned directory in `vendor/` match the release archive
(after stripping the top-level directory). SHA-256 identifies the *original*
archives, including files omitted here. The directory listing at the import
commit defines the selection. Upstream tests, sample data, command-line
programs, optional dependencies and the AV1 decoder are excluded.

| Upstream release | Source archive SHA-256 | Notices relative to its directory |
| --- | --- | --- |
| [libaom 3.14.1](https://storage.googleapis.com/aom-releases/libaom-3.14.1.tar.gz) | `44bf90dbd23e734d50e70a8c41c285193922938bd0d3bc2ee56764d181d55ef5` | `LICENSE`, `PATENTS`, `third_party/{fastfeat,vector,x86inc}/LICENSE` |
| [libavif 1.4.2](https://github.com/AOMediaCodec/libavif/archive/refs/tags/v1.4.2.tar.gz) | `2b645287340ba5a631d268b551dc2d72bd73ac33335962dd36dcdb6d8366921d` | `LICENSE` (includes dav1d and bundled libyuv notices) |
| [OpenJPEG 2.5.4](https://github.com/uclouvain/openjpeg/archive/refs/tags/v2.5.4.tar.gz) | `a695fbe19c0165f295a8531b1e4e855cd94d0875d2f88ec4b61080677e27188a` | `LICENSE` |

Preserve source-file copyright notices as well as these files. Binary
redistributions must carry the applicable notices, including the patent
terms. Updating a codec requires checking the new source and license
closure and verifying output with independent readers.

## Building

Cargo runs `build.rs` for the ordinary core dependency. A source build needs
CMake 3.24+, a C11 compiler, a C++17 compiler (libaom configuration), Perl 5
(for libaom's header generators) and a CMake build tool such as Make,
Ninja or Visual Studio. The portable C target avoids assembler and host
CPU detection. The trade-off is slower AV1 encoding than SIMD builds.
No codec packages, downloads, install privileges or runtime tools are required.

CMake installs privately under `OUT_DIR/p`; the bridge and the three
archives are linked statically. The libavif option `AVIF_CODEC_AOM=SYSTEM`
points at that private installation. Both AOM paths are explicit. MSVC
uses the Cargo target CRT; Ninja is preferred there when available. Apple
targets set `CMAKE_OSX_ARCHITECTURES`. For cross builds provide matching
target C/C++ compilers for `cc` and, where needed, `CMAKE_TOOLCHAIN_FILE`
for CMake. A toolchain must build the same ABI as the Rust target.

## Local changes and ABI

- libaom sources are unchanged.
- libavif `include/avif/avif.h` and `src/write.c`: `avifEncoderAppendPage`
  transfers the AV1 samples and metadata of an independent still into the
  collection writer. Each occurrence has distinct item IDs and its own
  extent, colour/alpha associations and dimensions. The writer emits
  `pitm`, `grpl/slid` and 15-bit property indices and checks offsets.
  It uses the caller's still/sequence choice even for one timed frame,
  emits zero dates when unspecified and widens the repetition count before
  adding one.
- OpenJPEG `src/lib/openjp2/jp2.c`: retain the straight-opacity `cdef`
  for RGB ICC profiles, and fail if the ICC copy cannot be allocated.

`images.h` defines the private memory-only ABI. The caller owns validation
of slice lengths, metadata content and option conflicts. For exact RGBA8
use AVIF 4:4:4, full range, CICP 1/13/0, quality and alpha quality 100,
and keep alpha. For typical lossy sRGB use CICP 1/13/6 and alpha quality
100. `max_threads` is 1–64. AVIF collection options apply to all pages.
`primary` selects a zero-based occurrence. Animation durations and timescale
must each fit a nonzero 32-bit field. For reversible JP2 pass ratio 0;
for irreversible JP2 pass a finite ratio greater than 1.

## Focused smoke test

After a Cargo build, set `OUT` to the core build script's `OUT_DIR`.
From the crate directory on Linux, compile the test against these exact
archives and run in a fresh scratch directory with an RGB ICC profile:

```sh
cc -std=c11 -I native tests/native_images.c "$OUT/liblichtung_images.a" \
   "$OUT/p/lib/libavif.a" "$OUT/p/lib/libaom.a" "$OUT/p/lib/libopenjp2.a" \
   -lm -pthread -o "$scratch/native_images"
(cd "$scratch" && ./native_images "$profile")
```

Use independent readers to compare `a.avif`, `rgba.jp2` and `icc.jp2`
with the 65×33 straight RGBA input, including RGB under zero alpha.
`ab.avif` has 200 and 350 ticks at 1000 Hz, total playback count 3.
`one.avif` also has a timed track. In `aba.avif` follow `slid` in order
and decode each ID: the middle, primary page is opaque blue at 33×65.
Reordering the `iinf` entries must preserve that result. Check `colr`
and `cdef` together for ICC-tagged JP2.
