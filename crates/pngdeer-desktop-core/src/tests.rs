use super::*;
fn png_bytes(w: u32, h: u32, depth: png::BitDepth) -> Vec<u8> {
    let mut data = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut data, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(depth);
        let mut writer = enc.write_header().unwrap();
        let channels = if depth == png::BitDepth::Sixteen {
            8
        } else {
            4
        };
        let bytes = (0..w * h)
            .flat_map(|i| {
                if channels == 4 {
                    vec![
                        (i % 251) as u8,
                        (i % 127) as u8,
                        80,
                        if i % 3 == 0 { 128 } else { 255 },
                    ]
                } else {
                    vec![0, 60, 0, 70, 0, 80, 255, 255]
                }
            })
            .collect::<Vec<_>>();
        writer.write_image_data(&bytes).unwrap();
    }
    data
}
fn fixture(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, png_bytes(32, 32, png::BitDepth::Eight)).unwrap();
    p
}
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend((data.len() as u32).to_be_bytes());
    b.extend(kind);
    b.extend(data);
    b.extend(crc32fast::hash(&b[4..]).to_be_bytes());
    b
}
#[test]
fn rejects_invalid_settings() {
    for target in [f64::NAN, f64::INFINITY, -1.0, 101.0] {
        assert!(validate_settings(&Settings {
            target: Some(target),
            ..Default::default()
        })
        .is_err());
    }
    for suffix in [" ", "../oops", "a/b", "a\\b", "trailing."] {
        assert!(validate_settings(&Settings {
            suffix: suffix.into(),
            ..Default::default()
        })
        .is_err());
    }
}
#[test]
fn real_compression_never_overwrites_and_preserves_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "透明 图.png");
    let before = fs::read(&p).unwrap();
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let existing = dir.path().join("透明 图_compressed.png");
    fs::write(&existing, b"keep me").unwrap();
    let result = process(&task, &Settings::default()).unwrap();
    assert_eq!(result.status, "completed");
    assert!(result.output_bytes.unwrap() <= before.len() as u64);
    assert_eq!(fs::read(&p).unwrap(), before);
    assert_eq!(fs::read(existing).unwrap(), b"keep me");
    assert!(result
        .output_path
        .as_ref()
        .unwrap()
        .ends_with("_compressed_1.png"));
    let decoded = pngdeer::codec::decode(&fs::read(result.output_path.unwrap()).unwrap()).unwrap();
    assert_eq!((decoded.width, decoded.height), (32, 32));
}
#[test]
fn detects_animation_and_bit_depth_without_silent_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = png_bytes(8, 8, png::BitDepth::Eight);
    bytes.splice(33..33, chunk(b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]));
    let animated = dir.path().join("animation.png");
    fs::write(&animated, bytes).unwrap();
    let sixteen = dir.path().join("sixteen.png");
    fs::write(&sixteen, png_bytes(8, 8, png::BitDepth::Sixteen)).unwrap();
    let tasks = scan(&[dir.path().to_string_lossy().into()], &Settings::default()).unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().all(|t| t.status == "skipped"));
    let s = Settings {
        allow_16_bit: true,
        ..Default::default()
    };
    let tasks = scan(&[sixteen.to_string_lossy().into()], &s).unwrap();
    assert_eq!(tasks[0].status, "waiting");
}
#[test]
fn rejects_crc_truncation_and_oversize() {
    let mut bytes = png_bytes(8, 8, png::BitDepth::Eight);
    bytes[20] ^= 1;
    assert!(inspect(&bytes).unwrap_err().contains("CRC"));
    let bytes = png_bytes(8, 8, png::BitDepth::Eight);
    assert!(inspect(&bytes[..bytes.len() - 4]).is_err());
    let mut ihdr = vec![];
    ihdr.extend(u32::MAX.to_be_bytes());
    ihdr.extend(u32::MAX.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut oversized = b"\x89PNG\r\n\x1a\n".to_vec();
    oversized.extend(chunk(b"IHDR", &ihdr));
    assert!(inspect(&oversized).unwrap_err().contains("像素"));
}
#[test]
fn recursive_scan_deduplicates_and_excludes_output() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("nested");
    let out = dir.path().join("out");
    fs::create_dir(&nested).unwrap();
    fs::create_dir(&out).unwrap();
    let p = fixture(dir.path(), "one.PNG");
    fixture(&nested, "one.png");
    fixture(&out, "ignored.png");
    let s = Settings {
        output_dir: Some(out.to_string_lossy().into()),
        ..Default::default()
    };
    let tasks = scan(
        &[
            dir.path().to_string_lossy().into(),
            p.to_string_lossy().into(),
        ],
        &s,
    )
    .unwrap();
    assert_eq!(tasks.len(), 2);
    let s = Settings {
        recursive: false,
        ..s
    };
    assert_eq!(
        scan(&[dir.path().to_string_lossy().into()], &s)
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn modified_source_fails_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "source.png");
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    fs::write(&p, b"changed").unwrap();
    assert!(process(&task, &Settings::default())
        .unwrap_err()
        .contains("变化"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
#[test]
fn output_folders_keep_relative_structure_and_no_collision() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let nested = source.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fixture(&nested, "one.png");
    let output = dir.path().join("output");
    let s = Settings {
        output_dir: Some(output.to_string_lossy().into()),
        ..Default::default()
    };
    let task = scan(&[source.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    let parent = output_parent(&task, &s).unwrap();
    assert_eq!(parent.file_name().unwrap(), "nested");
    assert!(parent.starts_with(fs::canonicalize(output).unwrap()));
    let mut evil = task;
    evil.relative_path = Some("../outside.png".into());
    assert!(output_parent(&evil, &s).is_err());
}
#[test]
fn cancelled_scan_returns_promptly() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "one.png");
    assert!(scan_with_cancel(
        &[dir.path().to_string_lossy().into()],
        &Settings::default(),
        || true
    )
    .unwrap()
    .is_empty());
}
#[cfg(unix)]
#[test]
fn directory_symlinks_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "one.png");
    std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();
    assert_eq!(
        scan(&[dir.path().to_string_lossy().into()], &Settings::default())
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn fingerprint_detects_same_size_content_change() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "source.png");
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let mut tampered = task.clone();
    tampered.fingerprint = "different".into();
    assert!(process(&tampered, &Settings::default())
        .unwrap_err()
        .contains("内容已变化"));
}
#[test]
fn preview_is_bounded_and_decodable() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "source.png");
    let original = fs::read(&p).unwrap();
    let passthrough = preview(&p.to_string_lossy(), 96).unwrap();
    assert_eq!(passthrough, original);
    let bytes = preview(&p.to_string_lossy(), 16).unwrap();
    let image = pngdeer::codec::decode(&bytes).unwrap();
    assert_eq!((image.width, image.height), (16, 16));
    assert!(preview(&p.to_string_lossy(), 4096).is_err());
}
#[test]
fn tiny_png_roundtrip_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("tiny.png");
    fs::write(&p, png_bytes(1, 1, png::BitDepth::Eight)).unwrap();
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let done = process(&task, &Settings::default()).unwrap();
    let d = pngdeer::codec::decode(&fs::read(done.output_path.unwrap()).unwrap()).unwrap();
    assert_eq!((d.width, d.height), (1, 1));
}
#[test]
fn failed_output_preserves_input() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "one.png");
    let before = fs::read(&p).unwrap();
    let block = dir.path().join("not-a-directory");
    fs::write(&block, b"existing").unwrap();
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let s = Settings {
        output_dir: Some(block.to_string_lossy().into()),
        ..Default::default()
    };
    assert!(write_output(&task, &s, &before, false).is_err());
    assert_eq!(fs::read(&p).unwrap(), before);
    assert_eq!(fs::read(&block).unwrap(), b"existing");
}

