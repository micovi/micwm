# Releasing

A release is a pushed tag. `.github/workflows/release.yml` then:

1. checks that the tag is `v` plus the version in `Cargo.toml`;
2. runs the tests;
3. builds `micwm.app` for Apple Silicon, signs it with the Developer ID certificate and
   the hardened runtime, notarizes it, and staples the ticket (`scripts/release.sh`);
4. publishes a GitHub release with `micwm-<version>-arm64.zip` and its `.sha256`;
5. once the repository is public, writes `Casks/micwm.rb` to `micovi/homebrew-tap`.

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

The cask downloads the release zip without credentials, so it works only once this
repository is public. Then create the public `micovi/homebrew-tap` repository and add
`TAP_TOKEN`; from the next release on, users install with

```sh
brew install --cask micovi/tap/micwm
```
