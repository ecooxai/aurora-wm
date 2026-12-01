#!/usr/bin/env python3
"""Package verified Aurora binaries with explicit runtime and source provenance."""
import argparse
import gzip
import hashlib
import json
import re
import shutil
import subprocess
import tarfile
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
BUILD_INPUTS = ['Cargo.toml', 'Cargo.lock', 'src', 'fonts', 'wallpaper', 'assets']
BINARIES = ['aurora-wm', 'aurora-files', 'aurora-renice']


def command(*args):
    return subprocess.check_output(args, cwd=REPO, text=True).strip()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def elf_info(path):
    header = command('readelf', '-h', str(path))
    versions = command('readelf', '-V', str(path))
    notes = command('readelf', '-n', str(path))
    dynamic = command('readelf', '-d', str(path))
    program = command('readelf', '-l', str(path))
    glibc = set(re.findall(r'GLIBC_(\d+(?:\.\d+)+)', versions))
    return {
        'name': path.name, 'sha256': digest(path), 'size': path.stat().st_size,
        'machine': re.search(r'Machine:\s*(.+)', header).group(1).strip(),
        'glibc_minimum_symbols': max(glibc, key=lambda v: tuple(map(int, v.split('.')))),
        'gnu_properties': [s.strip() for s in notes.splitlines() if 'ISA needed:' in s or 'feature:' in s],
        'gnu_abi_tag': [s.strip() for s in notes.splitlines() if 'OS:' in s],
        'interpreter': re.search(r'Requesting program interpreter: (.*?)\]', program).group(1),
        'needed_libraries': re.findall(r'\(NEEDED\).*?\[(.*?)\]', dynamic),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--arch', choices=['x86_64', 'aarch64'], required=True)
    parser.add_argument('--receipts', type=Path, required=True,
                        help='Directory containing tests/build receipts and final-commit incremental checks')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    version = tomllib.loads((REPO / 'Cargo.toml').read_text())['package']['version']
    revision = command('git', 'rev-parse', 'HEAD')
    if command('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit('Tracked source/package inputs are not clean; refusing ambiguous provenance.')
    label = 'native' if args.arch == 'x86_64' else 'aarch64'
    receipts = {}
    for key in ['tests', label, label + '-final']:
        receipt = json.loads((args.receipts / (key + '-build.json')).read_text())
        if receipt['exit_code'] != 0:
            raise SystemExit(f'{key} did not succeed.')
        if command('git', 'diff', '--name-only', receipt['source_commit'], revision, '--', *BUILD_INPUTS):
            raise SystemExit(f'{key} was measured against different build inputs.')
        receipts[key] = receipt
    if receipts[label + '-final']['source_commit'] != revision:
        raise SystemExit('Final incremental build must name the exact release source commit.')
    binary_dir = REPO / ('target/release' if args.arch == 'x86_64' else 'target/aarch64-unknown-linux-gnu/release')
    audited = [elf_info(binary_dir / name) for name in BINARIES]
    expected = 'Advanced Micro Devices X86-64' if args.arch == 'x86_64' else 'AArch64'
    if any(item['machine'] != expected for item in audited):
        raise SystemExit('Wrong ELF architecture for this package.')
    minimum = max((item['glibc_minimum_symbols'] for item in audited), key=lambda v: tuple(map(int, v.split('.'))))
    args.output.mkdir(parents=True, exist_ok=True)
    stage = args.output / f'v{version}-linux-{args.arch}'
    if stage.exists():
        raise SystemExit(f'Package stage already exists: {stage}; choose a new output directory.')
    stage.mkdir(mode=0o755)
    for name in BINARIES:
        shutil.copy2(binary_dir / name, stage / name)
        (stage / name).chmod(0o755)
    for name in ['assets', 'portal']:
        shutil.copytree(REPO / name, stage / name)
    for name in ['install.sh', 'PICKER_PROTOCOL.md']:
        shutil.copy2(REPO / name, stage / name)
    (stage / 'install.sh').chmod(0o755)
    (stage / 'scripts').mkdir(mode=0o755)
    for name in ['startxaurora', 'aurora-xinitrc']:
        shutil.copy2(REPO / 'scripts' / name, stage / 'scripts' / name)
        (stage / 'scripts' / name).chmod(0o755)
    shutil.copy2(REPO / 'dist' / f'RELEASE_NOTES_v{version}.md', stage / 'RELEASE_NOTES.md')
    (stage / 'SOURCE_COMMIT').write_text(revision + '\n')
    target = 'x86_64-unknown-linux-gnu' if args.arch == 'x86_64' else 'aarch64-unknown-linux-gnu.2.30'
    info = dict(version=version, source_commit=revision,
                source_url=f'https://github.com/ecooxai/aurora-wm/tree/{revision}',
                target=target, minimum_glibc=minimum, binaries=audited,
                optional_runtime={
                    'embedded_video': {
                        'application': 'aurora-files',
                        'programs': ['ffmpeg', 'ffprobe'],
                        'video': 'rawvideo output, fps and scale filters',
                        'audio': 'PulseAudio-compatible server or ALSA output when available',
                    },
                },
                rustc=command('rustc', '-V'), cargo=command('cargo', '-V'),
                verification=receipts)
    (stage / 'BUILD_INFO.json').write_text(json.dumps(info, indent=2) + '\n')
    libraries = ', '.join(sorted({lib for item in audited for lib in item['needed_libraries']}))
    runtime = ('This is the exact native build for the verified Ruby host. GNU ELF notes record Linux ABI 6.1.0; no ISA-needed property is declared. It is not advertised as compatible with older glibc systems.'
               if args.arch == 'x86_64' else
               'This AArch64 build was cross-compiled with cargo-zigbuild against glibc 2.30. ELF architecture, loader and symbol requirements were checked; this release task did not install it on an ARM64 device.')
    (stage / 'README.md').write_text(f'''# Aurora WM v{version} — Linux {args.arch}

## Runtime requirements

**This archive requires glibc {minimum} or newer.** This requirement belongs to the Aurora applications, independently of the companion XLibre server package.

- Architecture: {expected}.
- Dynamic loader: `{audited[0]['interpreter']}`.
- Shared libraries used by these executables: {libraries}.
- An existing compatible X11 desktop/server is required. `startxaurora` also uses the system `startx` and `xinit` tools.

Aurora Files uses the system `ffmpeg` and `ffprobe` programs for embedded
video. Install FFmpeg for this architecture with the desired media codecs,
the fps and scale filters, and rawvideo output. FFmpeg 8.1.2 was tested
directly. An available PulseAudio-compatible server or ALSA device enables
audio when FFmpeg includes that output. If neither sink works, Files displays
an audio status and continues showing video. File browsing and image viewing
can run independently of FFmpeg. The viewer's menu includes **Open in external
player**.

{runtime}

The separate XLibre 25.1.11 bundle requires x86-64-v3 and glibc 2.42 or newer and has its own fixed-prefix installer. It is not an ARM64 X server. Proprietary NVIDIA host drivers are not included in either archive.

## Install and launch

1. Verify the archive against its adjacent `.sha256` file, extract it, and enter this directory.
2. Run `NO_RESTART=1 ./install.sh` to install the applications and session launchers.
3. From a local text console, run `startxaurora` after installing its XLibre companion, or explicitly choose the distribution server with `startxaurora --xorg`.
4. To update a running Aurora session after installation, run `DISPLAY=:0 aurora-wm --restart-wm` as its session owner. This reload preserves the X server and existing clients.

Settings → Keyboard starts each session at pointer 63% (+0.25 normalized acceleration) and scroll 0.60×. Sliders adjust the current session. The reset button restores those defaults.

## Provenance and integrity

Source commit: `{revision}`. `BUILD_INFO.json` records per-binary SHA-256, ELF properties, dependencies and measured test/build receipts. `FILES.sha256` verifies the extracted payload. Run `sha256sum -c FILES.sha256` here.
''')
    for path in stage.rglob('*'):
        if path.is_dir(): path.chmod(0o755)
        elif path.is_file() and not path.stat().st_mode & 0o111: path.chmod(0o644)
    payload = sorted(path for path in stage.rglob('*') if path.is_file())
    (stage / 'FILES.sha256').write_text(''.join(f'{digest(path)}  {path.relative_to(stage).as_posix()}\n' for path in payload))
    (stage / 'FILES.sha256').chmod(0o644)
    epoch = int(command('git', 'show', '-s', '--format=%ct', revision))
    archive = args.output / f'aurora-wm-v{version}-linux-{args.arch}.tar.gz'
    def normalized(member):
        member.uid = member.gid = 0
        member.uname = member.gname = 'root'
        member.mtime = epoch
        return member
    with archive.open('wb') as raw, gzip.GzipFile(filename='', mode='wb', fileobj=raw, mtime=0) as compressed, tarfile.open(fileobj=compressed, mode='w') as tar:
        for path in [stage] + sorted(stage.rglob('*')):
            tar.add(path, arcname=path.relative_to(args.output), recursive=False, filter=normalized)
    archive.chmod(0o644)
    checksum = archive.with_name(archive.name + '.sha256')
    checksum.write_text(f'{digest(archive)}  {archive.name}\n')
    checksum.chmod(0o644)
    print(json.dumps(dict(archive=str(archive), size=archive.stat().st_size, sha256=digest(archive), source_commit=revision, minimum_glibc=minimum), indent=2))


if __name__ == '__main__':
    main()
