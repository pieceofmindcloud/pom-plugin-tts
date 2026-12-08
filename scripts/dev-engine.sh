#!/usr/bin/env bash
# Rebuild step of the POM's local development rebuild (`development.rebuild`
# in ui/manifest.json): compiles the speech engine (`engine/`) into
# $POM_PLUGIN_OUT_DIR/engine/pom-tts-engine, which build.rs records so the
# library finds it. The mounted source is read-only, so the build writes
# only under $POM_PLUGIN_OUT_DIR. sherpa-onnx downloads its prebuilt
# libraries on the first build.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
out="${POM_PLUGIN_OUT_DIR:?dev-engine: POM_PLUGIN_OUT_DIR is not set}"
command -v cargo >/dev/null 2>&1 || { echo 'dev-engine: cargo is required' >&2; exit 2; }

CARGO_TARGET_DIR="$out/engine-target" cargo build --release --locked \
  --manifest-path "$root/engine/Cargo.toml" >&2
mkdir -p "$out/engine"
cp "$out/engine-target/release/pom-tts-engine" "$out/engine/pom-tts-engine.tmp"
mv "$out/engine/pom-tts-engine.tmp" "$out/engine/pom-tts-engine"
