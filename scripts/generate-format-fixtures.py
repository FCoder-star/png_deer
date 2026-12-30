#!/usr/bin/env python3
"""Generated artwork only. Run with Pillow==12.0.0; no user images are copied."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import struct
from PIL import Image, ImageCms, features, __version__


def generate(output):
    output.mkdir(parents=True, exist_ok=True)
    rgb = Image.new('RGB', (129, 87))
    rgb.putdata([((x * 11 + y * 3) % 256, (y * 7) % 256, (x * y) % 256)
                 for y in range(87) for x in range(129)])
    # Non-symmetric corner labels make all eight EXIF orientations distinguishable.
    for box, color in [((0, 0, 25, 20), 'red'), ((104, 0, 129, 15), 'lime'),
                       ((0, 67, 15, 87), 'blue'), ((104, 62, 129, 87), 'yellow')]:
        rgb.paste(color, box)
    rgba = rgb.convert('RGBA')
    rgba.putalpha(Image.frombytes('L', rgb.size, bytes((x * 2 + y) % 256 for y in range(87) for x in range(129))))
    # Fix the profile creation timestamp to keep fixture generation reproducible.
    icc = bytearray(ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes())
    icc[24:36] = struct.pack('>6H', 2026, 1, 1, 0, 0, 0)
    icc[84:100] = bytes(16)
    icc = bytes(icc)
    entries = []
    def raw(name, data, expected, **extra):
        path = output / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        entries.append(dict(path=name, sha256=hashlib.sha256(data).hexdigest(), bytes=len(data), expected=expected, **extra))
        return data
    def save(name, im, fmt, expected='compress', **kwargs):
        buffer = io.BytesIO()
        im.save(buffer, format=fmt, **kwargs)
        return raw(name, buffer.getvalue(), expected, format=fmt)
    jpeg = save('baseline.jpg', rgb, 'JPEG', quality=97)
    save('progressive.JPEG', rgb, 'JPEG', quality=94, progressive=True)
    save('灰度 照片.jpeg', rgb.convert('L'), 'JPEG', quality=95)
    save('tiny.jpg', Image.new('RGB', (1, 1), 'orange'), 'JPEG', quality=90)
    save('cmyk.jpg', rgb.convert('CMYK'), 'JPEG', expected='skip', quality=95)
    for orientation in range(1, 9):
        exif = Image.Exif()
        exif[274] = orientation
        exif[270] = 'PNGDeer generated acceptance image'
        save(f'orientation-{orientation}.jpg', rgb, 'JPEG', quality=96, exif=exif, icc_profile=icc)
    save('opaque-lossy.webp', rgb, 'WEBP', quality=96)
    save('alpha-lossy.webp', rgba, 'WEBP', quality=96, icc_profile=icc)
    save('alpha-lossless.webp', rgba, 'WEBP', lossless=True, exact=True, icc_profile=icc)
    hidden = Image.new('RGBA', (32, 24), (221, 48, 119, 0))
    save('hidden-rgb.webp', hidden, 'WEBP', lossless=True, exact=True)
    save('animated.webp', rgb, 'WEBP', expected='skip', save_all=True,
         append_images=[rgb.transpose(Image.Transpose.FLIP_LEFT_RIGHT)], duration=100, loop=0)
    save('webp-orientation.webp', rgba, 'WEBP', lossless=True, exact=True, exif=exif, icc_profile=icc)
    raw('jpeg-content.png', jpeg, 'compress', format='JPEG')
    raw('truncated.jpg', jpeg[:80], 'reject')
    raw('truncated.webp', (output / 'alpha-lossy.webp').read_bytes()[:30], 'reject')
    raw('fake.jpeg', b'not an image', 'reject')
    raw('empty.webp', b'', 'reject')
    raw('notes.txt', b'Unsupported file for import report', 'unsupported')
    manifest = dict(generator='scripts/generate-format-fixtures.py', pillow=__version__,
                    libjpeg=features.version_codec('jpg'), libwebp=features.version_module('webp'),
                    provenance='Procedural artwork from this script; no external or private image sources.',
                    fixtures=entries)
    (output / 'manifest.json').write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8',
    )
    print(f'Generated {len(entries)} fixtures in {output}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, default=Path('artifacts/format-fixtures'))
    generate(parser.parse_args().output)
