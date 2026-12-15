# Releasing

A release is a pushed tag. `.github/workflows/release.yml` then:

1. checks that the tag is `v` plus the version in `Cargo.toml`;
2. runs the tests;
3. builds `micwm.app` for Apple Silicon, signs it with the Developer ID certificate and
   the hardened runtime, notarizes it, and staples the ticket (`scripts/release.sh`);
4. zips the stapled app, then packs it into a disk image (`scripts/dmg.sh`), signs the
   image, notarizes it, and staples its ticket;
5. publishes a GitHub release with `micwm-<version>-arm64.zip`, `micwm-<version>-arm64.dmg`,
   and a `.sha256` for each;
6. once the repository is public, writes `Casks/micwm.rb` to `micovi/homebrew-tap`.

## Cutting a release

```sh
# bump `version` in Cargo.toml, then
cargo check            # updates Cargo.lock
git commit -am "Release 0.2.0"
git tag v0.2.0
git push origin main v0.2.0
```

## Trying it locally

```sh
MICWM_SKIP_NOTARIZE=1 MICWM_SIGN_IDENTITY="<identity>" scripts/release.sh
```

Without `MICWM_SKIP_NOTARIZE` it also needs the three `NOTARY_*` variables below, with
`NOTARY_KEY` the path of the `.p8` file.

Both scripts need [uv](https://docs.astral.sh/uv/): `scripts/dmg.sh` runs a pinned
[dmgbuild](https://dmgbuild.readthedocs.io/) through `uvx`. dmgbuild writes the Finder
window layout itself, so it needs neither Finder nor AppleScript.

## The disk image

Opened, the image shows `micwm.app` on the left and a shortcut to Applications on the
right, over a pixel-art meadow with an arrow and "Drag micwm to Applications". To try it
without a release, after `scripts/bundle.sh`:

```sh
scripts/dmg.sh && open dist/micwm-*-arm64.dmg
```

The artwork is committed, so builds do not redraw it. After changing it, redraw with
uv and ImageMagick:

| Asset | Source | Rebuild |
| --- | --- | --- |
| `assets/icon/micwm.icns`, the app and volume icon | `assets/icon/make.py` | `assets/icon/build.sh` |
| `assets/dmg/background.tiff`, the window background at 1x and 2x | `assets/dmg/make.py`, `assets/dmg/meadow.webp` | `assets/dmg/build.sh` |

The window layout (size, icon positions, icon size) is in `scripts/dmg-settings.py`;
the background is drawn for a 660 x 400 point window with the icons centered at
(165, 200) and (495, 200).

## Secrets

Set them in the repository's `release` environment
(Settings › Environments › release), so only the release job sees them.

| Secret | What it is |
| --- | --- |
| `MACOS_CERT_P12` | The Developer ID Application certificate and its private key, exported from Keychain Access as `.p12`, then `base64 -i cert.p12 \| pbcopy` |
| `MACOS_CERT_PASSWORD` | The password chosen when exporting the `.p12` |
| `MACOS_SIGN_IDENTITY` | The identity's name, `Developer ID Application: <Name> (<TEAMID>)` |
| `NOTARY_KEY_P8` | An App Store Connect API key (Users and Access › Integrations › Team Keys, role Developer): the `.p8` file's contents |
| `NOTARY_KEY_ID` | That key's ID |
| `NOTARY_ISSUER_ID` | The issuer ID shown above the keys |
| `TAP_TOKEN` | A fine-grained token with Contents read and write on `micovi/homebrew-tap` only; needed once the repository is public |

## Homebrew

The cask installs from the release zip, not the disk image. It downloads the zip
without credentials, so it works only once this repository is public. Then create the
public `micovi/homebrew-tap` repository and add `TAP_TOKEN`; from the next release on,
users install with

```sh
brew install --cask micovi/tap/micwm
```
