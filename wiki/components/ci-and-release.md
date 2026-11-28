---
summary: CI jobs, test suites, local setup on each platform, and the release workflow with its known gaps
sources: [.github/workflows/ci.yml, .github/workflows/release.yml, tests/e2e/README.md, tests/docs/check-docs.py, CONTRIBUTING.md]
updated: 2026-11-28
---

# CI and release

## Checks

The commands are in the root `CLAUDE.md` ("Build and test") and [CONTRIBUTING.md](../../CONTRIBUTING.md).
CI ([ci.yml](../../.github/workflows/ci.yml)) runs six jobs across Windows, Linux and macOS: `rust`,
`docs`, `linux`, `macos`, `mod`, `powershell`. The `docs` job runs [check-docs.py](../../tests/docs/check-docs.py)
(links and anchors, versions, platform lists, the next version from the CHANGELOG, this wiki's index)
and requires a CHANGELOG line when code changes. Fake-environment suites:
[tests/e2e](../../tests/e2e/README.md). Real-login scripts are run only by the owner (`real-test` skill).

## Local setup notes

- **Windows without MSVC Build Tools**: `RUSTUP_TOOLCHAIN=1.98.0-x86_64-pc-windows-gnu`, plus MinGW binutils on PATH (`windres` for the icon in `crates/quayflow/build.rs`, `dlltool`); WinLibs `mingw64\bin` works.
- **Python** is needed by `.claude/hooks/guard.py` (it blocks every Bash command when missing), the docs check, the fake API and the fake `security`. The Windows Store alias is not a Python.

## Release

An annotated tag `vX.Y.Z` runs [release.yml](../../.github/workflows/release.yml): reproducible double
build, attestations, assets, then `verify`. Steps: the `release` skill. Users verify with
[verify-release](../../docs/verify-release.md).

**Known gaps** ([0.5.0 review](../raw/reviews/2026-11-28-pre-0.5.0.md)): the release is public before
`verify` runs; nothing checks that the tagged commit passed CI on `main`, and `cancel-in-progress`
skips runs of commits pushed together. Until fixed, tag only a commit with its own green CI run.

## See also

- [CLI and installers](cli-and-installers.md), [Lessons](../lessons/test-gaps.md)
