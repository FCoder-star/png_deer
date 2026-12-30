# Vendored PNGDeer core

Repository: https://github.com/heydeer/pngdeer
Commit: 43625e3d46ba25b6e1633d8c4b0552a037b91d86
Retrieved: 2026-10-28
License: MIT (see LICENSE)

Only the Rust core, README, license, and patched fast-ssim2 are included. Benchmark images, web app, tools and WebP C library are excluded.

Local integration changes:
- Cargo workspace/profile declarations removed (desktop workspace owns configuration).
- fast-ssim2 dependency redirected to the vendored patched crate.
- Automatic binaries disabled; desktop uses the library only.
- Check-cfg recognizes disabled upstream WebP helper guards; no WebP feature is enabled.
- WebP feature/dependency and its two lib.rs module/export declarations removed; the desktop adapter handles JPEG and WebP separately.
- Made the existing compress_decoded function public so target-size attempts can reuse one decoded bitmap. Its implementation is unchanged.
- Bit-exact performance optimizations (all output bytes remain identical):
  - Fixed O(M^2) `Vec::insert` merging in `palette::entries` for images exceeding 262,144 unique colors via `(group, packed)` sort + linear merge, with parallel `to_color`.
  - Cached per-image `BaseHistogram` (including a bounded lazy `WeightedPlan` for error-feedback passes) and `RemapContext` (`src` Oklab table, `contrast_map`, `smooth_map`, `ditherable`) across candidates within `Search`.
  - Switched hot pixel maps/sets in `palette.rs` and `remap.rs` to `rustc-hash` (`FxHashMap`/`FxHashSet`), precomputed premultiplied palette values in `prefer_neighbours`, and vectorized `online_kmeans` with SoA 8-wide blocks.
  - Accelerated `Nearest::find` in `color.rs` with re-centering Orchard triangle-inequality neighbor lists, opaque 3D fast-reject, and exact outward-rank tie-breaking; added an 8-bit fast path in `codec::pack`, avoided a duplicate row filter apply in `Strategy::Adaptive`, and parallelized `codec::best_idat` filter strategies.

See vendor/fast-ssim2/PATCHES.md for upstream dependency patches.
