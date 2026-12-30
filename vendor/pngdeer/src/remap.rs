//! Pixels onto a palette: serpentine Floyd–Steinberg damped where the image already has edges or
//! texture, at least half strength in smooth gradients, or the nearest entry where a variant asks
//! for no dithering; and neighbour smoothing (--rdo) afterwards.

use rustc_hash::FxHashMap;

use crate::color::{distance, to_color, Color, Nearest, DIM};
use crate::{par, RGBA};

/// Largest error (per coordinate) carried into a pixel by dithering: more gives smooth 3D renders
/// streaks and costs bytes (48 scored 2.4 points under libimagequant's remap at 256 colors).
const MAX_ERROR: f32 = 6.0;
/// Errors under this distance aren't diffused, which keeps flat areas clean (fewer bytes). Not in
/// smooth gradients (smooth_map): there it leaves flat islands, dithered only along their seams.
const DEAD_ZONE: f32 = 1.5;
/// Local contrast (largest distance to a 4-neighbour) where dithering starts to fade, and where it
/// is down to DAMPED_DITHER.
const FADE_FROM: f32 = 12.0;
const FADE_TO: f32 = 48.0;
const DAMPED_DITHER: f32 = 0.35;
/// Dithering runs in bands of this many rows, each starting with no error, so bands can run in
/// parallel and the result doesn't depend on the number of threads.
const BAND: usize = 64;
/// A translucent pixel is dithered when its alpha is within this of each 4-neighbour's: inside a
/// soft shadow or a cut-out whose "opaque" parts are 250-odd, not on an anti-aliased edge.
const ALPHA_STEP: u8 = 16;
/// The least dithering smooth gradients get, whatever the variant (smooth_map), and how far around
/// a pixel smooth_map looks. 0.75 is as even as TinyPNG's full dithering, but makes files 3–7%
/// bigger than this does (wide gradient backgrounds on web pages cost the most); the patches a 3D
/// emoji's shading showed at 0.5 came from DEAD_ZONE, not from the strength.
const SMOOTH_DITHER: f32 = 0.5;
const SMOOTH_RADIUS: usize = 2;

/// Image-only tables reused across all palette sizes and variants in one search.
pub(crate) struct RemapContext {
    pub(crate) src: Vec<Color>,
    contrast: Vec<f32>,
    smooth: Vec<bool>,
    has_smooth: bool,
    /// None when the image is fully opaque (every pixel is ditherable).
    dithered: Option<Vec<bool>>,
}

impl RemapContext {
    pub(crate) fn new(pixels: &[RGBA], w: usize, h: usize, opaque: bool) -> Self {
        // Colors repeat (runs, flat areas): convert each run once.
        let mut src: Vec<Color> = vec![[0.0; DIM]; pixels.len()];
        par::fill(&mut src, par::CHUNK, |offset, chunk| {
            for i in 0..chunk.len() {
                let k = offset + i;
                chunk[i] = if i > 0 && pixels[k - 1] == pixels[k] { chunk[i - 1] } else { to_color(pixels[k]) };
            }
        });
        let contrast = contrast_map(pixels, &src, w, h);
        let smooth = smooth_map(&contrast, w, h);
        let has_smooth = smooth.contains(&true);
        let dithered = if opaque { None } else { Some(ditherable(pixels, w, h)) };
        RemapContext { src, contrast, smooth, has_smooth, dithered }
    }
}

/// Which pixels take and pass on dithering error: opaque ones, and translucent ones where alpha
/// changes gently (ALPHA_STEP). Error spread through anti-aliased edges into what they border cost
/// up to 4 points on line art over transparency, so pixels on an alpha edge, and transparent ones,
/// take the nearest entry instead.
fn ditherable(pixels: &[RGBA], w: usize, h: usize) -> Vec<bool> {
    let mut out = vec![true; pixels.len()];
    par::fill(&mut out, par::CHUNK, |offset, chunk| {
        for (i, v) in chunk.iter_mut().enumerate() {
            let k = offset + i;
            let a = pixels[k].a;
            if a == 255 {
                continue;
            }
            let (x, y) = (k % w, k / w);
            let gentle = |nx: usize, ny: usize| nx >= w || ny >= h || pixels[ny * w + nx].a.abs_diff(a) <= ALPHA_STEP;
            *v = a > 0 && gentle(x.wrapping_sub(1), y) && gentle(x + 1, y) && gentle(x, y.wrapping_sub(1)) && gentle(x, y + 1);
        }
    });
    out
}

