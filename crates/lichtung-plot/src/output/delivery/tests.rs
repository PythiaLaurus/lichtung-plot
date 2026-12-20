use super::*;
use crate::Canvas;
use std::io::Cursor;
use std::time::Duration;
use std::{fs, io::Read};

fn pages() -> Result<Pages> {
    let canvas = Canvas::grid(1, 1)?.reserve(0, 0, (20., 20.))?;
    let a = canvas.clone().size(160, 100).render()?;
    let b = canvas.size(200, 120).render()?;
    Pages::new(&[&a, &b, &a])
}

fn unpack(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut files = HashMap::new();
    for index in (0..archive.len()).rev() {
        let mut file = archive.by_index(index).unwrap();
        assert!(file.enclosed_name().is_some());
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        assert!(files.insert(file.name().to_owned(), data).is_none());
    }
    files
}

fn manifest(files: &HashMap<String, Vec<u8>>) -> Vec<Value> {
    let doc: Value = serde_json::from_slice(&files["manifest.json"]).unwrap();
    assert_eq!(doc["version"], 1);
    doc["items"].as_array().unwrap().clone()
}

#[test]
fn image_delivery_uses_each_single_image_device_and_its_sizing() -> Result<()> {
    let pages = pages()?;
    let outputs = pages.render()?;
    let dir = tempfile::tempdir()?;
    for (format, unit, width) in [
        (Format::png().sizing(PngSizing::Scale(0.5)), "px", 80),
        (Format::bmp(), "px", 160),
        (Format::ppm(), "px", 160),
        (Format::sgi(), "px", 160),
        (Format::svg(), "css_px", 160),
        (Format::pdf(), "pt", 120),
    ] {
        let paths = ["%d", "second", "third"].map(|name| dir.path().join(name));
        pages.write_sequence(&paths, format.clone())?;
        let options = ArchiveOptions::images(format.clone());
        let bytes = pages.encode(options.clone())?;
        let mut stream = vec![7];
        pages.write_to(&mut stream, options.clone())?;
        assert_eq!(&stream[1..], bytes.as_ref());
        pages.archive_with_options(dir.path().join("book.ZIP"), options)?;
        assert_eq!(fs::read(dir.path().join("book.ZIP"))?, bytes.as_ref());

        let files = unpack(&bytes);
        let items = manifest(&files);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["width"].as_f64(), Some(f64::from(width)));
        for ((item, output), path) in items.iter().zip(&outputs).zip(paths) {
            let image = &files[item["name"].as_str().unwrap()];
            assert_eq!(image.as_slice(), output.encode(format.clone())?.as_ref());
            assert_eq!(
                image,
                &fs::read(path.with_extension(&format.suffix()[1..]))?
            );
            assert_eq!(item["unit"], unit);
            assert_eq!(item["mime"], format.mime_type());
            assert_eq!(item["sha256"], format!("{:x}", Sha256::digest(image)));
            assert!(item.get("duration_seconds").is_none());
            if format.suffix() == ".png" {
                let info = png::Decoder::new(Cursor::new(image)).read_info().unwrap();
                assert_eq!(item["width"], info.info().width);
                assert_eq!(item["height"], info.info().height);
            }
        }
    }
    Ok(())
}

#[test]
fn timed_occurrences_keep_individual_exact_seconds() -> Result<()> {
    let outputs = pages()?.render()?;
    let times = [
        Duration::from_millis(200),
        Duration::from_millis(350),
        Duration::MAX,
    ]
    .map(FrameDuration::from);
    let options = ArchiveOptions::images(Format::svg());
    let items = manifest(&unpack(&archive(&outputs, Some(&times), &options, None)?));
    assert_eq!(items[0]["sha256"], items[2]["sha256"]);
    assert_eq!(items[0]["duration_seconds"], "1/5");
    assert_eq!(items[1]["duration_seconds"], "7/20");
    assert_eq!(
        items[2]["duration_seconds"],
        format!("{}/1000000000", Duration::MAX.as_nanos())
    );
    assert!(archive(&outputs, Some(&times[..2]), &options, None).is_err());
    assert!(archive(&outputs, Some(&[FrameDuration::ZERO; 3]), &options, None).is_err());
    Ok(())
}

#[test]
fn aliases_and_count_fail_before_any_install() -> Result<()> {
    let pages = pages()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let first = root.join("first.svg");
    fs::write(&first, b"old")?;
    fs::create_dir(root.join("child"))?;
    let check = |paths: &[&str]| {
        assert!(pages
            .write_sequence(paths.iter().map(|p| root.join(p)), Format::svg())
            .is_err());
        assert_eq!(fs::read(&first).unwrap(), b"old");
        assert!(!root.join("p.svg").exists());
    };
    check(&["first", "p"]);
    check(&["first", "p", "q", "r"]);
    check(&["first", "p", "p.svg"]);
    check(&["first", "p", "child/../p.svg"]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root, root.join("alias"))?;
        check(&["first", "p", "alias/p"]);
        fs::hard_link(&first, root.join("link.svg"))?;
        check(&["first", "p", "link"]);
    }
    Ok(())
}

