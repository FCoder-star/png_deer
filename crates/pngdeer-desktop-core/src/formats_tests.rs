use super::*;

fn pixels() -> Vec<[u8; 4]> {
    (0..128)
        .map(|n| {
            [
                (n * 13) as u8,
                (n * 7) as u8,
                (n * 3) as u8,
                if n % 3 == 0 { 0 } else { n as u8 * 2 },
            ]
        })
        .collect()
}
fn webp_fixture(lossless: bool) -> Vec<u8> {
    let bytes: Vec<u8> = pixels().into_iter().flatten().collect();
    let mut c = webp::WebPConfig::new().unwrap();
    c.lossless = i32::from(lossless);
    c.exact = 1;
    c.alpha_quality = 100;
    webp::Encoder::from_rgba(&bytes, 16, 8)
        .encode_advanced(&c)
        .unwrap()
        .to_vec()
}
#[test]
fn webp_lossless_keeps_hidden_rgb_and_alpha() {
    let input = webp_fixture(true);
    let out = compress(&input, "webp", 85, "preserve", 80).unwrap();
    let i = inspect(&out).unwrap();
    assert_eq!(i.webp_encoding.as_deref(), Some("lossless"));
    assert_eq!(decode(&input, &i).unwrap(), decode(&out, &i).unwrap());
}
#[test]
fn webp_lossy_preserves_alpha() {
    let input = webp_fixture(false);
    let out = compress(&input, "webp", 85, "preserve", 60).unwrap();
    let i = inspect(&input).unwrap();
    assert_eq!(
        decode(&input, &i)
            .unwrap()
            .iter()
            .map(|p| p[3])
            .collect::<Vec<_>>(),
        decode(&out, &i)
            .unwrap()
            .iter()
            .map(|p| p[3])
            .collect::<Vec<_>>()
    );
}
#[test]
fn jpeg_roundtrip_and_preview() {
    let i = info("jpeg", 16, 8, false, 1, None);
    let m = Metadata {
        orientation: 1,
        sampling: vec![(1, 1); 3],
        ..Default::default()
    };
    let input = jpeg_encode(&pixels(), &i, &m, 95).unwrap();
    let output = compress(&input, "jpeg", 85, "preserve", 80).unwrap();
    assert_eq!(inspect(&output).unwrap().width, 16);
    let (png, w, h) = preview(&output, Some(4)).unwrap();
    assert_eq!((w, h), (4, 2));
    assert!(png.starts_with(b"\x89PNG"));
}
#[test]
fn truncated_inputs_fail() {
    let mut input = webp_fixture(true);
    input.pop();
    assert!(inspect(&input).is_err());
    assert!(inspect(&[255, 216, 255, 192, 0, 1]).is_err());
}

