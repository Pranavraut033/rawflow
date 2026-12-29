# Releasing

Pushing a `vX.Y.Z` tag runs `.github/workflows/release.yml`: it builds the `rawflow` command for macOS arm64
and Linux x86_64 (no CLIP; Windows waits on a non-Unix `serve`), builds `Rawflow.app`, signs and notarises it when the secrets below
exist, and publishes a GitHub Release. Tags `v0.*` are marked pre-release.

## One-time: signing secrets

Without these the app ships ad-hoc signed and the run prints a warning. Set them from your own machine:

```bash
base64 -i DeveloperID.p12 | gh secret set MACOS_CERT_P12
```

```bash
gh secret set MACOS_CERT_PASSWORD
```

```bash
gh secret set ASC_KEY_ID
```

```bash
gh secret set ASC_ISSUER_ID
```

```bash
gh secret set ASC_KEY_P8 < AuthKey_XXXXXXXXXX.p8
```

`MACOS_CERT_P12` is the "Developer ID Application" certificate with its private key, exported from Keychain Access.
The `ASC_*` values come from an App Store Connect API key (Users and Access → Integrations, role Developer).

## Each release

1. Set `version` in `Cargo.toml` (`[workspace.package]`) and run `cargo check` so `Cargo.lock` follows.
2. Move `CHANGELOG.md`'s Unreleased entries under `## [X.Y.Z] - YYYY-MM-DD`; rewrite `RELEASE_NOTES.md` for users.
3. Commit both: `chore(release): vX.Y.Z`.
4. Tag and push (this publishes):

```bash
git tag -a vX.Y.Z -m vX.Y.Z && git push origin main vX.Y.Z
```

If the run fails, fix it, delete the release and tag (`gh release delete vX.Y.Z --cleanup-tag`), and tag again.

A manual run (`gh workflow run release`) builds every artifact without publishing, to check the builds before tagging.

## After the release: the website

The site (`rawflow-site`, a separate repo) only links to GitHub until a release has a `.dmg`. Then set `MODE = 'download'` in its
`build.mjs`, run `npm run -s check` (it fails while no public release has a `.dmg`) and redeploy `dist/`, with the owner's yes. The
download button reads the GitHub releases API without signing in, so this repo must be public. It takes the first `.dmg` asset it
finds, so keep one Mac `.dmg` per release.