#[test]
fn nonrecursive_scan_normalizes_root_before_comparing() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "one.png");
    fs::create_dir(dir.path().join("nested")).unwrap();
    fixture(&dir.path().join("nested"), "two.png");
    let unnormalized = dir.path().join("nested").join("..");
    let s = Settings {
        recursive: false,
        ..Default::default()
    };
    let tasks = scan(&[unnormalized.to_string_lossy().into()], &s).unwrap();
    assert_eq!(tasks.len(), 1);
}
#[cfg(unix)]
#[test]
fn output_symlink_is_rejected_before_creating_descendants() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("source");
    let nested = root.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fixture(&nested, "one.png");
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let output = dir.path().join("output");
    fs::create_dir(&output).unwrap();
    let s = Settings {
        output_dir: Some(output.to_string_lossy().into()),
        ..Default::default()
    };
    let task = scan(&[root.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    let canonical = fs::canonicalize(root).unwrap();
    let hash = format!(
        "{:x}",
        Sha256::digest(canonical.to_string_lossy().as_bytes())
    );
    std::os::unix::fs::symlink(&outside, output.join(format!("source-{}", &hash[..6]))).unwrap();
    assert!(output_parent(&task, &s).is_err());
    assert!(!outside.join("nested").exists());
}

#[test]
fn output_names_preserve_short_names_and_do_not_repeat_suffix() {
    assert_eq!(
        output_filename("icon", "_compressed", 0),
        "icon_compressed.png"
    );
    assert_eq!(
        output_filename("图标 🦌", "_compressed", 0),
        "图标 🦌_compressed.png"
    );
    assert_eq!(
        output_filename("icon_compressed", "_compressed", 0),
        "icon_compressed.png"
    );
    assert_eq!(
        output_filename("icon_compressed", "_compressed", 1),
        "icon_compressed_1.png"
    );
    assert_eq!(output_filename("icon_优化", "_优化", 0), "icon_优化.png");
}

#[test]
fn output_names_shorten_long_ascii_and_preserve_distinct_identity() {
    let stem =
        "Frame_1234567890_Group_1234567890_Rectangle_9876543210_Layer_background_hero_desktop";
    let hash = format!("{:x}", Sha256::digest(stem.as_bytes()));
    assert_eq!(
        output_filename(stem, "_compressed", 0),
        format!(
            "{}_{}_compressed.png",
            stem.chars().take(32).collect::<String>(),
            &hash[..8]
        )
    );
    let other = format!("{stem}_another");
    assert_ne!(
        output_filename(stem, "_compressed", 0),
        output_filename(&other, "_compressed", 0)
    );
    assert_eq!(
        output_filename(stem, "_compressed", 0),
        output_filename(stem, "_compressed", 0)
    );
}

#[test]
fn output_names_shorten_unicode_at_valid_boundaries_and_cap_bytes() {
    let stem = "🦌设计图层".repeat(20);
    let output = output_filename(&stem, "_compressed", 9999);
    assert!(output.len() <= 200);
    assert!(output.ends_with("_compressed_9999.png"));
    let prefix = output.split('_').next().unwrap();
    assert!(prefix.chars().count() <= 32);
    assert!(prefix.len() <= 96);
    assert!(stem.starts_with(prefix));
    // At most 64 Unicode scalars can still exceed the filename byte budget.
    let stem = "🦌".repeat(50);
    let output = output_filename(&stem, &"s".repeat(64), 9999);
    assert!(output.len() <= 200);
    assert_eq!(output.split('_').next().unwrap().len(), 96);
}

#[test]
fn already_suffixed_file_gets_unique_output_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "icon_compressed.png");
    let original = fs::read(&p).unwrap();
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let output = write_output(&task, &Settings::default(), &original, false).unwrap();
    assert_eq!(output.file_name().unwrap(), "icon_compressed_1.png");
    assert_eq!(fs::read(p).unwrap(), original);
}