fn exif(value: u8) -> Vec<u8> {
    let mut data = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    data.extend([value, 0, 0, 0, 0, 0, 0, 0]);
    data
}
#[test]
fn orientation_all_eight_preview_corner_positions() {
    let base = webp_fixture(true);
    let original = decode(&base, &inspect(&base).unwrap()).unwrap();
    // Top-left source coordinate for each EXIF orientation, independently specified.
    let corner = [
        (0, 0),
        (15, 0),
        (15, 7),
        (0, 7),
        (0, 0),
        (0, 7),
        (15, 7),
        (15, 0),
    ];
    for orientation in 1..=8 {
        let m = Metadata {
            orientation,
            webp: vec![(*b"EXIF", exif(orientation))],
            ..Default::default()
        };
        let input = webp_mux(&base, &m).unwrap();
        let output = compress(&input, "webp", 85, "preserve", 80).unwrap();
        let (png, w, h) = preview(&output, None).unwrap();
        assert_eq!((w, h), if orientation >= 5 { (8, 16) } else { (16, 8) });
        let decoded = pngdeer::codec::decode(&png).unwrap();
        let (x, y) = corner[orientation as usize - 1];
        let expected = original[y * 16 + x];
        let p = decoded.pixels[0];
        assert_eq!([p.r, p.g, p.b, p.a], expected, "orientation {orientation}");
    }
}
#[test]
fn metadata_icc_exif_xmp_survives_webp_mux() {
    let base = webp_fixture(true);
    let icc = lcms2::Profile::new_srgb().icc().unwrap();
    let m = Metadata {
        orientation: 6,
        webp: vec![
            (*b"ICCP", icc.clone()),
            (*b"EXIF", exif(6)),
            (*b"XMP ", b"<xmp/>".to_vec()),
        ],
        ..Default::default()
    };
    let input = webp_mux(&base, &m).unwrap();
    let out = compress(&input, "webp", 85, "preserve", 80).unwrap();
    let (i, meta) = parse(&out).unwrap();
    assert_eq!(i.orientation, 6);
    assert_eq!(meta.icc, Some(icc));
    assert_eq!(meta.webp, m.webp);
    assert!(preview(&out, Some(4)).is_ok());
}
#[test]
fn jpeg_orientation_icc_sampling_and_grayscale() {
    let icc = lcms2::Profile::new_srgb().icc().unwrap();
    let mut segment = b"ICC_PROFILE\0\x01\x01".to_vec();
    segment.extend(&icc);
    let m = Metadata {
        orientation: 6,
        sampling: vec![(2, 1), (1, 1), (1, 1)],
        jpeg: vec![(0xe1, exif(6)), (0xe2, segment)],
        ..Default::default()
    };
    let i = info("jpeg", 16, 8, false, 6, None);
    let input = jpeg_encode(&pixels(), &i, &m, 95).unwrap();
    let out = compress(&input, "jpeg", 85, "preserve", 80).unwrap();
    let (oi, om) = parse(&out).unwrap();
    assert_eq!(oi.orientation, 6);
    assert_eq!(om.sampling, m.sampling);
    assert_eq!(om.icc, Some(icc));
    assert_eq!(preview(&out, Some(8)).unwrap().1, 4);
    let gray = Metadata {
        orientation: 1,
        sampling: vec![(1, 1)],
        grayscale: true,
        ..Default::default()
    };
    let input = jpeg_encode(&pixels(), &i, &gray, 95).unwrap();
    let out = compress(&input, "jpeg", 85, "preserve", 80).unwrap();
    assert!(parse(&out).unwrap().1.grayscale);
}
#[test]
fn jpeg_corrupt_entropy_is_failure_not_silent_repair() {
    let i = info("jpeg", 16, 8, false, 1, None);
    let m = Metadata {
        orientation: 1,
        sampling: vec![(1, 1); 3],
        ..Default::default()
    };
    let mut input = jpeg_encode(&pixels(), &i, &m, 95).unwrap();
    let sos = input.windows(2).position(|p| p == [255, 218]).unwrap();
    let len = u16::from_be_bytes([input[sos + 2], input[sos + 3]]) as usize;
    input.truncate(sos + 2 + len);
    input.extend([255, 217]);
    assert!(compress(&input, "jpeg", 85, "preserve", 80).is_err());
}
#[test]
fn malformed_metadata_and_animation_flags_rejected() {
    let base = webp_fixture(true);
    let mut invalid = base.clone();
    invalid.extend(b"junk");
    assert!(inspect(&invalid).is_err());
    let m = Metadata {
        webp: vec![(*b"EXIF", exif(9))],
        ..Default::default()
    };
    let invalid = webp_mux(&base, &m).unwrap();
    assert!(inspect(&invalid).is_err());
    let m = Metadata {
        webp: vec![(*b"XMP ", b"x".to_vec())],
        ..Default::default()
    };
    let mut animation = webp_mux(&base, &m).unwrap();
    animation[20] |= 2;
    assert!(inspect(&animation).unwrap_err().contains("动画"));
}

