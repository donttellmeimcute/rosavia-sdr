#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
flutter pub get
cargo +1.100.1 rustc --manifest-path core/Cargo.toml --locked --release --lib --target aarch64-apple-ios --crate-type staticlib
cp core/target/aarch64-apple-ios/release/librosavia.a ios/Flutter/
flutter build ios --release --no-codesign
# Verificar que el enlazador conserva la interfaz FFI que usa Dart.
app=build/ios/iphoneos/Runner.app
nm -gU "$app/Runner" > build/ios/exports.txt
for name in rv_start rv_stop rv_set rv_tone rv_sql rv_gain rv_filter rv_tx rv_key rv_state; do
    grep -q "_$name$" build/ios/exports.txt
done
mkdir -p build/ios/Payload
ditto "$app" build/ios/Payload/Runner.app
(cd build/ios && ditto -c -k --keepParent Payload Rosavia-SDR-iOS-unsigned.ipa)
