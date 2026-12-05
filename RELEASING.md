# Releasing NoBSSounds

Releases are built in GitHub Actions ([release.yml](.github/workflows/release.yml)):
`nbs-<version>-windows-x64.exe` and `nbs-<version>-windows-arm64.exe`, plus
`SHA256SUMS.txt`. Each is built and tested natively, on `windows-latest` and on
GitHub's `windows-11-arm` runner. [ci.yml](.github/workflows/ci.yml) builds and
tests every push to `main` on both.

## Cut a release

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, and
   commit to `main`.
2. Do either of these:
   - In GitHub: **Actions > Release > Run workflow**, on `main`, tick **publish**
     (`gh workflow run release.yml -f publish=true`).
   - Or push a tag: `git tag v0.2.0 && git push origin v0.2.0`.

A manual run without **publish** only builds, which is a safe way to test the pipeline.

## winget

- **Done once already**: the package was first submitted by hand
  (microsoft/winget-pkgs#498003, 0.1.0, x64 only). To submit a version by hand,
  fill in `@VERSION@`, `@DATE@`, `@SHA256_X64@` and `@SHA256_ARM64@` in
  [packaging/winget](packaging/winget) (the hashes are in the release's
  `SHA256SUMS.txt`), put the three files under
  `manifests/f/floatingsidewal/NoBSSounds/<version>/` in a fork of
  [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), and open a
  pull request. `winget validate --manifest <folder>` checks them first. Don't
  open an update while an earlier NoBSSounds pull request is still open there.
- **After that**: with the `WINGET_TOKEN` secret set (a classic GitHub token with
  the `public_repo` scope, on an account with a fork of winget-pkgs), each release
  opens the winget-pkgs pull request by itself. Microsoft's checks and review
  usually take a day or two.