#[test]
fn shortened_long_file_output_is_published_without_renaming_source() {
    let dir = tempfile::tempdir().unwrap();
    let stem = "图层组件".repeat(18);
    let p = fixture(dir.path(), &format!("{stem}.png"));
    let original = fs::read(&p).unwrap();
    let task = scan(&[p.to_string_lossy().into()], &Settings::default())
        .unwrap()
        .remove(0);
    let first = write_output(&task, &Settings::default(), &original, false).unwrap();
    let second = write_output(&task, &Settings::default(), &original, false).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        first.file_name().unwrap().to_string_lossy(),
        output_filename(&stem, "_compressed", 0)
    );
    assert_eq!(
        second.file_name().unwrap().to_string_lossy(),
        output_filename(&stem, "_compressed", 1)
    );
    assert_eq!(fs::read(p).unwrap(), original);
    assert_eq!(fs::read(first).unwrap(), original);
}

#[test]
fn import_report_explains_excluded_unsupported_and_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "valid.PNG");
    fs::write(dir.path().join("notes.txt"), b"not an image").unwrap();
    let paths = vec![dir.path().to_string_lossy().into_owned()];
    let result = scan_report(&paths, &Settings::default(), || false).unwrap();
    assert_eq!(result.report.discovered, 1);
    assert_eq!(result.report.unsupported, 1);
    let settings = Settings {
        output_dir: Some(paths[0].clone()),
        output_mode: Some("directory".into()),
        suffix: String::new(),
        ..Default::default()
    };
    // Explicit source/output overlap is now an actionable error, not a silently empty import.
    assert!(scan_report(&paths, &settings, || false)
        .err()
        .unwrap()
        .contains("源目录"));
    let cancelled = scan_report(&paths, &Settings::default(), || true).unwrap();
    assert!(cancelled.report.cancelled);
}

