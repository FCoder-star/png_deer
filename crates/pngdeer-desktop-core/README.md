# PNGDeer desktop core

Native, PNG-only filesystem adapter around the pinned source in `../../vendor/pngdeer`.

## API

- `Settings::default()` selects automatic quality, standard preview search, recursive input, `_compressed` suffix, and no 16-bit conversion.
- `validate_settings` rejects non-finite/out-of-range quality targets, invalid suffixes and non-absolute output directories.
- `scan` / `scan_with_cancel` return task records; unsupported animation and disabled 16-bit inputs are `skipped`, malformed/unreadable files are `failed`, valid candidates are `waiting`. Cancellation returns the tasks already discovered.
- `process` reads one authoritative task snapshot, verifies source size/mtime/SHA-256, compresses, validates output dimensions, and publishes a unique file without overwriting. It returns a `completed` task or a string error; queue lifecycle is owned by the desktop application.
- `preview(path, max_side)` returns an on-demand PNG thumbnail with maximum side 1–2048 pixels. The thumbnail uses nearest-neighbour sampling and must not be used for final visual-quality decisions.
- `read_preview_original(path)` returns validated original bytes for explicit full-size viewing. The desktop caller must authorize paths using its own task list.

All CPU-heavy/file APIs are synchronous and must run on blocking workers, not the UI thread. One compression at a time is the initial memory policy. The initial guards are 128 MiB per compressed input and 20 million decoded pixels; these are conservative implementation limits, not certified performance guarantees. Images with either dimension below 8 pixels are copied unchanged to avoid the upstream perceptual scorer/downscale edge case.

`outputBitDepth` is taken from the actual output IHDR. An upstream `exact` outcome describes 8-bit decoded pixels and must not be mistaken for preservation of a 16-bit original. `original` is byte-identical to the input. No candidate SSIM score is exposed as a final-file score.

A unified output folder with preserved source structure contains `<source-folder>-<six-character-path-hash>/<relative-directory>/...`, avoiding collisions between identically named source folders. Existing files cause numbered filenames. Ordinary output names are preserved, and a stem already ending with the configured suffix does not receive that suffix again. When the original stem exceeds 64 Unicode characters or the projected filename exceeds 200 UTF-8 bytes, its readable prefix is limited to 32 Unicode characters / 96 UTF-8 bytes and followed by an underscore plus eight SHA-256 hex characters of the full original stem. The configured suffix and collision number follow this shortened stem. Truncation always respects Unicode character boundaries. This affects new output filenames only; existing files and input names are never renamed. A symlink inside the generated output subtree is rejected before creating descendants. Explicitly selected output roots are canonicalized.

Temporary outputs use the `.pngdeer-*.tmp` prefix and are cleaned automatically on ordinary errors by `tempfile`. A process crash may leave one temporary file. This version deliberately does not bulk-delete startup leftovers; crash cleanup remains a release TODO until ownership tracking is implemented.

## Verification

```sh
cargo test -p pngdeer-desktop-core
cargo run -p pngdeer-desktop-core --example smoke -- /absolute/fixtures /absolute/test-output
```

The smoke runner exits non-zero on an unexpected processing failure or no completed image. Preflight-rejected fixtures are reported separately. Tests use isolated temporary directories and do not modify user images.