/// Each pixel's local contrast: the largest distance (as a square root) to a 4-neighbour.
fn contrast_map(rgba: &[RGBA], pixels: &[Color], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0; pixels.len()];
    par::fill(&mut out, par::CHUNK, |offset, chunk| {
        for (i, v) in chunk.iter_mut().enumerate() {
            let k = offset + i;
            let (x, y) = (k % w, k / w);
            let c = &pixels[k];
            let mut most = 0f32;
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < w && ny < h && rgba[ny * w + nx] != rgba[k] {
                    most = most.max(distance(c, &pixels[ny * w + nx]));
                }
            }
            *v = most.sqrt();
        }
    });
    out
}

/// How much dithering a pixel of this contrast gets (1 = full): less where it differs strongly
/// from a neighbour, at edges (where diffused error makes halos) and in texture (which hides
/// banding anyway).
fn damping(contrast: f32) -> f32 {
    let t = ((contrast - FADE_FROM) / (FADE_TO - FADE_FROM)).clamp(0.0, 1.0);
    1.0 - t * (1.0 - DAMPED_DITHER)
}

/// Pixels in smooth gradients (skin, sky, shading, soft shadows): some contrast within
/// SMOOTH_RADIUS, none past FADE_FROM. Mapped to their nearest entries they posterize into flat
/// patches with contours between them, which looks worse than dithering's grain although
/// SSIMULACRA2 and butteraugli both score it higher, so every variant dithers them
/// (SMOOTH_DITHER). Flat areas, edges and texture are left to the variant.
fn smooth_map(contrast: &[f32], w: usize, h: usize) -> Vec<bool> {
    let r = SMOOTH_RADIUS;
    let mut rows = vec![0f32; contrast.len()];
    par::fill(&mut rows, par::CHUNK, |offset, chunk| {
        for (i, v) in chunk.iter_mut().enumerate() {
            let (x, y) = ((offset + i) % w, (offset + i) / w);
            *v = contrast[y * w + x.saturating_sub(r)..=y * w + (x + r).min(w - 1)].iter().fold(0f32, |m, &c| m.max(c));
        }
    });
    let mut out = vec![false; contrast.len()];
    par::fill(&mut out, par::CHUNK, |offset, chunk| {
        for (i, v) in chunk.iter_mut().enumerate() {
            let (x, y) = ((offset + i) % w, (offset + i) / w);
            let most = (y.saturating_sub(r)..=(y + r).min(h - 1)).fold(0f32, |m, yy| m.max(rows[yy * w + x]));
            *v = most > 0.0 && most <= FADE_FROM;
        }
    });
    out
}

/// Palette indices for `pixels`: serpentine Floyd–Steinberg diffusing a share of each error
/// (`dither`, at least SMOOTH_DITHER in smooth gradients; damped where contrast is high, capped at
/// MAX_ERROR) among the pixels `ditherable` picks, or the nearest entry where that share is 0.
#[allow(dead_code)]
pub fn remap(pixels: &[RGBA], w: usize, h: usize, palette: &[RGBA], dither: f32) -> Vec<u8> {
    let opaque = pixels.iter().all(|p| p.a == 255);
    let ctx = RemapContext::new(pixels, w, h, opaque);
    remap_with_context(pixels, w, h, &ctx, palette, dither)
}

