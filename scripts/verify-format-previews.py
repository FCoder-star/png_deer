#!/usr/bin/env python3
"""Compare exported core previews against independent decode/EXIF/CMS."""
import io
import json
from pathlib import Path
import sys
from PIL import Image, ImageOps, ImageCms, ImageChops, ImageStat
inputs, previews = map(Path, sys.argv[1:3])
results = []
for item in json.loads((inputs / 'manifest.json').read_text(encoding='utf-8'))['fixtures']:
    if item['expected'] != 'compress':
        continue
    with Image.open(inputs / item['path']) as original:
        original.load()
        expected = ImageOps.exif_transpose(original).convert('RGBA')
        icc = original.info.get('icc_profile')
        if icc:
            alpha = expected.getchannel('A')
            rgb = ImageCms.profileToProfile(expected.convert('RGB'), ImageCms.ImageCmsProfile(io.BytesIO(icc)), ImageCms.createProfile('sRGB'), renderingIntent=0, outputMode='RGB')
            expected = rgb.convert('RGBA'); expected.putalpha(alpha)
        with Image.open(previews / (item['path'] + '.full.png')) as actual:
            assert actual.size == expected.size, f'Display dimensions: {item["path"]}'
            actual = actual.convert('RGBA')
            assert actual.getchannel('A').tobytes() == expected.getchannel('A').tobytes()
            diff = ImageChops.difference(actual.convert('RGB'), expected.convert('RGB'))
            maximum = max(x[1] for x in diff.getextrema())
            mean = sum(ImageStat.Stat(diff).mean) / 3
            # JPEG decode rounding differences are allowed, orientation mistakes are not.
            assert maximum <= 3 and mean < 0.5, (item['path'], maximum, mean)
        with Image.open(previews / (item['path'] + '.thumb.png')) as thumb:
            assert max(thumb.size) <= 96
        results.append(dict(source=item['path'], display=expected.size, maxChannelDifference=maximum, meanChannelDifference=mean))
(previews / 'independent-preview-verification.json').write_text(
    json.dumps(results, ensure_ascii=False, indent=2) + '\n',
    encoding='utf-8',
)
print(f'Independent preview direction/color check passed: {len(results)} full previews + thumbnails')
