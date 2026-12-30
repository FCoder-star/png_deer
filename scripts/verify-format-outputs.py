#!/usr/bin/env python3
"""Independent Pillow verification of real core smoke outputs. No fixed reduction promise."""
import argparse
import hashlib
import json
from pathlib import Path
from PIL import Image, ImageChops


def verify(inputs, outputs):
    manifest = json.loads((inputs / 'manifest.json').read_text(encoding='utf-8'))
    checked = []
    for entry in manifest['fixtures']:
        source = inputs / entry['path']
        assert hashlib.sha256(source.read_bytes()).hexdigest() == entry['sha256'], f'Input modified: {source}'
        if entry['expected'] != 'compress':
            assert not list(outputs.rglob(source.stem + '_compressed.*')), f'Unexpected output: {source}'
            continue
        candidates = list(outputs.rglob(source.stem + '_compressed.*'))
        assert len(candidates) == 1, f'Missing/ambiguous output for {source}: {candidates}'
        dest = candidates[0]
        assert dest.stat().st_size <= source.stat().st_size, f'Output larger: {source}'
        with Image.open(source) as before, Image.open(dest) as after:
            before.load(); after.load()
            assert before.format == after.format, f'Format changed: {source}'
            assert before.size == after.size, f'Dimensions changed: {source}'
            assert before.getexif().get(274, 1) == after.getexif().get(274, 1), f'Orientation changed: {source}'
            assert before.info.get('icc_profile') == after.info.get('icc_profile'), f'ICC changed: {source}'
            if before.format == 'WEBP':
                a, b = before.convert('RGBA'), after.convert('RGBA')
                assert a.getchannel('A').tobytes() == b.getchannel('A').tobytes(), f'Alpha changed: {source}'
                if 'lossless' in source.name or source.name in ['hidden-rgb.webp', 'webp-orientation.webp']:
                    assert a.tobytes() == b.tobytes(), f'Lossless RGBA changed: {source}'
            checked.append(dict(source=entry['path'], output=str(dest.relative_to(outputs)), format=after.format,
                                width=after.width, height=after.height,
                                before=entry['bytes'], after=dest.stat().st_size,
                                orientation=after.getexif().get(274, 1),
                                iccSha256=hashlib.sha256(after.info.get('icc_profile', b'')).hexdigest()))
    report = dict(passed=len(checked), sourceHashesUnchanged=len(manifest['fixtures']), files=checked)
    (outputs / 'independent-verification.json').write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + '\n',
        encoding='utf-8',
    )
    print(f'Independent verification passed: {len(checked)} outputs, {len(manifest["fixtures"])} unchanged inputs')


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('inputs', type=Path)
    p.add_argument('outputs', type=Path)
    a = p.parse_args()
    verify(a.inputs, a.outputs)
