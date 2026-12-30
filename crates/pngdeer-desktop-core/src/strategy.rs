use super::{Mode, Settings};
use pngdeer::codec::Bitmap;

#[derive(Default)]
struct Detail {
    samples: usize,
    flat: usize,
    smooth: usize,
    edges: usize,
    alpha: bool,
}
impl Detail {
    // Bound the analysis independently of image size and compare both axes.
    fn measure(width: usize, len: usize, at: impl Fn(usize) -> [u8; 4]) -> Self {
        let mut d = Self::default();
        let stride = (len / 4096).max(1) | 1;
        for i in (0..len).step_by(stride) {
            let a = at(i);
            d.alpha |= a[3] < 255;
            for j in [
                if i % width > 0 { Some(i - 1) } else { None },
                i.checked_sub(width),
            ]
            .into_iter()
            .flatten()
            {
                let b = at(j);
                let delta = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
                d.samples += 1;
                match delta {
                    0 => d.flat += 1,
                    1..=6 => d.smooth += 1,
                    48.. => d.edges += 1,
                    _ => {}
                }
            }
        }
        d
    }
    fn quality(&self) -> u8 {
        if self.edges * 10 > self.samples {
            90
        } else if self.flat * 2 > self.samples {
            88
        } else if self.smooth * 2 > self.samples {
            82
        } else {
            85
        }
    }
}

/// Minimum pixel count (256×256) before an indexed 65..=256-color busy PNG-8 is treated as a
/// pre-quantized background/photo rather than a small icon or flat UI sprite.
const BUSY_INDEXED_MIN_PIXELS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PaletteKind {
    /// At most 64 unique colors, small sprite (< 65,536 px), or predominantly flat (>= 55% flat).
    FewOrFlat,
    /// 65..=256 unique colors on a large, busy/dithered image (typically already-quantized PNG-8).
    BusyIndexed,
    /// More than 256 unique RGBA colors.
    TrueColor,
}

pub(super) fn classify_png_palette(image: &Bitmap) -> PaletteKind {
    let mut colors = std::collections::HashSet::with_capacity(257);
    let mut last = None;
    for &pixel in &image.pixels {
        if last == Some(pixel) {
            continue;
        }
        last = Some(pixel);
        colors.insert(pixel);
        if colors.len() > 256 {
            return PaletteKind::TrueColor;
        }
    }
    if colors.len() <= 64 || image.pixels.len() < BUSY_INDEXED_MIN_PIXELS {
        return PaletteKind::FewOrFlat;
    }
    let d = Detail::measure(image.width, image.pixels.len(), |i| {
        let p = image.pixels[i];
        [p.r, p.g, p.b, p.a]
    });
    if d.flat * 100 >= d.samples * 55 {
        PaletteKind::FewOrFlat
    } else {
        PaletteKind::BusyIndexed
    }
}

#[cfg(test)]
pub(super) fn png(s: &mut Settings, image: &Bitmap) -> &'static str {
    png_with_alpha(s, image, true)
}

pub(super) fn png_with_alpha(
    s: &mut Settings,
    image: &Bitmap,
    may_have_alpha: bool,
) -> &'static str {
    let d = Detail::measure(image.width, image.pixels.len(), |i| {
        let p = image.pixels[i];
        [p.r, p.g, p.b, p.a]
    });
    if s.size_kb.is_none() && may_have_alpha && (d.alpha || image.pixels.iter().any(|p| p.a < 255))
    {
        s.speed = "lossless".into();
        "透明无损"
    } else if d.flat * 100 >= d.samples * 55 && d.edges * 200 >= d.samples {
        s.target = Some(94.);
        "边缘保护"
    } else if d.smooth * 100 >= d.samples * 25 && d.edges * 100 < d.samples && s.size_kb.is_none() {
        s.speed = "lossless".into();
        "渐变无损"
    } else if d.alpha {
        s.target = Some(91.);
        "透明优化"
    } else {
        "感知压缩"
    }
}

pub(super) fn raster(
    s: &mut Settings,
    format: &str,
    width: usize,
    pixels: &[[u8; 4]],
    webp_lossless: bool,
) -> String {
    let jpeg = format == "jpeg";
    match s.mode {
        Mode::Custom => {}
        Mode::Lossless => {
            s.webp.mode = "lossless".into();
            if jpeg {
                return "保留原图".into();
            }
        }
        Mode::Small => {
            s.jpeg.quality = 74;
            s.webp.quality = 70;
            s.webp.mode = "lossy".into()
        }
        Mode::Smart => {
            s.webp.mode = "preserve".into();
            if jpeg || !webp_lossless {
                let d = Detail::measure(width, pixels.len(), |i| pixels[i]);
                s.jpeg.quality = d.quality();
                s.webp.quality = if d.alpha { 88 } else { d.quality() - 4 };
            }
        }
    }
    if jpeg {
        "JPEG".into()
    } else if s.webp.mode == "lossless" || (s.webp.mode == "preserve" && webp_lossless) {
        "WebP 无损".into()
    } else {
        "WebP".into()
    }
}
