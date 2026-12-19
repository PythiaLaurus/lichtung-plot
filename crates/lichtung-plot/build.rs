//! Build the native image writers from the sources shipped in this package.
//! All headers, archives and intermediate files stay under Cargo's `OUT_DIR`.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("could not run {command:?}: {e}"));
    assert!(status.success(), "{command:?} failed: {status}");
}

fn path(p: &Path) -> String {
    p.to_str()
        .expect("CMake path must be UTF-8")
        .replace('\\', "/")
}

fn native_builder<'a>(prefix: &'a Path, out: &'a Path) -> impl Fn(&str, &str, &[&str]) + 'a {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let static_crt = env::var("CARGO_CFG_TARGET_FEATURE")
        .unwrap()
        .split(',')
        .any(|feature| feature == "crt-static");
    let jobs = env::var("NUM_JOBS")
        .unwrap()
        .parse::<usize>()
        .unwrap()
        .clamp(1, 4)
        .to_string();

    let cc = cc::Build::new().get_compiler();
    let cxx = cc::Build::new().cpp(true).get_compiler();
    let ninja = msvc
        && env::var_os("CMAKE_GENERATOR").is_none()
        && Command::new("ninja")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());

    move |source: &str, name: &str, flags: &[&str]| {
        // Keep paths short enough for MSVC under nested Cargo target directories.
        let dir = out.join(name);
        let mut configure = Command::new("cmake");
        configure
            .args(["--fresh", "-S", &format!("native/vendor/{source}"), "-B"])
            .arg(&dir)
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", path(prefix)))
            .args([
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DBUILD_SHARED_LIBS=OFF",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DCMAKE_C_VISIBILITY_PRESET=hidden",
                "-DFETCHCONTENT_FULLY_DISCONNECTED=ON",
            ])
            .args(flags);
        if msvc {
            configure
                .arg("-DCMAKE_POLICY_DEFAULT_CMP0091=NEW")
                .arg(if static_crt {
                    "-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded"
                } else {
                    "-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreadedDLL"
                });
            if ninja {
                configure.args(["-G", "Ninja"]);
            }
        }
        if env::var_os("CMAKE_TOOLCHAIN_FILE").is_none() {
            if !msvc || ninja {
                configure.env("CC", cc.path()).env("CXX", cxx.path());
            }
            if os == "macos" {
                let cpu = if arch == "aarch64" { "arm64" } else { &arch };
                configure.arg(format!("-DCMAKE_OSX_ARCHITECTURES={cpu}"));
            } else if os == "linux" && env::var("HOST") != env::var("TARGET") {
                configure
                    .arg("-DCMAKE_SYSTEM_NAME=Linux")
                    .arg(format!("-DCMAKE_SYSTEM_PROCESSOR={arch}"));
            }
        }
        // Use the same Visual Studio installation as Cargo even outside a developer prompt.
        let mut compile = Command::new("cmake");
        compile.arg("--build").arg(&dir).args([
            "--config",
            "Release",
            "--target",
            "install",
            "--parallel",
            &jobs,
        ]);
        for command in [&mut configure, &mut compile] {
            command.envs(cc.get_envs());
            run(command);
        }
        let archive = if msvc {
            format!("{name}.lib")
        } else {
            format!("lib{name}.a")
        };
        assert!(
            prefix.join("lib").join(&archive).is_file(),
            "missing static archive {archive}"
        );
    }
}

fn main() {
    println!("cargo:rerun-if-changed=native");
    for var in [
        "CMAKE_GENERATOR",
        "CMAKE_TOOLCHAIN_FILE",
        "MACOSX_DEPLOYMENT_TARGET",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let prefix = out.join("p");
    let include = prefix.join("include");
    let lib = prefix.join("lib");

    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let build = native_builder(&prefix, &out);
    build(
        "libaom-3.14.1",
        "aom",
        &[
            "-DAOM_TARGET_CPU=generic",
            "-DCONFIG_AV1_ENCODER=1",
            "-DCONFIG_AV1_DECODER=0",
            "-DCONFIG_MULTITHREAD=1",
            "-DCONFIG_WEBM_IO=0",
            "-DCONFIG_LIBYUV=0",
            "-DENABLE_DOCS=0",
            "-DENABLE_EXAMPLES=0",
            "-DENABLE_TESTDATA=0",
            "-DENABLE_TESTS=0",
            "-DENABLE_TOOLS=0",
        ],
    );
    // SYSTEM denotes an already-built library. Pin both paths and suppress
    // pkg-config so host installations cannot affect header or library selection.
    let aom = lib.join(if msvc { "aom.lib" } else { "libaom.a" });
    build(
        "libavif-1.4.2",
        "avif",
        &[
            "-DAVIF_CODEC_AOM=SYSTEM",
            "-DAVIF_CODEC_AOM_ENCODE=ON",
            "-DAVIF_CODEC_AOM_DECODE=OFF",
            "-DCMAKE_DISABLE_FIND_PACKAGE_PkgConfig=ON",
            "-DPKG_CONFIG_EXECUTABLE=",
            &format!("-DAOM_INCLUDE_DIR={}", path(&include)),
            &format!("-DAOM_LIBRARY={}", path(&aom)),
            "-DAVIF_LIBYUV=OFF",
            "-DAVIF_LIBSHARPYUV=OFF",
            "-DAVIF_LIBXML2=OFF",
            "-DAVIF_ZLIBPNG=OFF",
            "-DAVIF_JPEG=OFF",
        ],
    );
    build(
        "openjpeg-2.5.4",
        "openjp2",
        &[
            "-DBUILD_STATIC_LIBS=ON",
            "-DBUILD_CODEC=OFF",
            "-DBUILD_TESTING=OFF",
            "-DBUILD_DOC=OFF",
        ],
    );

    cc::Build::new()
        .files(["native/avif.c", "native/jp2.c"])
        .include(&include)
        .include(include.join("openjpeg-2.5"))
        .define("OPJ_STATIC", None)
        .flag_if_supported("-fvisibility=hidden")
        .compile("lichtung_images");
    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in ["avif", "aom", "openjp2"] {
        println!("cargo:rustc-link-lib=static={name}");
    }
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        println!("cargo:rustc-link-lib=pthread");
        println!("cargo:rustc-link-lib=m");
    }
}