pub(crate) fn remap_with_context(
    pixels: &[RGBA],
    w: usize,
    _h: usize,
    ctx: &RemapContext,
    palette: &[RGBA],
    dither: f32,
) -> Vec<u8> {
    let pal: Vec<Color> = palette.iter().map(|&c| to_color(c)).collect();
    let nearest = Nearest::new(&pal);
    let mut out = vec![0u8; pixels.len()];
    if dither <= 0.0 && !ctx.has_smooth {
        for (k, part) in par::chunked(pixels, |offset, chunk| {
            let mut cache: FxHashMap<RGBA, u8> = FxHashMap::default();
            let mut last: Option<(RGBA, u8)> = None;
            chunk
                .iter()
                .enumerate()
                .map(|(idx, &p)| {
                    let i = match last {
                        Some((q, i)) if q == p => i,
                        _ => *cache.entry(p).or_insert_with(|| nearest.find(&ctx.src[offset + idx], last.map(|l| l.1)).0),
                    };
                    last = Some((p, i));
                    i
                })
                .collect::<Vec<u8>>()
        })
        .into_iter()
        .enumerate()
        {
            out[k * par::CHUNK..k * par::CHUNK + part.len()].copy_from_slice(&part);
        }
        return out;
    }
    let src = &ctx.src;
    let contrast = &ctx.contrast;
    let smooth = &ctx.smooth;
    let dithered = ctx.dithered.as_deref();
    let top = 255.0;
    par::fill(&mut out, BAND * w, |offset, band| {
        let y0 = offset / w;
        let mut exact: FxHashMap<RGBA, (u8, f32)> = FxHashMap::default();
        let mut err = vec![[0f32; DIM]; (w + 2) * 2];
        let mut hint = None;
        for y in y0..y0 + band.len() / w {
            let (cur, next) = ((y % 2) * (w + 2), ((y + 1) % 2) * (w + 2));
            err[next..next + w + 2].fill([0.0; DIM]);
            let ltr = y % 2 == 0;
            for i in 0..w {
                let x = if ltr { i } else { w - 1 - i };
                let k = y * w + x;
                let c = src[k];
                if let Some(dmap) = dithered {
                    if !dmap[k] {
                        band[k - offset] = nearest.find(&c, hint).0;
                        continue;
                    }
                }
                let e = err[cur + x + 1];
                let (want, (j, d)) = if e == [0.0; DIM] {
                    (c, *exact.entry(pixels[k]).or_insert_with(|| nearest.find(&c, hint)))
                } else {
                    let mut want: Color = std::array::from_fn(|ch| c[ch] + e[ch].clamp(-MAX_ERROR, MAX_ERROR));
                    want[0] = want[0].clamp(0.0, top);
                    want[3] = want[3].clamp(0.0, top);
                    (want, nearest.find(&want, hint))
                };
                hint = Some(j);
                band[k - offset] = j;
                if d < DEAD_ZONE * DEAD_ZONE && !smooth[k] {
                    continue;
                }
                let strength = if smooth[k] { dither.max(SMOOTH_DITHER) } else { dither * damping(contrast[k]) };
                let q: Color = std::array::from_fn(|ch| (want[ch] - pal[j as usize][ch]) * strength);
                let (fwd, back): (isize, isize) = if ltr { (1, -1) } else { (-1, 1) };
                let at = |dx: isize| (x as isize + 1 + dx) as usize;
                for ch in 0..DIM {
                    err[cur + at(fwd)][ch] += q[ch] * 7.0 / 16.0;
                    err[next + at(back)][ch] += q[ch] * 3.0 / 16.0;
                    err[next + at(0)][ch] += q[ch] * 5.0 / 16.0;
                    err[next + at(fwd)][ch] += q[ch] * 1.0 / 16.0;
                }
            }
        }
    });
    out
}

#[inline(always)]
fn premultiply(p: RGBA) -> [u32; 4] {
    let a = p.a as u32;
    [p.r as u32 * a / 255, p.g as u32 * a / 255, p.b as u32 * a / 255, a]
}

#[inline(always)]
fn premul_dist(a: [u32; 4], b: [u32; 4]) -> u32 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
        .max(a[3].abs_diff(b[3]))
}

/// See --rdo: switch pixels to a neighbour's palette entry when it costs at most `delta` in accuracy.
pub fn prefer_neighbours(pixels: &[RGBA], palette: &[RGBA], indices: &mut [u8], w: usize, delta: u32) {
    let pal_pre: Vec<[u32; 4]> = palette.iter().map(|&c| premultiply(c)).collect();
    for k in 0..indices.len() {
        let current = indices[k];
        let left = (k % w != 0).then(|| indices[k - 1]);
        let up = (k >= w).then(|| indices[k - w]);
        if left == Some(current) || up == Some(current) {
            continue;
        }
        let p = premultiply(pixels[k]);
        let limit = premul_dist(p, pal_pre[current as usize]) + delta;
        let mut best: Option<(u32, u8)> = None;
        for cand in [left, up].into_iter().flatten() {
            let d = premul_dist(p, pal_pre[cand as usize]);
            if d <= limit && best.is_none_or(|b| (d, cand) < b) {
                best = Some((d, cand));
            }
        }
        if let Some((_, i)) = best {
            indices[k] = i;
        }
    }
}