#[test]
fn failed_replacement_reports_the_installed_prefix_and_os_cause() -> Result<()> {
    let pages = pages()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let paths = ["first", "second", "third"].map(|name| root.join(name));
    // The literal input "third" is valid; its completed name cannot be replaced.
    let failed_path = root.join("third.svg");
    fs::create_dir(&failed_path)?;
    fs::write(failed_path.join("old"), b"old")?;
    let Err(Error::Operation(failure)) = pages.write_sequence(paths, Format::svg()) else {
        panic!("expected replacement failure")
    };
    assert_eq!(failure.phase(), OperationPhase::Install);
    assert!(matches!(failure.cause(), Error::Io(_)));
    let installed = vec![root.join("first.svg"), root.join("second.svg")];
    assert!(installed.iter().all(|path| path.is_file()));
    assert_eq!(fs::read(failed_path.join("old"))?, b"old");
    assert_eq!(
        failure.effect(),
        &OperationEffect::SequencePartial {
            installed,
            failed_index: 2,
            failed_path
        }
    );
    Ok(())
}

#[test]
fn finish_failure_preserves_named_zip_and_stream_failure_reports_bytes() -> Result<()> {
    let pages = pages()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pages.zip");
    fs::write(&path, b"old")?;
    let options = ArchiveOptions::images(Format::svg());
    let interrupt = OperationOptions::default().with_interrupt_check(|phase| {
        if phase == OperationPhase::Finish {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    });
    assert!(matches!(
        pages.save_with_operation(&path, options.clone(), &interrupt),
        Err(Error::Cancelled)
    ));
    assert_eq!(fs::read(&path)?, b"old");
    let bytes = pages.encode(options.clone())?;
    let mut prefix = vec![0; bytes.len() - 5];
    let Err(Error::Operation(failure)) = pages.write_to(&mut prefix.as_mut_slice(), options) else {
        panic!("expected short stream")
    };
    assert_eq!(
        failure.effect(),
        &OperationEffect::StreamPrefix {
            confirmed_bytes: prefix.len() as u64,
            may_have_more: false
        }
    );
    assert_eq!(prefix, &bytes[..prefix.len()]);
    Ok(())
}

#[test]
fn preflight_respects_native_filename_equivalence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join("check"), [])?;
    let insensitive = root.join("CHECK").exists();
    let targets = [root.join("fig"), root.join("FIG.SVG")];
    assert_eq!(destinations(targets, 2, &[".svg"]).is_err(), insensitive);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let targets = [0xff, 0xfe].map(|byte| root.join(std::ffi::OsStr::from_bytes(&[byte])));
        // Some Unix mounts translate both byte sequences to U+FFFD.
        let first = targets[0].with_extension("svg");
        if fs::write(&first, []).is_ok() {
            let alias = targets[1].with_extension("svg").exists();
            fs::remove_file(first)?;
            assert_eq!(destinations(targets, 2, &[".svg"]).is_err(), alias);
        }
    }
    assert_eq!(fs::read_dir(root)?.count(), 1);
    Ok(())
}

#[test]
fn default_archive_is_png_and_rejects_unsupported_owners_and_outlines() -> Result<()> {
    let pages = pages()?;
    let dir = tempfile::tempdir()?;
    pages.archive(dir.path().join("images"))?;
    let bytes = fs::read(dir.path().join("images.zip"))?;
    assert_eq!(manifest(&unpack(&bytes))[0]["mime"], "image/png");
    assert!(pages.render()?[0]
        .encode(ArchiveOptions::default())
        .is_err());
    let outlined = pages.bookmark(0, "cover")?;
    assert!(outlined.encode(ArchiveOptions::default()).is_err());
    assert!(outlined
        .write_sequence(
            ["a", "b", "c"].map(|name| dir.path().join(name)),
            Format::svg()
        )
        .is_err());
    Ok(())
}

#[test]
fn dimensions_use_the_device_grid_and_receiver_sampling() -> Result<()> {
    let outputs = pages()?.render()?;
    let output = &outputs[0];
    let print = PngOptions::default().sizing;
    for (format, unit, width) in [
        (Format::html(), "css_px", 160),
        (Format::svgz(), "css_px", 160),
        (Format::ps(), "pt", 120),
        (Format::eps(), "pt", 120),
        (Format::pictex(), "bp", 120),
        (Format::pict(), "quickdraw", 160),
        (Format::emf(), "0.01mm", 4233),
        (Format::wmf(), "wmf", 2400),
        (Format::png(), "px", 500),
        (Format::gif(), "px", 500),
        (Format::jpeg(), "px", 500),
        (Format::webp(), "px", 500),
        (Format::tiff(), "px", 500),
        (Format::rgba(), "px", 160),
        (Format::avif(), "px", 160),
        (Format::jp2(), "px", 160),
        (Format::psd(), "px", 160),
    ] {
        let (actual, _, actual_unit) = dimensions(output, &format, print)?;
        assert_eq!(actual.as_f64(), Some(f64::from(width)), "{format:?}");
        assert_eq!(actual_unit, unit);
    }
    let options = ArchiveOptions::images(Format::png());
    let defaults = [PngSizing::Source, print, print];
    let files = unpack(&archive(&outputs, None, &options, Some(&defaults))?);
    for (item, width) in manifest(&files).iter().zip([160_u32, 625, 500]) {
        let image = &files[item["name"].as_str().unwrap()];
        let reader = png::Decoder::new(Cursor::new(image)).read_info().unwrap();
        assert_eq!(item["width"], width);
        assert_eq!(reader.info().width, width);
    }
    Ok(())
}