#[test]
fn preview_rejects_changed_source_and_missing_directory_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "source.png");
    let task = scan(&[path.to_string_lossy().into_owned()], &Settings::default())
        .unwrap()
        .remove(0);
    assert!(preview_task(&task, false, Some(96)).is_ok());
    fs::write(&path, png_bytes(16, 16, png::BitDepth::Eight)).unwrap();
    assert!(preview_task(&task, false, Some(96))
        .unwrap_err()
        .contains("已变化"));
    let result = scan_report(
        &[dir.path().join("missing").to_string_lossy().into_owned()],
        &Settings::default(),
        || false,
    )
    .unwrap();
    assert_eq!(result.report.unreadable, 1);
    assert_eq!(result.report.issues[0].code, "unreadable");
}

#[test]
fn per_format_settings_and_extension_lengths_are_validated() {
    let mut settings = Settings::default();
    settings.jpeg.quality = 0;
    assert!(validate_settings(&settings).is_err());
    settings.jpeg.quality = 85;
    settings.webp.mode = "invalid".into();
    assert!(validate_settings(&settings).is_err());
    let name = output_filename_for(&"图".repeat(100), "_compressed", 1, "jpeg");
    assert!(name.ends_with("_compressed_1.jpeg"));
    assert!(name.len() <= 200);
}

#[test]
fn misleading_extension_uses_detected_format_for_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "actually_png.JPG");
    let task = scan(&[path.to_string_lossy().into_owned()], &Settings::default())
        .unwrap()
        .remove(0);
    assert_eq!(task.format.as_deref(), Some("png"));
    let result = process(&task, &Settings::default()).unwrap();
    assert!(result.output_path.unwrap().ends_with(".png"));
}

fn jpeg_fixture() -> Vec<u8> {
    let mut encoder = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    encoder.set_size(32, 16);
    encoder.set_quality(96.0);
    let mut encoder = encoder.start_compress(Vec::new()).unwrap();
    let pixels: Vec<u8> = (0..32 * 16)
        .flat_map(|n| [(n % 251) as u8, (n % 127) as u8, 80])
        .collect();
    encoder.write_scanlines(&pixels).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn mixed_formats_preserve_sources_extensions_and_safe_outputs() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "logo.PNG");
    fs::write(dir.path().join("photo.JPEG"), jpeg_fixture()).unwrap();
    let rgba: Vec<u8> = (0..32 * 16)
        .flat_map(|n| [(n % 251) as u8, 55, 120, if n % 2 == 0 { 90 } else { 255 }])
        .collect();
    let webp = webp::Encoder::from_rgba(&rgba, 32, 16)
        .encode_lossless()
        .to_vec();
    fs::write(dir.path().join("transparent.WEBP"), webp).unwrap();
    let settings = Settings::default();
    let tasks = scan(&[dir.path().to_string_lossy().into_owned()], &settings).unwrap();
    assert_eq!(tasks.len(), 3);
    for task in tasks {
        assert_eq!(task.status, "waiting");
        let original = fs::read(&task.path).unwrap();
        let preview = preview_task(&task, false, Some(8)).unwrap();
        let decoded = pngdeer::codec::decode(&preview).unwrap();
        assert_eq!(
            (decoded.width, decoded.height),
            if task.format.as_deref() == Some("png") {
                (8, 8)
            } else {
                (8, 4)
            }
        );
        let done = process(&task, &settings).unwrap();
        assert_eq!(fs::read(&task.path).unwrap(), original);
        assert!(done.output_bytes.unwrap() <= task.bytes);
        match task.format.as_deref().unwrap() {
            "png" => assert_eq!(done.strategy.as_deref(), Some("透明无损")),
            "jpeg" => assert!(done.strategy.as_deref().unwrap().starts_with("JPEG Q")),
            "webp" => assert_eq!(done.strategy.as_deref(), Some("WebP 无损")),
            _ => unreachable!(),
        }
        let expected = match task.format.as_deref().unwrap() {
            "jpeg" => "jpeg",
            "webp" => "webp",
            _ => "png",
        };
        assert!(done.output_path.as_ref().unwrap().ends_with(expected));
        let out = fs::read(done.output_path.as_ref().unwrap()).unwrap();
        assert_eq!(
            inspect_image(&out).unwrap().format,
            task.format.as_deref().unwrap()
        );
        let again = process(&task, &settings).unwrap();
        assert_ne!(done.output_path, again.output_path);
        assert_eq!(fs::read(done.output_path.unwrap()).unwrap(), out);
    }
}

