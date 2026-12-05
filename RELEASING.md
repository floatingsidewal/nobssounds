# Releasing NoBSSounds

Releases are built in GitHub Actions ([release.yml](.github/workflows/release.yml)):
`nbs-<version>-windows-x64.exe` plus `SHA256SUMS.txt`.
[ci.yml](.github/workflows/ci.yml) builds and tests every push to `main`.

## Cut a release

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, and
   commit to `main`.
2. Do either of these:
   - In GitHub: **Actions > Release > Run workflow**, on `main`, tick **publish**
     (`gh workflow run release.yml -f publish=true`).
   - Or push a tag: `git tag v0.2.0 && git push origin v0.2.0`.

A manual run without **publish** only builds, which is a safe way to test the pipeline.

## winget

- **First release**: winget-pkgs has no NoBSSounds package yet, so the first
  submission is by hand. Fill in `@VERSION@`, `@DATE@` and `@SHA256@` in
  [packaging/winget](packaging/winget) (the hash is in the release's
  `SHA256SUMS.txt`), put the three files under
  `manifests/f/floatingsidewal/NoBSSounds/<version>/` in a fork of
  [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), and open a
  pull request. `winget validate --manifest <folder>` checks them first.
- **After that**: with the `WINGET_TOKEN` secret set (a classic GitHub token with
  the `public_repo` scope, on an account with a fork of winget-pkgs), each release
  opens the winget-pkgs pull request by itself. Microsoft's checks and review
  usually take a day or two.
