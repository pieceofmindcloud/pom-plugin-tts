# Project agent memory

- POM plugin `tts` (`pom-plugin-tts`), created from the POM `creating-pom-plugins` skill. The contract lives in the POM repository: `docs/subsystems/plugins-ui.md` and `docs/subsystems/enterprise-licensing.md`.
- Voices: `src/catalog.rs` pins the packages (sherpa-onnx `tts-models` release; Kokoro speaker ids follow the model's `speaker_names` metadata, pf_dora = 42); `src/voices.rs` downloads to `<plugin dir>/voices/<package>/` and supervises one `pom-tts-engine` child (`engine/`, its own Cargo project, `run/voices.json` catalog it rereads, token in `POM_TTS_TOKEN`). The engine always runs from a copy in `<plugin dir>/engine/` (`staged_engine`): the plugin sandbox (Landlock) executes only from the library's folder and the plugin's own folders, and the development rebuild compiles it under `.pom-dev-plugin-builds`. The node side is `crates/node/src/speech.rs` and `docs/subsystems/speech.md` in the POM repository.
- `src/abi.rs` is the C ABI v1 boundary (entry `pom_tts_plugin_v1` in `src/lib.rs`); keep domain code out of it. `src/lib.rs` dispatches `host.*`, `ui.*`, `rpc.*` and `peer.*` operations; `src/context.rs` reads `host.configure`.
- `query` must answer at once: the node waits 3 s and one slow call blocks every other. Slow work (downloads, child processes, indexing) runs on a thread the plugin owns.
- The plugin host speaks IPC over its own stdin/stdout: any child process gets `Stdio::null()` for stdin and a log file for its output, never the inherited streams.
- Secrets (`gateway.api_key`, `host_api.token`, upstream tokens) never appear in `rpc.*` replies, `host.services`, logs or screens.
- `ui/manifest.json` is the `pom-plugin-ui/v1` screen contract; `release/manifest.json` is the release contract (ABI, feature set, preferences). `ui/src/host/runtime.ts` and `ui/src/host/ready.ts` are the only files that read `__POM_HOST__`. CSS classes use the `pb-` prefix, which `ui/build.mjs` renames to the plugin code.
- `scripts/build-ui.sh` generates the ignored `ui/dist/`; `scripts/package.sh` builds an installable artifact and the per-platform GitHub manifest. The POM local rebuild runs `development.rebuild` with the source read-only (`scripts/dev-ui.sh` writes to `POM_PLUGIN_OUT_DIR`).
- The development machine may have no host Rust toolchain: run cargo inside the `pom-jair-dev` container (`CARGO_HOME=/tmp/cargo-home`, a `CARGO_TARGET_DIR` under `/tmp`).
- Verify with `(cd engine && cargo test && cargo clippy --all-targets -- -D warnings) && scripts/build-ui.sh && POM_UI_REQUIRE_DIST=1 cargo test --locked && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && tests/test_ci_plan.sh`.

## Maintaining this file

Keep this file for knowledge useful to almost every future agent session in this project. Do not repeat what the codebase already shows; point to the authoritative file or command instead. Prefer rewriting or pruning existing entries over appending new ones. When updating this file, preserve this bar for all agents and keep entries concise.
