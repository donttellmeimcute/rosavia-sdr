#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
flutter pub get
cargo +1.100.1 rustc --manifest-path core/Cargo.toml --locked --release --lib --target aarch64-apple-ios --crate-type staticlib
cp core/target/aarch64-apple-ios/release/librosavia.a ios/Flutter/
# El icono para la tienda debe ser RGB aunque todos los píxeles sean opacos.
# Conserva el original que genera tool/icons.dart.
icon=ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-1024x1024@1x.png
(
    tmp=$(mktemp -d)
    cp "$icon" "$tmp/original.png"
    trap 'cp "$tmp/original.png" "$icon"; rm -f "$tmp/original.png" "$tmp/rgb.png"; rmdir "$tmp"' EXIT
    xcrun pngcrush -q -c 2 "$tmp/original.png" "$tmp/rgb.png"
    test "$(od -An -t u1 -j 25 -N 1 "$tmp/rgb.png" | tr -d ' ')" = 2
    cp "$tmp/rgb.png" "$icon"
    flutter build ios --release --no-codesign
)
# Verificar que el enlazador conserva la interfaz FFI que usa Dart.
app=build/ios/iphoneos/Runner.app
nm -gU "$app/Runner" > build/ios/exports.txt
for name in rv_start rv_stop rv_set rv_tone rv_doppler rv_sql rv_gain rv_filter rv_tx rv_key rv_state \
            rv_sstv_modes rv_sstv_read rv_tx_image rv_sstv_loop; do
    grep -q "_$name$" build/ios/exports.txt
done
mkdir -p build/ios/Payload
ditto "$app" build/ios/Payload/Runner.app
(cd build/ios && ditto -c -k --keepParent Payload Rosavia-SDR-iOS-unsigned.ipa)
