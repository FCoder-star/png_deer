#!/usr/bin/env python3
"""Run real core compression with native absolute paths on macOS and Windows."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

p = argparse.ArgumentParser()
p.add_argument('--output', type=Path, default=Path('artifacts/format-output'))
a = p.parse_args()
root = Path(__file__).resolve().parent.parent
inputs = root / 'artifacts/format-fixtures'
outputs = a.output.resolve()
if outputs.exists() and any(outputs.iterdir()):
    sys.exit('Use an empty output directory to avoid confusing previous smoke results.')
outputs.mkdir(parents=True, exist_ok=True)
command = [os.environ.get('CARGO', 'cargo'), 'run', '-p', 'pngdeer-desktop-core', '--example',
           'smoke', '--locked', '--offline', '--', str(inputs), str(outputs)]
result = subprocess.run(command, cwd=root, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
(outputs / 'core-smoke.log').write_text(result.stdout)
print(result.stdout, end='')
if result.returncode:
    sys.exit(result.returncode)
subprocess.run([sys.executable, str(root / 'scripts/verify-format-outputs.py'),
                str(inputs), str(outputs)], check=True)
previews = outputs / 'previews'
subprocess.run([os.environ.get('CARGO', 'cargo'), 'run', '-p', 'pngdeer-desktop-core',
                '--example', 'preview_smoke', '--locked', '--offline', '--',
                str(inputs), str(previews)], cwd=root, check=True)
subprocess.run([sys.executable, str(root / 'scripts/verify-format-previews.py'),
                str(inputs), str(previews)], check=True)