#[test]
fn larger_jpeg_candidate_falls_back_to_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut encoder = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    encoder.set_size(128, 128);
    encoder.set_quality(10.0);
    let mut encoder = encoder.start_compress(Vec::new()).unwrap();
    let mut seed = 12345u32;
    let pixels: Vec<u8> = (0..128 * 128 * 3)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    encoder.write_scanlines(&pixels).unwrap();
    let small = encoder.finish().unwrap();
    let large = formats::compress(&small, "jpeg", 100, "preserve", 80).unwrap();
    assert!(
        large.len() > small.len(),
        "fixture must produce a larger candidate"
    );
    let path = dir.path().join("low-quality.jpg");
    fs::write(&path, &small).unwrap();
    let settings = Settings {
        mode: Mode::Custom,
        jpeg: JpegSettings { quality: 100 },
        ..Default::default()
    };
    let task = scan(&[path.to_string_lossy().into_owned()], &settings)
        .unwrap()
        .remove(0);
    let done = process(&task, &settings).unwrap();
    assert_eq!(done.outcome.as_deref(), Some("original"));
    assert_eq!(fs::read(done.output_path.unwrap()).unwrap(), small);
}

#[test]
fn empty_suffix_requires_consent_only_when_replacing_source() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "source.png");
    let original = fs::read(&p).unwrap();
    let settings = Settings {
        suffix: String::new(),
        ..Default::default()
    };
    let task = scan(&[p.to_string_lossy().into()], &settings)
        .unwrap()
        .remove(0);
    assert!(replaces_source(&task, &settings).unwrap());
    assert!(process(&task, &settings).unwrap_err().contains("确认"));
    assert_eq!(fs::read(&p).unwrap(), original);
    let separate = Settings {
        output_dir: Some(dir.path().join("export").to_string_lossy().into()),
        ..settings.clone()
    };
    assert!(!replaces_source(&task, &separate).unwrap());
    let exported = process(&task, &separate).unwrap();
    assert!(
        Path::new(&exported.output_path.unwrap()).ends_with(Path::new("export").join("source.png"))
    );
    assert_eq!(fs::read(&p).unwrap(), original);
    let same = Settings {
        output_dir: Some(dir.path().to_string_lossy().into()),
        ..settings.clone()
    };
    assert!(replaces_source(&task, &same).unwrap());
    let result = process_with_overwrite(&task, &same, true).unwrap();
    assert_eq!(result.output_path.as_deref(), Some(task.path.as_str()));
}

#[test]
fn overwrite_refuses_changed_source_and_preserves_unrelated_files() {
    let dir = tempfile::tempdir().unwrap();
    let p = fixture(dir.path(), "source.png");
    let settings = Settings {
        suffix: String::new(),
        ..Default::default()
    };
    let task = scan(&[p.to_string_lossy().into()], &settings)
        .unwrap()
        .remove(0);
    fs::write(&p, b"newer source").unwrap();
    assert!(write_output(&task, &settings, b"replacement", true).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"newer source");
    let separate = Settings {
        output_dir: Some(dir.path().join("export").to_string_lossy().into()),
        ..settings
    };
    fs::create_dir_all(separate.output_dir.as_ref().unwrap()).unwrap();
    let existing = dir.path().join("export/source.png");
    fs::write(&existing, b"keep existing").unwrap();
    let output = write_output(&task, &separate, b"new export", true).unwrap();
    assert!(output.ends_with("source_1.png"));
    assert_eq!(fs::read(existing).unwrap(), b"keep existing");
}

