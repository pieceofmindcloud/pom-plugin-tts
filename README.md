# Text to Speech

A POM plugin (`plugin_code: tts`): text to speech for the whole network.
A machine with the plugin downloads voice packages (Kokoro v1.0 with its
multilingual voices, Piper voices), runs one speech engine
(`engine/`, `pom-tts-engine`, sherpa-onnx on CPU) and publishes a `speech`
service with its voices. The POM node routes `POST /v1/audio/speech` and the
panel's `POST /api/ui/chat/speak` to a machine that offers the voice; the
Jarvis plugin speaks its replies through it (host SDK 13 `speech.speak`).

Voices are named `<engine>:<name>`: `kokoro:pf_dora`, `piper:pt_BR-faber-medium`.

## Layout

| Path | What it is |
|---|---|
| `src/abi.rs` | C ABI v1 boundary (`create`, `ingest`, `query`, `free_buffer`, `shutdown`) |
| `src/lib.rs` | entry `pom_tts_plugin_v1` and the operation dispatch |
| `src/context.rs` | `host.configure`: gateway, workspace root, host API, preferences |
| `src/catalog.rs` | the pinned voice packages (URL, size, SHA-256, license and whether it allows commercial use) and their voices (Kokoro speaker ids in `voices.bin` order) |
| `src/voices.rs` | downloads and unpacking, the installed packages, the engine supervisor, `host.services` / `speech.upstream` |
| `engine/` | `pom-tts-engine`: loopback HTTP server (`GET /pom/health`, `POST /pom/speak` -> WAV, bearer token), its own Cargo project |
| `ui/manifest.json` | `pom-plugin-ui/v1`: menu, routes, screens, i18n, docs, assets |
| `ui/src/host/` | the only code that reads `__POM_HOST__` (SDK helpers, `ready()`) |
| `ui/src/screens/` | one export per screen named in the manifest |
| `i18n/` | catalogs with bare keys; the build prefixes `tts.` |
| `release/manifest.json` | release contract: ABI, `feature_set`, preferences schema |
| `scripts/` | UI build, native build, packaging, CI plan, license server upload; `dev-engine.sh` compiles the engine in the POM's development rebuild |
| `tests/contract.rs` | static contract checks of both manifests |

## Build and verify

```bash
scripts/build-ui.sh
POM_UI_REQUIRE_DIST=1 cargo test --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
tests/test_ci_plan.sh
scripts/package.sh --platform linux-x86_64 --version 0.1.0
```

`scripts/package.sh` writes `dist-release/pom-plugin-tts-<platform>.<ext>`, its
metadata and `pom-plugin-<platform>.json`, the manifest a GitHub release
attaches so the POM can install it from **Plugins > Add from GitHub**.

## Release

Run the **Publish plugin release** workflow with the platforms and a
`vX.Y.Z` tag per platform. A prerelease stays on GitHub; a stable release is
also uploaded to the license server (`POM_RELEASE_TOKEN`, `POM_RELEASE_API`
secrets), the POM's fallback when GitHub refuses or rate-limits.

## Local development in a POM node

With `POM_DEV_MODE=1` and this repository mounted next to the POM (under
`/opt/pom/dev-plugins`), **Plugins** offers a rebuild that runs the
`development.rebuild` steps of `ui/manifest.json`, then `cargo build`, and
installs the result without a license.

The engine is its own Cargo project (`cd engine && cargo test && cargo build
--release`); the first build downloads sherpa-onnx's prebuilt libraries.

## Contract with the node

| Operation | Answer |
|---|---|
| `host.services` | `{kind: "speech", plugin_code, status: starting/ready/error, voices: [{id, engine, name, lang, gender}], in_flight}` while a package is installed |
| `speech.upstream` | `{status: "ready", port, token}` for the node's loopback call to `POST /pom/speak` `{voice, text, speed}` |
| `speech.voices` | the voices installed here |
| `rpc.catalog` / `rpc.download` / `rpc.delete` | the screen's packages (downloads and deletions are admin only) |

## License

The source code is MIT (`LICENSE`). The distributed speech engine links
sherpa-onnx with espeak-ng, so the engine binary is GPL-3.0-or-later
(`LICENSE.GPL-3.0`); `NOTICE` names its corresponding source and the license
of every voice package. The plugin screen shows the same in its About panel,
and flags the voices whose license does not allow commercial use.

## Open items

- A release build has no engine yet: it finds one only through
  `POM_TTS_ENGINE` or `<plugin dir>/engine/pom-tts-engine`. Publish the
  engine as a pinned release asset that the plugin downloads, like the
  Whisper plugin's runtime.
- CPU only; sherpa-onnx's CUDA build needs its shared-library archives.
