# Our releases

We start **Binary release** by hand on `terminal-sidebar`, after the merge of a pull request whose CI passed:

```sh
gh workflow run release.yml -R rubas/rex-rune --ref terminal-sidebar
```

It builds only what our machines install and publishes nothing. We put its files on a prerelease named `by-state-` and the first eight characters of the commit, and the machines pin that commit and the SHA-256 of each file.

| Artifact | File on the prerelease |
| --- | --- |
| `linux-pacman` | `rex-rune-bin-<version>-1-aarch64.pkg.tar.zst`, the client for Linux on aarch64 |
| `mobile-x86_64`, `mobile-aarch64` | `rex-rune-mobile-linux-x86_64`, `rex-rune-mobile-linux-aarch64`, the bridge of the iPhone app |

The workflow doesn't build the bridge for macOS. Build it on a Mac from the same commit with `cargo build --locked --release --no-default-features --bin rex-rune-mobile` and add it as `rex-rune-mobile-macos-aarch64`.

The workflow runs no lint and no tests, because CI ran them on the pull request. CI has no ARM job for Linux, so nothing runs the tests there. The client needs glibc 2.39 or newer, the version of the Ubuntu runner that builds it. `scripts/package-release.py` packs the client, its launcher and icons, the licenses and a `BUILD-INFO` with the commit into a tarball, and `scripts/package-arch.py` makes the pacman package from it.

## Public releases

Upstream's signed releases came from a `v*` tag, with AppImages, `.deb` and `.rpm` packages, an install script and a package site. We publish none of that. Commit `4541acc2` is the last one that has the jobs, their scripts and [their documentation](https://github.com/rubas/rex-rune/blob/4541acc2/docs/releases.md).

## The rex-linux names

The client was `rex-linux` through 0.7.x. Our updater reads upstream's releases, and people still have 0.7.x installs, so two names stay:

| Kept | Where | Who depends on it |
| --- | --- | --- |
| Product id `rex-linux` | The updater's check of `latest.json` and of the trusted comment in its signature | Upstream signs its releases with this id |
| The `rex-linux` command | A link in the pacman package and in upgraded installs. `--version` answers `rex-linux X.Y.Z` through it | Users' scripts and key bindings, and the 0.7.x updater, which runs `bin/rex-linux --version` before it installs |

`src/legacy.rs` and `migrate_legacy_install` move the settings and the installation of a 0.7.x client. They can go once nobody updates from 0.7.x.