#[test]
fn explicit_replacement_publishes_new_bytes_at_original_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "Original.PNG");
    let settings = Settings {
        suffix: String::new(),
        ..Default::default()
    };
    let task = scan(&[path.to_string_lossy().into()], &settings)
        .unwrap()
        .remove(0);
    let replacement = png_bytes(32, 32, png::BitDepth::Eight);
    assert_eq!(
        write_output(&task, &settings, &replacement, true).unwrap(),
        fs::canonicalize(&path).unwrap()
    );
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn mixed_source_folders_only_replace_their_own_originals() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("A");
    let b = dir.path().join("B");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let a_image = fixture(&a, "same.png");
    let b_image = fixture(&b, "same.png");
    let a_bytes = fs::read(&a_image).unwrap();
    let b_bytes = fs::read(&b_image).unwrap();
    let settings = Settings {
        suffix: String::new(),
        output_dir: Some(a.to_string_lossy().into()),
        preserve_structure: false,
        ..Default::default()
    };
    let tasks = scan(
        &[a.to_string_lossy().into(), b.to_string_lossy().into()],
        &settings,
    )
    .unwrap();
    assert_eq!(tasks.len(), 2);
    let a_task = tasks
        .iter()
        .find(|t| Path::new(&t.path) == fs::canonicalize(&a_image).unwrap())
        .unwrap();
    let b_task = tasks
        .iter()
        .find(|t| Path::new(&t.path) == fs::canonicalize(&b_image).unwrap())
        .unwrap();
    assert!(replaces_source(a_task, &settings).unwrap());
    assert!(!replaces_source(b_task, &settings).unwrap());
    let exported = write_output(b_task, &settings, &b_bytes, true).unwrap();
    assert!(exported.ends_with("same_1.png"));
    assert_eq!(fs::read(&a_image).unwrap(), a_bytes);
    assert_eq!(fs::read(&b_image).unwrap(), b_bytes);
    assert_eq!(
        write_output(a_task, &settings, &a_bytes, true).unwrap(),
        fs::canonicalize(a_image).unwrap()
    );
    let structured = Settings {
        preserve_structure: true,
        ..settings
    };
    assert!(!replaces_source(a_task, &structured).unwrap());
    assert!(!replaces_source(b_task, &structured).unwrap());
}

#[test]
fn directory_mode_rejects_every_source_and_later_imports() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("A");
    let b = dir.path().join("B");
    let export = dir.path().join("export");
    for folder in [&a, &b, &export] {
        fs::create_dir(folder).unwrap();
    }
    let ap = fixture(&a, "a.png");
    let bp = fixture(&b, "b.png");
    let tasks = scan(
        &[ap.to_string_lossy().into(), bp.to_string_lossy().into()],
        &Settings::default(),
    )
    .unwrap();
    for source in [&a, &b] {
        assert!(validate_output_directory(&tasks, &source.to_string_lossy()).is_err());
        let settings = Settings {
            output_mode: Some("directory".into()),
            output_dir: Some(source.to_string_lossy().into()),
            suffix: String::new(),
            ..Default::default()
        };
        assert!(scan(
            &[ap.to_string_lossy().into(), bp.to_string_lossy().into()],
            &settings
        )
        .is_err());
    }
    assert!(validate_output_directory(&tasks, &export.to_string_lossy()).is_ok());
    let settings = Settings {
        output_mode: Some("directory".into()),
        output_dir: Some(export.to_string_lossy().into()),
        suffix: String::new(),
        ..Default::default()
    };
    let later = fixture(&export, "later.png");
    assert!(scan(&[later.to_string_lossy().into()], &settings).is_err());
    assert!(scan(&[export.to_string_lossy().into()], &settings).is_err());
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias-A");
        std::os::unix::fs::symlink(&a, &alias).unwrap();
        assert!(validate_output_directory(&tasks, &alias.to_string_lossy()).is_err());
    }
}

#[test]
fn saving_modes_enforce_explicit_intent() {
    let mut settings = Settings {
        output_mode: Some("suffix".into()),
        suffix: String::new(),
        ..Default::default()
    };
    assert!(validate_settings(&settings).is_err());
    settings.output_mode = Some("overwrite".into());
    assert!(validate_settings(&settings).is_ok());
    settings.output_mode = Some("directory".into());
    assert!(validate_settings(&settings).is_err());
    settings.output_dir = Some(tempfile::tempdir().unwrap().path().to_string_lossy().into());
    assert!(validate_settings(&settings).is_ok());
}