#[test]
fn unknown_webp_chunks_and_oversize_header_are_rejected() {
    let mut input = webp_fixture(true);
    input.extend(b"JUNK\x02\0\0\0xx");
    let length = (input.len() - 8) as u32;
    input[4..8].copy_from_slice(&length.to_le_bytes());
    assert!(inspect(&input).unwrap_err().contains("不支持安全保留"));
    let i = info("jpeg", 16, 8, false, 1, None);
    let m = Metadata {
        orientation: 1,
        sampling: vec![(1, 1); 3],
        ..Default::default()
    };
    let mut jpeg = jpeg_encode(&pixels(), &i, &m, 90).unwrap();
    let frame = jpeg.windows(2).position(|p| p == [255, 194]).unwrap();
    jpeg[frame + 5..frame + 9].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
    assert!(inspect(&jpeg).unwrap_err().contains("2000"));
}
#[test]
fn malformed_icc_is_rejected_and_preview_tagged_srgb() {
    let base = webp_fixture(true);
    let m = Metadata {
        webp: vec![(*b"ICCP", vec![0; 128])],
        ..Default::default()
    };
    let invalid = webp_mux(&base, &m).unwrap();
    assert!(inspect(&invalid).unwrap_err().contains("ICC"));
    let (preview, _, _) = preview(&base, Some(8)).unwrap();
    assert_eq!(&preview[37..42], b"sRGB\0");
    assert_eq!(
        crc32fast::hash(&preview[37..42]),
        u32::from_be_bytes(preview[42..46].try_into().unwrap())
    );
}

#[test]
fn icc_inplace_preview_preserves_alpha_and_decoder_scaling_matches_dimensions() {
    // 128x64 WebP with varying alpha + ICC + orientation 6
    let src_pixels: Vec<[u8; 4]> = (0..128 * 64)
        .map(|n| {
            [
                ((n * 11) % 256) as u8,
                ((n * 7) % 256) as u8,
                ((n * 3) % 256) as u8,
                (n % 256) as u8,
            ]
        })
        .collect();
    let mut cfg = webp::WebPConfig::new().unwrap();
    cfg.lossless = 1;
    cfg.exact = 1;
    cfg.alpha_quality = 100;
    let raw_webp = webp::Encoder::from_rgba(src_pixels.as_flattened(), 128, 64)
        .encode_advanced(&cfg)
        .unwrap()
        .to_vec();
    let icc = lcms2::Profile::new_srgb().icc().unwrap();
    let webp_icc = webp_mux(
        &raw_webp,
        &Metadata {
            orientation: 1,
            webp: vec![(*b"ICCP", icc.clone())],
            ..Default::default()
        },
    )
    .unwrap();
    let (full_png, fw, fh) = preview(&webp_icc, None).unwrap();
    assert_eq!((fw, fh), (128, 64));
    let decoded_full = pngdeer::codec::decode(&full_png).unwrap();
    assert_eq!(
        decoded_full.pixels.iter().map(|p| p.a).collect::<Vec<_>>(),
        src_pixels.iter().map(|p| p[3]).collect::<Vec<_>>()
    );

    // Oriented scaled WebP thumbnail
    let webp_rot = webp_mux(
        &raw_webp,
        &Metadata {
            orientation: 6,
            webp: vec![(*b"ICCP", icc), (*b"EXIF", exif(6))],
            ..Default::default()
        },
    )
    .unwrap();
    let (thumb_webp, tw, th) = preview(&webp_rot, Some(32)).unwrap();
    assert_eq!((tw, th), (16, 32));
    let dec_tw = pngdeer::codec::decode(&thumb_webp).unwrap();
    assert_eq!((dec_tw.width, dec_tw.height), (16, 32));

    // Scaled JPEG thumbnail exercising mozjpeg IDCT downscaling
    let jpeg_info = info("jpeg", 128, 64, false, 6, None);
    let jpeg_meta = Metadata {
        orientation: 6,
        sampling: vec![(1, 1); 3],
        jpeg: vec![(0xe1, exif(6))],
        ..Default::default()
    };
    let jpeg_bytes = jpeg_encode(&src_pixels, &jpeg_info, &jpeg_meta, 90).unwrap();
    let (thumb_jpg, jw, jh) = preview(&jpeg_bytes, Some(32)).unwrap();
    assert_eq!((jw, jh), (16, 32));
    let dec_tj = pngdeer::codec::decode(&thumb_jpg).unwrap();
    assert_eq!((dec_tj.width, dec_tj.height), (16, 32));
}
