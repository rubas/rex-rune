#!/usr/bin/env python3
"""Package an already-built native release as a tarball, which package-arch.py turns into
the pacman package. Run from any directory. Requires cargo. No server connections or
changes to the user's installation.
"""

import gzip
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile
import tomllib


def run(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def main():
    root = Path(__file__).resolve().parent.parent
    version = tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
    arch = platform.machine()
    binary = root / "target/release/rex-rune"
    actual = run(str(binary), "--version")
    if actual != f"rex-rune {version}":
        raise SystemExit(f"Rebuild before packaging: {actual!r}, expected rex-rune {version}")
    dist = root / "dist"
    dist.mkdir(exist_ok=True)
    name = f"rex-rune-{version}-{arch}-linux-gnu"
    epoch = int(os.environ.get("SOURCE_DATE_EPOCH", run("git", "show", "-s", "--format=%ct", cwd=root)))
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version=1", cwd=root))
    with tempfile.TemporaryDirectory(prefix="rex-package-", dir=dist) as temp:
        stage = Path(temp) / name
        (stage / "bin").mkdir(parents=True)
        shutil.copy2(binary, stage / "bin/rex-rune")
        # The binary embeds the symbols font; its license and provenance go under licenses/.
        shutil.copytree(root / "resources", stage / "resources", ignore=shutil.ignore_patterns("*.ttf"))
        # The pacman package's update helper checks packages against this certificate.
        shutil.copy2(root / "packaging/keys/rex-linux-archive-key.asc", stage / "resources/pacman/archive-key.asc")
        (stage / "scripts").mkdir()
        shutil.copy2(root / "scripts/install-desktop.sh", stage / "scripts/install-desktop.sh")
        for filename in ("LICENSE", "README.md", "CHANGELOG.md"):
            shutil.copy2(root / filename, stage / filename)
        (stage / "install.sh").write_text(
            '#!/usr/bin/env bash\nset -euo pipefail\n'
            'root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"\n'
            f'exec bash "$root/scripts/install-desktop.sh" --copy --receipt-version {version} "$root/bin/rex-rune"\n'
        )
        (stage / "install.sh").chmod(0o755)
        licenses = stage / "licenses"
        licenses.mkdir()
        index = []
        for package in sorted(metadata["packages"], key=lambda p: p["id"]):
            source = Path(package["manifest_path"]).parent
            dest = licenses / f'{package["name"]}-{package["version"]}'
            dest.mkdir(exist_ok=True)
            candidates = set()
            for pattern in ("LICENSE*", "LICENCE*", "COPYING*", "NOTICE*", "*LICENSE*", "licenses/*"):
                candidates.update(source.glob(pattern))
            if package.get("license_file"):
                candidates.add(source / package["license_file"])
            for path in sorted(candidates):
                if path.is_file():
                    shutil.copy2(path, dest / path.name)
            index.append({"name": package["name"], "version": package["version"], "license": package["license"], "source": package["source"]})
        shutil.copytree(root / "vendor/rune/crates/rune/assets", licenses / "rune-assets", ignore=shutil.ignore_patterns("*.ttf", "*.otf", "*.png", "*.svg"))
        shutil.copy2(root / "vendor/rune/LICENSE", licenses / "Rune-LICENSE")
        shutil.copy2(root / "resources/lucide/LICENSE", licenses / "Lucide-LICENSE")
        shutil.copytree(root / "resources/fonts", licenses / "symbols-nerd-font", ignore=shutil.ignore_patterns("*.ttf"))
        # Ghostty is fetched by the build script, rather than appearing in Cargo metadata.
        shutil.copy2(root / "resources/icons/README.md", licenses / "ICON-PROVENANCE.md")
        (licenses / "dependencies.json").write_text(json.dumps(index, indent=2) + "\n")
        shutil.copy2(root / "vendor/ghostty-vt/LICENSE-GHOSTTY", licenses / "Ghostty-LICENSE")
        (stage / "BUILD-INFO").write_text(
            f"version={version}\ncommit={run('git', 'rev-parse', 'HEAD', cwd=root)}\n"
            f"architecture={arch}\n{run('rustc', '--version')}\nzig={run('zig', 'version')}\n"
        )

        def normalize(info):
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mtime = epoch
            return info

        archive = dist / f"{name}.tar.gz"
        # gzip's timestamp is fixed too; do not encode a temporary filename.
        with archive.open("wb") as output:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=epoch) as compressed:
                with tarfile.open(fileobj=compressed, mode="w") as tar:
                    tar.add(stage, arcname=name, filter=normalize)
        print(archive)


if __name__ == "__main__":
    main()