#[test]
fn backup_is_exact_and_never_clobbered() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "a.png");
    let original = fs::read(&path).unwrap();
    let s = Settings {
        backup: true,
        suffix: String::new(),
        ..Default::default()
    };
    let get = || {
        scan(&[path.to_string_lossy().into()], &s)
            .unwrap()
            .remove(0)
    };
    let replacement = png_bytes(16, 16, png::BitDepth::Eight);
    write_output(&get(), &s, &replacement, true).unwrap();
    assert!(write_output(&get(), &s, &original, true).is_err());
    assert_eq!(fs::read(dir.path().join("a.png.bak")).unwrap(), original);
    assert_eq!(fs::read(path).unwrap(), replacement);
}
#[test]
fn lossless_preserves_pixels_and_size_failure_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.png");
    let input = png_bytes(256, 256, png::BitDepth::Eight);
    fs::write(&path, &input).unwrap();
    let mut s = Settings {
        mode: Mode::Custom,
        speed: "lossless".into(),
        size_kb: Some(1),
        ..Default::default()
    };
    let task = scan(&[path.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    assert!(process(&task, &s).unwrap_err().contains("目标大小"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    s.size_kb = None;
    let out = process(&task, &s).unwrap();
    let bytes = fs::read(out.output_path.unwrap()).unwrap();
    assert_eq!(
        pngdeer::codec::decode(&input).unwrap().pixels,
        pngdeer::codec::decode(&bytes).unwrap().pixels
    );
}
#[test]
fn shared_index_handles_competing_exports() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "input.png");
    let s = Settings::default();
    let t = scan(&[path.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    let index = OutputIndex::default();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| write_indexed(&t, &s, b"export", false, &index).unwrap());
        }
    });
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
}
#[test]
fn smart_mode_preserves_flat_graphics() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("icon.png");
    let pixels = (0..1024)
        .map(|i| pngdeer::RGBA::new(100, 10, 20, if i % 2 == 0 { 0 } else { 255 }))
        .collect::<Vec<_>>();
    fs::write(&p, pngdeer::codec::encode_rgba(&pixels, 32, 32)).unwrap();
    let s = Settings::default();
    let task = scan(&[p.to_string_lossy().into()], &s).unwrap().remove(0);
    let out = process(&task, &s).unwrap();
    assert!(matches!(
        out.outcome.as_deref(),
        Some("original" | "lossless")
    ));
    let output = fs::read(out.output_path.unwrap()).unwrap();
    assert_eq!(pngdeer::codec::decode(&output).unwrap().pixels, pixels);
}

#[test]
fn modes_apply_per_job_without_changing_custom_quality() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    let original = jpeg_fixture();
    fs::write(&path, &original).unwrap();
    let mut s = Settings::default();
    s.jpeg.quality = 93;
    let t = scan(&[path.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    for (mode, label) in [
        (Mode::Small, "JPEG Q74"),
        (Mode::Lossless, "保留原图"),
        (Mode::Custom, "JPEG Q93"),
    ] {
        s.mode = mode;
        let done = process(&t, &s).unwrap();
        assert_eq!(done.strategy.as_deref(), Some(label));
        if mode == Mode::Lossless {
            assert_eq!(fs::read(done.output_path.unwrap()).unwrap(), original)
        }
        assert_eq!(s.jpeg.quality, 93);
    }
}
#[test]
fn png_classification_uses_edges_gradients_and_alpha() {
    let mut s = Settings::default();
    let mut img = pngdeer::codec::Bitmap {
        width: 64,
        height: 64,
        pixels: (0..4096)
            .map(|i| pngdeer::RGBA::new((i % 64) as u8, (i / 64) as u8, 0, 255))
            .collect(),
    };
    assert_eq!(strategy::png(&mut s, &img), "渐变无损");
    for (i, p) in img.pixels.iter_mut().enumerate() {
        p.r = if i % 8 == 0 { 255 } else { 0 };
        p.g = 0;
    }
    assert_eq!(strategy::png(&mut Settings::default(), &img), "边缘保护");
    img.pixels[0].a = 120;
    assert_eq!(strategy::png(&mut Settings::default(), &img), "透明无损");
}
#[test]
fn automatic_quality_depends_on_detail_and_webp_encoding() {
    let mut s = Settings::default();
    let flat = vec![[80; 4]; 64];
    let edges = (0..64)
        .map(|i| [if i % 2 == 0 { 255 } else { 0 }, 0, 0, 255])
        .collect::<Vec<_>>();
    strategy::raster(&mut s, "jpeg", 8, &flat, false);
    let q = s.jpeg.quality;
    strategy::raster(&mut s, "jpeg", 8, &edges, false);
    assert!(s.jpeg.quality > q);
    assert_eq!(strategy::raster(&mut s, "webp", 8, &edges, false), "WebP");
    assert_eq!(
        strategy::raster(&mut s, "webp", 8, &edges, true),
        "WebP 无损"
    );
}

#[test]
fn size_first_png_runs_perceptual_search_without_mutating_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "small.png");
    let original = fs::read(&path).unwrap();
    let s = Settings {
        mode: Mode::Small,
        speed: "lossless".into(),
        ..Default::default()
    };
    let task = scan(&[path.to_string_lossy().into()], &s)
        .unwrap()
        .remove(0);
    let done = process(&task, &s).unwrap();
    assert!(matches!(
        done.strategy.as_deref(),
        Some("体积优先 72" | "PNG 无损")
    ));
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(done.output_bytes.unwrap() <= task.bytes);
}

