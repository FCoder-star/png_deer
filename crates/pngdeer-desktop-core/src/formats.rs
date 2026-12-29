//! Bounded JPEG / static WebP adapters. Output coordinates and metadata are preserved;
//! only display previews are oriented and color-managed to sRGB.
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

const MAX_METADATA: usize = 16 * 1024 * 1024;
const MAX_SEGMENTS: usize = 4096;

#[derive(Clone, Debug)]
pub struct FormatInfo {
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub bit_depth: u8,
    pub has_alpha: bool,
    pub animated: bool,
    pub orientation: u8,
    pub webp_encoding: Option<String>,
}
#[derive(Default)]
struct Metadata {
    jpeg: Vec<(u8, Vec<u8>)>,
    webp: Vec<([u8; 4], Vec<u8>)>,
    icc: Option<Vec<u8>>,
    orientation: u8,
    sampling: Vec<(i32, i32)>,
    grayscale: bool,
}
fn bounds(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > crate::MAX_PIXELS {
        return Err("图片尺寸无效或超过 2000 万像素限制".into());
    }
    Ok(())
}
fn info(
    format: &'static str,
    w: u32,
    h: u32,
    alpha: bool,
    orientation: u8,
    lossless: Option<bool>,
) -> FormatInfo {
    let (dw, dh) = if orientation >= 5 { (h, w) } else { (w, h) };
    FormatInfo {
        format,
        width: w,
        height: h,
        display_width: dw,
        display_height: dh,
        bit_depth: 8,
        has_alpha: alpha,
        animated: false,
        orientation,
        webp_encoding: lossless.map(|v| if v { "lossless" } else { "lossy" }.into()),
    }
}
fn exif_orientation(bytes: &[u8]) -> Result<u8, String> {
    let data = bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes);
    if data.len() < 8 {
        return Err("EXIF 数据截断".into());
    }
    let le = match &data[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err("EXIF 字节序无效".into()),
    };
    let u16at = |p: usize| -> Result<u16, String> {
        let a: [u8; 2] = data
            .get(p..p + 2)
            .ok_or("EXIF 数据截断")?
            .try_into()
            .unwrap();
        Ok(if le {
            u16::from_le_bytes(a)
        } else {
            u16::from_be_bytes(a)
        })
    };
    let u32at = |p: usize| -> Result<u32, String> {
        let a: [u8; 4] = data
            .get(p..p + 4)
            .ok_or("EXIF 数据截断")?
            .try_into()
            .unwrap();
        Ok(if le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    };
    if u16at(2)? != 42 {
        return Err("不支持的 EXIF TIFF 变体".into());
    }
    let offset = u32at(4)? as usize;
    let count = u16at(offset)? as usize;
    if count > 1024
        || offset
            .checked_add(2 + count * 12 + 4)
            .is_none_or(|end| end > data.len())
    {
        return Err("EXIF 目录无效或过大".into());
    }
    let mut result = None;
    for n in 0..count {
        let p = offset + 2 + n * 12;
        if u16at(p)? == 0x112 {
            if result.is_some() || u16at(p + 2)? != 3 || u32at(p + 4)? != 1 {
                return Err("EXIF 方向字段无效".into());
            }
            let v = u16at(p + 8)?;
            if !(1..=8).contains(&v) {
                return Err("EXIF 方向值无效".into());
            }
            result = Some(v as u8);
        }
    }
    Ok(result.unwrap_or(1))
}
fn validate_icc(data: &[u8]) -> Result<(), String> {
    if data.len() < 128
        || data.len() > MAX_METADATA
        || u32::from_be_bytes(data[..4].try_into().unwrap()) as usize != data.len()
        || &data[36..40] != b"acsp"
    {
        return Err("ICC 色彩配置损坏".into());
    }
    let p = lcms2::Profile::new_icc(data).map_err(|e| format!("ICC 无法读取：{e}"))?;
    if p.color_space() != lcms2::ColorSpaceSignature::RgbData {
        return Err("不支持非 RGB 的 ICC 色彩配置".into());
    }
    let _: lcms2::Transform<[u8; 3], [u8; 3]> = lcms2::Transform::new(
        &p,
        lcms2::PixelFormat::RGB_8,
        &lcms2::Profile::new_srgb(),
        lcms2::PixelFormat::RGB_8,
        lcms2::Intent::Perceptual,
    )
    .map_err(|e| format!("不支持此 ICC 颜色转换：{e}"))?;
    Ok(())
}
fn jpeg_header(data: &[u8]) -> Result<(FormatInfo, Metadata), String> {
    if !data.starts_with(&[255, 216]) {
        return Err("JPEG 文件签名无效".into());
    }
    let mut m = Metadata {
        orientation: 1,
        ..Default::default()
    };
    let mut pos = 2;
    let mut entropy = false;
    let mut frame = None;
    let mut segments = 0;
    let mut meta_len = 0;
    let mut ended = false;
    let mut icc_parts = BTreeMap::new();
    let mut icc_total = None;
    let mut exif_seen = false;
    while pos < data.len() {
        if entropy {
            while pos < data.len() && data[pos] != 255 {
                pos += 1;
            }
            if pos >= data.len() {
                break;
            }
        }
        if data[pos] != 255 {
            return Err("JPEG 标记边界无效".into());
        }
        while pos < data.len() && data[pos] == 255 {
            pos += 1;
        }
        let marker = *data.get(pos).ok_or("JPEG 标记截断")?;
        pos += 1;
        if entropy && (marker == 0 || (0xd0..=0xd7).contains(&marker)) {
            continue;
        }
        entropy = false;
        segments += 1;
        if segments > MAX_SEGMENTS {
            return Err("JPEG 标记数量超过限制".into());
        }
        if marker == 0xd9 {
            ended = true;
            break;
        }
        if marker == 0xd8 || marker == 0 || marker == 1 || (0xd0..=0xd7).contains(&marker) {
            return Err("JPEG 标记结构无效".into());
        }
        let size = u16::from_be_bytes(
            data.get(pos..pos + 2)
                .ok_or("JPEG 段截断")?
                .try_into()
                .unwrap(),
        ) as usize;
        if size < 2 {
            return Err("JPEG 段长度无效".into());
        }
        let payload = data.get(pos + 2..pos + size).ok_or("JPEG 段内容截断")?;
        pos += size;
        if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
            if ![0xc0, 0xc2].contains(&marker) {
                return Err("不支持此 JPEG 编码变体（仅 8 位 baseline/progressive）".into());
            }
            if frame.is_some() || payload.len() < 6 || payload[0] != 8 {
                return Err("不支持此 JPEG 位深或帧结构".into());
            }
            let h = u16::from_be_bytes([payload[1], payload[2]]) as u32;
            let w = u16::from_be_bytes([payload[3], payload[4]]) as u32;
            bounds(w, h)?;
            let nc = payload[5] as usize;
            if nc != 1 && nc != 3 {
                return Err("不支持 CMYK/YCCK 或多分量 JPEG".into());
            }
            if payload.len() != 6 + 3 * nc {
                return Err("JPEG 帧长度无效".into());
            }
            m.grayscale = nc == 1;
            for c in payload[6..].as_chunks::<3>().0 {
                let h = c[1] >> 4;
                let v = c[1] & 15;
                if h == 0 || v == 0 || h > 4 || v > 4 {
                    return Err("JPEG 色度采样无效".into());
                }
                m.sampling.push((h.into(), v.into()));
            }
            frame = Some((w, h));
        }
        if marker == 0xcc {
            return Err("不支持算术编码 JPEG".into());
        }
        if (0xe0..=0xef).contains(&marker) || marker == 0xfe {
            meta_len += payload.len();
            if meta_len > MAX_METADATA {
                return Err("JPEG 元数据超过 16 MiB".into());
            }
            match marker {
                0xe0 if payload.starts_with(b"JFIF\0") || payload.starts_with(b"JFXX\0") => {}
                0xe1 if payload.starts_with(b"Exif\0\0") => {
                    if exif_seen {
                        return Err("重复 EXIF 数据".into());
                    }
                    exif_seen = true;
                    m.orientation = exif_orientation(payload)?;
                }
                0xe1 if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0")
                    || payload.starts_with(b"http://ns.adobe.com/xmp/extension/\0") => {}
                0xe2 if payload.starts_with(b"ICC_PROFILE\0") => {
                    if payload.len() < 14
                        || payload[12] == 0
                        || payload[13] == 0
                        || payload[12] > payload[13]
                    {
                        return Err("JPEG ICC 分片无效".into());
                    }
                    if icc_total.is_some_and(|v| v != payload[13])
                        || icc_parts
                            .insert(payload[12], payload[14..].to_vec())
                            .is_some()
                    {
                        return Err("JPEG ICC 分片重复或不一致".into());
                    }
                    icc_total = Some(payload[13]);
                }
                0xee if payload.starts_with(b"Adobe") => {
                    if payload.len() != 12 || payload[11] > 1 {
                        return Err("不支持此 Adobe JPEG 色彩变体".into());
                    }
                }
                0xed | 0xfe => {}
                _ => {
                    return Err(format!(
                        "不支持安全保留 JPEG APP{} 元数据",
                        marker.saturating_sub(0xe0)
                    ))
                }
            }
            m.jpeg.push((marker, payload.to_vec()));
        }
        if marker == 0xda {
            if frame.is_none() {
                return Err("JPEG 扫描缺少帧头".into());
            }
            entropy = true;
        }
    }
    if !ended || pos != data.len() {
        return Err("JPEG 缺少结束标记或含附加数据".into());
    }
    let (w, h) = frame.ok_or("JPEG 缺少图像帧")?;
    if let Some(n) = icc_total {
        if icc_parts.len() != n as usize {
            return Err("JPEG ICC 分片缺失".into());
        }
        let all: Vec<u8> = icc_parts.into_values().flatten().collect();
        validate_icc(&all)?;
        if m.grayscale {
            return Err("不支持带 RGB ICC 的灰度 JPEG".into());
        }
        m.icc = Some(all);
    }
    Ok((info("jpeg", w, h, false, m.orientation, None), m))
}
type RiffChunk<'a> = ([u8; 4], &'a [u8]);
fn riff_chunks(data: &[u8]) -> Result<Vec<RiffChunk<'_>>, String> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return Err("WebP 文件签名无效".into());
    }
    if u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize != data.len() - 8 {
        return Err("WebP RIFF 长度不一致".into());
    }
    let mut pos = 12;
    let mut chunks = Vec::new();
    while pos < data.len() {
        if chunks.len() >= MAX_SEGMENTS || data.len() - pos < 8 {
            return Err("WebP chunk 截断或过多".into());
        }
        let tag = data[pos..pos + 4].try_into().unwrap();
        let len = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(len))
            .ok_or("WebP chunk 长度溢出")?;
        let bytes = data.get(pos + 8..end).ok_or("WebP chunk 内容截断")?;
        pos = end + (len & 1);
        if pos > data.len() || (len & 1 == 1 && data[end] != 0) {
            return Err("WebP padding 无效".into());
        }
        chunks.push((tag, bytes));
    }
    Ok(chunks)
}
fn webp_header(data: &[u8]) -> Result<(FormatInfo, Metadata), String> {
    let chunks = riff_chunks(data)?;
    let mut m = Metadata {
        orientation: 1,
        ..Default::default()
    };
    let mut seen = BTreeMap::new();
    let mut meta_len = 0;
    for (i, (tag, payload)) in chunks.iter().enumerate() {
        if seen.insert(*tag, ()).is_some() {
            return Err("WebP 包含重复 chunk".into());
        }
        match tag {
            b"ANIM" | b"ANMF" => return Err("不支持动画 WebP".into()),
            b"VP8X" => {
                if i != 0
                    || payload.len() != 10
                    || payload[0] & 0xc1 != 0
                    || payload[1..4] != [0, 0, 0]
                {
                    return Err("WebP VP8X 标志或顺序无效".into());
                }
                if payload[0] & 2 != 0 {
                    return Err("不支持动画 WebP".into());
                }
            }
            b"VP8 " | b"VP8L" | b"ALPH" => {}
            b"ICCP" | b"EXIF" | b"XMP " => {
                meta_len += payload.len();
                if meta_len > MAX_METADATA {
                    return Err("WebP 元数据超过 16 MiB".into());
                }
                m.webp.push((*tag, payload.to_vec()));
                if tag == b"EXIF" {
                    m.orientation = exif_orientation(payload)?;
                }
                if tag == b"ICCP" {
                    validate_icc(payload)?;
                    m.icc = Some(payload.to_vec());
                }
            }
            _ => {
                return Err(format!(
                    "不支持安全保留 WebP chunk {}",
                    String::from_utf8_lossy(tag)
                ))
            }
        }
    }
    if seen.contains_key(b"VP8 ") == seen.contains_key(b"VP8L") {
        return Err("WebP 图像块缺失或重复".into());
    }
    if let Some((_, x)) = chunks.iter().find(|(t, _)| t == b"VP8X") {
        for (tag, flag) in [(*b"ICCP", 0x20), (*b"EXIF", 8), (*b"XMP ", 4)] {
            if (x[0] & flag != 0) != seen.contains_key(&tag) {
                return Err("WebP 元数据标志不一致".into());
            }
        }
    } else if !m.webp.is_empty() || seen.contains_key(b"ALPH") {
        return Err("WebP 扩展信息缺少 VP8X".into());
    }
    let f = webp::BitstreamFeatures::new(data).ok_or("WebP 图像头无法解码")?;
    if f.has_animation() {
        return Err("不支持动画 WebP".into());
    }
    bounds(f.width(), f.height())?;
    if f.width() > 16383 || f.height() > 16383 {
        return Err("不支持 WebP 单边超过 16383 像素".into());
    }
    if let Some((_, x)) = chunks.iter().find(|(t, _)| t == b"VP8X") {
        let w = 1 + u32::from_le_bytes([x[4], x[5], x[6], 0]);
        let h = 1 + u32::from_le_bytes([x[7], x[8], x[9], 0]);
        if (w, h) != (f.width(), f.height()) || (x[0] & 0x10 != 0) != f.has_alpha() {
            return Err("WebP 画布尺寸或透明标志不一致".into());
        }
    }
    let lossless = seen.contains_key(b"VP8L");
    if lossless && seen.contains_key(b"ALPH") {
        return Err("WebP 无损图像不应含独立 ALPH".into());
    }
    Ok((
        info(
            "webp",
            f.width(),
            f.height(),
            f.has_alpha(),
            m.orientation,
            Some(lossless),
        ),
        m,
    ))
}
fn parse(data: &[u8]) -> Result<(FormatInfo, Metadata), String> {
    if data.len() as u64 > crate::MAX_INPUT_BYTES {
        return Err("文件超过 128 MiB 限制".into());
    }
    if data.starts_with(&[255, 216]) {
        jpeg_header(data)
    } else if data.starts_with(b"RIFF") {
        webp_header(data)
    } else {
        Err("不支持的图片格式或文件签名损坏".into())
    }
}
pub fn inspect(data: &[u8]) -> Result<FormatInfo, String> {
    parse(data).map(|(i, _)| i)
}
fn jpeg_guard<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f))
        .map_err(|_| "JPEG 编解码失败（数据损坏或编码器错误）".to_string())?
}
extern "C-unwind" fn jpeg_error(_info: &mut mozjpeg_sys::jpeg_common_struct) {
    std::panic::resume_unwind(Box::new("JPEG 编解码错误"));
}
extern "C-unwind" fn jpeg_message(info: &mut mozjpeg_sys::jpeg_common_struct, level: i32) {
    // libjpeg can otherwise silently repair truncated/corrupt entropy data.
    if level < 0 {
        jpeg_error(info);
    }
}
fn strict_jpeg_errors() -> mozjpeg_sys::jpeg_error_mgr {
    // Initialize all fields with the library's defaults, then replace the fatal
    // and warning callbacks. C-unwind matches mozjpeg-sys's enabled ABI.
    let mut error = unsafe { std::mem::zeroed() };
    unsafe {
        mozjpeg_sys::jpeg_std_error(&mut error);
    }
    error.error_exit = Some(jpeg_error);
    error.emit_message = Some(jpeg_message);
    error
}
pub(super) fn decode(data: &[u8], i: &FormatInfo) -> Result<Vec<[u8; 4]>, String> {
    let pixels = if i.format == "jpeg" {
        jpeg_guard(|| {
            let decoder = mozjpeg::Decompress::with_err(strict_jpeg_errors())
                .from_mem(data)
                .map_err(|e| format!("JPEG 解码失败：{e}"))?;
            if !matches!(
                decoder.color_space(),
                mozjpeg::ColorSpace::JCS_RGB
                    | mozjpeg::ColorSpace::JCS_YCbCr
                    | mozjpeg::ColorSpace::JCS_GRAYSCALE
            ) {
                return Err("不支持此 JPEG 色彩空间".into());
            }
            let mut d = decoder.rgba().map_err(|e| e.to_string())?;
            let pixels = d.read_scanlines::<[u8; 4]>().map_err(|e| e.to_string())?;
            d.finish().map_err(|e| e.to_string())?;
            Ok(pixels)
        })?
    } else {
        let d = webp::Decoder::new(data)
            .decode()
            .ok_or("WebP 像素解码失败")?;
        if d.is_alpha() {
            d.as_chunks::<4>().0.to_vec()
        } else {
            d.as_chunks::<3>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2], 255])
                .collect()
        }
    };
    if pixels.len() != i.width as usize * i.height as usize {
        return Err("解码像素数量与图像尺寸不符".into());
    }
    Ok(pixels)
}
fn jpeg_encode(pixels: &[[u8; 4]], i: &FormatInfo, m: &Metadata, q: u8) -> Result<Vec<u8>, String> {
    jpeg_guard(|| {
        let colorspace = if m.grayscale {
            mozjpeg::ColorSpace::JCS_GRAYSCALE
        } else {
            mozjpeg::ColorSpace::JCS_RGB
        };
        let mut c = mozjpeg::Compress::new(colorspace);
        c.set_size(i.width as usize, i.height as usize);
        c.set_quality(q.into());
        c.set_progressive_mode();
        // No extra chroma subsampling: preserve the source sampling ratios.
        for (c, (h, v)) in c.components_mut().iter_mut().zip(&m.sampling) {
            c.h_samp_factor = *h;
            c.v_samp_factor = *v;
        }
        let mut c = c.start_compress(Vec::new()).map_err(|e| e.to_string())?;
        let bytes: Vec<u8> = if m.grayscale {
            pixels.iter().map(|p| p[0]).collect()
        } else {
            pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
        };
        c.write_scanlines(&bytes).map_err(|e| e.to_string())?;
        let raw = c.finish().map_err(|e| e.to_string())?;
        // Encoder-generated APP0/APP14 describe its color transform; never copy stale Adobe flags.
        let mut out = raw[..2].to_vec();
        for (tag, payload) in &m.jpeg {
            if *tag == 0xee {
                continue;
            }
            out.extend([255, *tag]);
            out.extend(((payload.len() + 2) as u16).to_be_bytes());
            out.extend(payload);
        }
        // Retain source JFIF density/thumbnail when present. The generated
        // JPEG uses YCbCr (or gray), so this marker remains valid.
        let has_jfif = m.jpeg.iter().any(|(tag, _)| *tag == 0xe0);
        let start = if has_jfif && raw.get(2..4) == Some(&[255, 224]) {
            4 + u16::from_be_bytes([raw[4], raw[5]]) as usize
        } else {
            2
        };
        out.extend(&raw[start..]);
        Ok(out)
    })
}
struct Mux(*mut libwebp_sys::WebPMux);
impl Drop for Mux {
    fn drop(&mut self) {
        unsafe { libwebp_sys::WebPMuxDelete(self.0) }
    }
}
fn webp_mux(data: &[u8], m: &Metadata) -> Result<Vec<u8>, String> {
    if m.webp.is_empty() {
        return Ok(data.to_vec());
    }
    let input = libwebp_sys::WebPData {
        bytes: data.as_ptr(),
        size: data.len(),
    };
    // libwebp copies every supplied slice; owner stays alive until assembly is finished.
    let mux = Mux(unsafe {
        libwebp_sys::WebPMuxCreateInternal(&input, 1, libwebp_sys::WebPGetMuxABIVersion())
    });
    if mux.0.is_null() {
        return Err("WebP 容器创建失败".into());
    }
    for (tag, bytes) in &m.webp {
        let cc = [tag[0], tag[1], tag[2], tag[3], 0];
        let chunk = libwebp_sys::WebPData {
            bytes: bytes.as_ptr(),
            size: bytes.len(),
        };
        if unsafe { libwebp_sys::WebPMuxSetChunk(mux.0, cc.as_ptr().cast(), &chunk, 1) }
            != libwebp_sys::WebPMuxError::WEBP_MUX_OK
        {
            return Err("WebP 元数据写入失败".into());
        }
    }
    let mut out = libwebp_sys::WebPData {
        bytes: std::ptr::null(),
        size: 0,
    };
    let result = unsafe { libwebp_sys::WebPMuxAssemble(mux.0, &mut out) };
    if result != libwebp_sys::WebPMuxError::WEBP_MUX_OK {
        unsafe { libwebp_sys::WebPDataClear(&mut out) };
        return Err("WebP 容器组装失败".into());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.bytes, out.size).to_vec() };
    unsafe { libwebp_sys::WebPDataClear(&mut out) };
    Ok(bytes)
}
pub fn compress(
    data: &[u8],
    format: &str,
    jpeg_quality: u8,
    webp_mode: &str,
    webp_quality: u8,
) -> Result<Vec<u8>, String> {
    if jpeg_quality > 100
        || webp_quality > 100
        || !["preserve", "lossless", "lossy"].contains(&webp_mode)
    {
        return Err("编码设置无效".into());
    }
    let info = inspect(data)?;
    if info.format != format {
        return Err("输入格式与任务格式不一致".into());
    }
    let pixels = decode(data, &info)?;
    encode_decoded(data, format, jpeg_quality, webp_mode, webp_quality, &pixels)
}
pub(super) fn encode_decoded(
    data: &[u8],
    format: &str,
    jpeg_quality: u8,
    webp_mode: &str,
    webp_quality: u8,
    pixels: &[[u8; 4]],
) -> Result<Vec<u8>, String> {
    let (i, m) = parse(data)?;
    if i.format != format {
        return Err("输入格式与任务格式不一致".into());
    }
    let lossless = webp_mode == "lossless"
        || (webp_mode == "preserve" && i.webp_encoding.as_deref() == Some("lossless"));
    let out = if format == "jpeg" {
        jpeg_encode(pixels, &i, &m, jpeg_quality)?
    } else {
        let bytes: Vec<u8> = pixels.iter().flatten().copied().collect();
        let mut config = webp::WebPConfig::new().map_err(|_| "WebP 配置初始化失败")?;
        config.lossless = i32::from(lossless);
        config.quality = if lossless { 75.0 } else { webp_quality.into() };
        config.method = 4;
        config.exact = 1;
        config.alpha_quality = 100;
        config.near_lossless = 100;
        let encoded = webp::Encoder::from_rgba(&bytes, i.width, i.height)
            .encode_advanced(&config)
            .map_err(|e| format!("WebP 编码失败：{e:?}"))?;
        webp_mux(&encoded, &m)?
    };
    let (oi, om) = parse(&out)?;
    if (oi.width, oi.height, oi.orientation) != (i.width, i.height, i.orientation)
        || om.icc != m.icc
    {
        return Err("输出尺寸、方向或 ICC 校验失败".into());
    }
    if format == "jpeg" {
        let source_has_app0 = m.jpeg.iter().any(|(tag, _)| *tag == 0xe0);
        let metadata = |m: &Metadata| {
            m.jpeg
                .iter()
                .filter(|(tag, _)| *tag != 0xee && (*tag != 0xe0 || source_has_app0))
                .cloned()
                .collect::<Vec<_>>()
        };
        if metadata(&m) != metadata(&om) {
            return Err("JPEG 元数据校验失败".into());
        }
    } else {
        let source: BTreeMap<_, _> = m.webp.iter().cloned().collect();
        let output: BTreeMap<_, _> = om.webp.iter().cloned().collect();
        if source != output {
            return Err("WebP 元数据校验失败".into());
        }
    }
    let decoded = decode(&out, &oi)?;
    if format == "webp"
        && (pixels.iter().zip(&decoded).any(|(a, b)| a[3] != b[3])
            || (lossless && pixels != decoded))
    {
        return Err("WebP 透明通道或无损像素校验失败".into());
    }
    Ok(out)
}
pub fn preview(data: &[u8], max_side: Option<u32>) -> Result<(Vec<u8>, u32, u32), String> {
    if max_side.is_some_and(|s| s == 0 || s > 2048) {
        return Err("预览边长须为 1–2048".into());
    }
    let (i, m) = parse(data)?;
    let pixels = decode(data, &i)?;
    let scale = max_side.map_or(1.0, |side| {
        (side as f64 / i.display_width.max(i.display_height) as f64).min(1.0)
    });
    let w = ((i.display_width as f64 * scale).round() as u32).max(1);
    let h = ((i.display_height as f64 * scale).round() as u32).max(1);
    let mut display = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h {
        for x in 0..w {
            let dx = x as u64 * i.display_width as u64 / w as u64;
            let dy = y as u64 * i.display_height as u64 / h as u64;
            let sw = i.width as u64;
            let sh = i.height as u64;
            let (sx, sy) = match i.orientation {
                2 => (sw - 1 - dx, dy),
                3 => (sw - 1 - dx, sh - 1 - dy),
                4 => (dx, sh - 1 - dy),
                5 => (dy, dx),
                6 => (dy, sh - 1 - dx),
                7 => (sw - 1 - dy, sh - 1 - dx),
                8 => (sw - 1 - dy, dx),
                _ => (dx, dy),
            };
            display.push(pixels[(sy * sw + sx) as usize]);
        }
    }
    drop(pixels);
    if let Some(icc) = m.icc {
        let profile = lcms2::Profile::new_icc(&icc).map_err(|e| e.to_string())?;
        let transform: lcms2::Transform<[u8; 3], [u8; 3]> = lcms2::Transform::new(
            &profile,
            lcms2::PixelFormat::RGB_8,
            &lcms2::Profile::new_srgb(),
            lcms2::PixelFormat::RGB_8,
            lcms2::Intent::Perceptual,
        )
        .map_err(|e| e.to_string())?;
        // Convert a row at a time: avoid another full image allocation for color management.
        for row in display.chunks_mut(w as usize) {
            let rgb: Vec<[u8; 3]> = row.iter().map(|p| [p[0], p[1], p[2]]).collect();
            let mut converted = vec![[0; 3]; rgb.len()];
            transform.transform_pixels(&rgb, &mut converted);
            for (p, c) in row.iter_mut().zip(converted) {
                p[..3].copy_from_slice(&c);
            }
        }
    }
    let pixels: Vec<pngdeer::RGBA> = display
        .into_iter()
        .map(|p| pngdeer::RGBA::new(p[0], p[1], p[2], p[3]))
        .collect();
    let raw = pngdeer::codec::encode_rgba(&pixels, w as usize, h as usize);
    // encode_rgba emits IHDR first (33 bytes including signature). Add an
    // explicit sRGB tag so a viewer does not infer the display's color profile.
    let mut png = Vec::with_capacity(raw.len() + 13);
    png.extend(&raw[..33]);
    png.extend(1_u32.to_be_bytes());
    png.extend(b"sRGB\0");
    png.extend(crc32fast::hash(b"sRGB\0").to_be_bytes());
    png.extend(&raw[33..]);
    Ok((png, w, h))
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