#[test]
fn sequence_aliases_and_svgz_transport_metadata() -> Result<()> {
    let pages = pages()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for (format, alias) in [
        (Format::jpeg(), "fig.JPG"),
        (Format::tiff(), "fig.TiF"),
        (Format::html(), "fig.HTM"),
        (Format::rgba(), "fig.raw"),
        (Format::svgz(), "fig.SvG.Gz"),
    ] {
        let path = root.join(alias);
        assert_eq!(
            destinations([&path], 1, format.suffixes())?,
            [root.canonicalize()?.join(alias)]
        );
    }
    let paths = ["a.svg.gz", "b", "c"].map(|p| root.join(p));
    pages.write_sequence(&paths, Format::svgz())?;
    let files = unpack(&pages.encode(ArchiveOptions::images(Format::svgz()))?);
    let items = manifest(&files);
    let first = &items[0];
    assert_eq!(first["mime"], "image/svg+xml");
    assert_eq!(first["content_encoding"], "gzip");
    let bytes = &files[first["name"].as_str().unwrap()];
    assert!(bytes.starts_with(&[0x1f, 0x8b]));
    assert_eq!(*bytes, fs::read(&paths[0])?);
    let invalid =
        ArchiveOptions::images(crate::output::AvifCollectionOptions::default().primary(0));
    let mut writer = vec![1];
    assert!(pages.write_to(&mut writer, invalid.clone()).is_err());
    assert_eq!(writer, [1]);
    assert!(pages.encode(invalid.clone()).is_err());
    let old = root.join("old.zip");
    fs::write(&old, b"unchanged")?;
    assert!(pages.archive_with_options(&old, invalid).is_err());
    assert_eq!(fs::read(old)?, b"unchanged");
    Ok(())
}

#[test]
fn member_failure_identifies_outer_occurrence_across_terminals() -> Result<()> {
    let pages = pages()?;
    // At 18,000 units/in, widths 160 and 200 CSS px require 30,000 and
    // 37,500 logical units respectively. Only the second overflows i16.
    let format = Format::from(crate::output::WmfOptions::default().units_per_inch(18_000));
    let options = ArchiveOptions::images(format.clone());
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let old = root.join("old.zip");
    fs::write(&old, b"old")?;
    let mut writer = vec![1];
    for error in [
        pages.encode(options.clone()).unwrap_err(),
        pages.write_to(&mut writer, options.clone()).unwrap_err(),
        pages.archive_with_options(&old, options).unwrap_err(),
    ] {
        let message = error.to_string();
        assert!(
            message.contains("archive item 2") && message.contains("units_per_inch"),
            "{message}"
        );
    }
    assert_eq!(writer, [1]);
    assert_eq!(fs::read(old)?, b"old");
    let paths = ["a.wmf", "b.wmf", "c.wmf"].map(|name| root.join(name));
    fs::write(&paths[1], b"old")?;
    let Err(Error::Operation(failure)) = pages.write_sequence(&paths, format) else {
        panic!("expected second image to fail")
    };
    assert_eq!(
        failure.effect(),
        &OperationEffect::SequencePartial {
            installed: vec![paths[0].clone()],
            failed_index: 1,
            failed_path: paths[1].clone(),
        }
    );
    assert!(paths[0].exists());
    assert_eq!(fs::read(&paths[1])?, b"old");
    assert!(!paths[2].exists());
    Ok(())
}

#[test]
fn ordered_pgf_archive_keeps_the_manifest_outside_each_figure() -> Result<()> {
    let pages = pages()?;
    let sources = unpack(&pages.encode(ArchiveOptions::images(Format::pgf()))?);
    let bundles = unpack(&pages.encode(ArchiveOptions::images(Format::pgf_bundle()))?);
    let pictures = manifest(&sources);
    let packages = manifest(&bundles);
    assert_eq!(pictures.len(), 3);
    assert_eq!(packages.len(), pictures.len());
    assert!(!bundles.contains_key("figure.pgf"));
    for (picture, package) in pictures.iter().zip(&packages) {
        assert_eq!(picture["unit"], "bp");
        assert_eq!(picture["mime"], "application/x-tex");
        assert_eq!(package["mime"], "application/zip");
        for key in ["width", "height", "unit"] {
            assert_eq!(package[key], picture[key]);
        }
        let files = unpack(&bundles[package["name"].as_str().unwrap()]);
        assert!(!files.contains_key("manifest.json"));
        assert_eq!(
            files["figure.pgf"],
            sources[picture["name"].as_str().unwrap()]
        );
    }
    Ok(())
}