#[test]
fn parallel_scan_preserves_deterministic_order_and_deduplicates() {
    let dir = tempfile::tempdir().unwrap();
    let sub_a = dir.path().join("a");
    let sub_b = dir.path().join("b");
    let export = dir.path().join("out");
    fs::create_dir_all(&sub_a).unwrap();
    fs::create_dir_all(&sub_b).unwrap();
    fs::create_dir_all(&export).unwrap();

    let mut expected = Vec::new();
    for i in (0..18).rev() {
        let target_dir = if i % 2 == 0 { &sub_a } else { &sub_b };
        let name = format!("img_{i:02}.png");
        let p = fixture(target_dir, &name);
        expected.push(p.canonicalize().unwrap().to_string_lossy().into_owned());
    }
    fs::write(sub_a.join("notes.txt"), b"skip me").unwrap();
    expected.sort();

    let s = Settings {
        output_mode: Some("directory".into()),
        output_dir: Some(export.to_string_lossy().into()),
        suffix: String::new(),
        ..Default::default()
    };
    let inputs = vec![
        sub_b.to_string_lossy().into_owned(),
        sub_a.to_string_lossy().into_owned(),
        sub_a.join("img_00.png").to_string_lossy().into_owned(),
    ];
    let r1 = scan_report(&inputs, &s, || false).unwrap();
    let r2 = scan_report(&inputs, &s, || false).unwrap();
    let paths1: Vec<String> = r1.tasks.iter().map(|t| t.path.clone()).collect();
    let paths2: Vec<String> = r2.tasks.iter().map(|t| t.path.clone()).collect();
    assert_eq!(paths1, paths2);
    assert_eq!(paths1.len(), expected.len());
    assert_eq!(r1.report.duplicates, 1);
    assert_eq!(r2.report.duplicates, 1);
    assert!(validate_output_directory(&r1.tasks, &export.to_string_lossy()).is_ok());
    assert!(validate_output_directory(&r1.tasks, &sub_a.to_string_lossy()).is_err());
}

#[test]
fn busy_indexed_png8_classification_and_compression() {
    let w = 260usize;
    let h = 260usize;
    // Flat 128-color stripes: >64 colors and >=65,536 px, but high flat ratio -> FewOrFlat
    let flat_128 = pngdeer::codec::Bitmap {
        width: w,
        height: h,
        pixels: (0..w * h)
            .map(|i| {
                let band = ((i / (w * 2)) % 128) as u8;
                pngdeer::RGBA::new(band.wrapping_mul(2), band, 255 - band, 255)
            })
            .collect(),
    };
    assert_eq!(
        strategy::classify_png_palette(&flat_128),
        strategy::PaletteKind::FewOrFlat
    );

    // Busy 200-color dither-like pattern on 260x260 -> BusyIndexed
    let mut palette = Vec::with_capacity(200);
    for i in 0..200u32 {
        palette.push(pngdeer::RGBA::new(
            ((i * 37) % 256) as u8,
            ((i * 73) % 256) as u8,
            ((i * 131) % 256) as u8,
            255,
        ));
    }
    let busy_pixels: Vec<pngdeer::RGBA> = (0..w * h)
        .map(|i| {
            let x = i % w;
            let y = i / w;
            let idx = (x * 7 + y * 13 + ((x ^ y) % 19)) % palette.len();
            palette[idx]
        })
        .collect();
    let busy_bmp = pngdeer::codec::Bitmap {
        width: w,
        height: h,
        pixels: busy_pixels.clone(),
    };
    assert_eq!(
        strategy::classify_png_palette(&busy_bmp),
        strategy::PaletteKind::BusyIndexed
    );

    // Real process check: busy PNG-8 should not be forced into 少色无损 in Smart mode,
    // and Small mode should use the dedicated 58 target.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("busy_png8.png");
    fs::write(&path, pngdeer::codec::encode_rgba(&busy_pixels, w, h)).unwrap();
    let smart = Settings::default();
    let task = scan(&[path.to_string_lossy().into()], &smart)
        .unwrap()
        .remove(0);
    let done_smart = process(&task, &smart).unwrap();
    assert_ne!(done_smart.strategy.as_deref(), Some("少色无损"));

    let small = Settings {
        mode: Mode::Small,
        ..Default::default()
    };
    let done_small = process(&task, &small).unwrap();
    assert!(matches!(
        done_small.strategy.as_deref(),
        Some("体积优先 58" | "PNG 无损")
    ));
}
