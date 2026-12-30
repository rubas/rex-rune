#!/usr/bin/env python3
"""Our own copy of the Zig packages that Ghostty's build needs.

They come from several hosts. When one is down, such as codeberg.org on 2026-12-24, no release
builds. So prefetch-ghostty.py calls `seed` before it runs Zig: it fills the Zig cache from an
asset of our release `zig-packages`, named after the sha256 of the Ghostty source. Zig checks
each package against the hash in `build.zig.zon` when it unpacks it, so the copy needs no trust.
Without an asset for a source, Zig asks the hosts as before.

After a bump of `ghostty-vt`, run prefetch-ghostty.py on an empty cache and upload its packages:

    python3 scripts/prefetch-ghostty.py --work-dir <folder>/work --zig-cache <folder>/cache &&
        python3 scripts/zig_packages.py <folder>/work <folder>/cache
"""
import http.client
import io
from pathlib import Path
import subprocess
import sys
import tarfile
import urllib.request

REPO = 'rubas/rex-rune'
RELEASE = f'https://github.com/{REPO}/releases/download/zig-packages'


def seed(tarball, zig_cache):
    """Fill the Zig cache with the packages for this Ghostty source tarball, if we have them."""
    url = f'{RELEASE}/zig-packages-{tarball.stem}'
    try:
        with urllib.request.urlopen(url, timeout=60) as response:
            archive = io.BytesIO(response.read())
    except (OSError, http.client.HTTPException) as error:
        print(f'no {url} ({error}), so Zig asks each host', flush=True)
        return False
    with tarfile.open(fileobj=archive) as tar:
        tar.extractall(zig_cache / 'p', filter='data')
    print(f'Zig packages from {url}', flush=True)
    return True


def main(work_dir, zig_cache):
    [tarball] = Path(work_dir).glob('ghostty-*.tar.gz')
    archive = Path(work_dir) / f'zig-packages-{tarball.stem}'
    with tarfile.open(archive, 'w') as tar:
        for package in sorted(Path(zig_cache, 'p').glob('*.tar.gz')):
            tar.add(package, package.name)
    subprocess.run(['gh', 'release', 'upload', 'zig-packages', archive, '--repo', REPO], check=True)


if __name__ == '__main__':
    main(*sys.argv[1:])
