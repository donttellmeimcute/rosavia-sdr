#!/bin/bash
set -euo pipefail
cd "$RUNNER_TEMP"
app=Payload/Runner.app
info="$app/Info.plist"
bundle=com.donttellmeimcute.rosasdr
test "$(plutil -extract CFBundleIdentifier raw "$info")" = "$bundle"
test "$(plutil -extract CFBundleVersion raw "$info")" = "$BUILD_NUMBER"
test "$(plutil -extract CFBundleShortVersionString raw "$info")" = "$MARKETING_VERSION"
umask 077
chain="$RUNNER_TEMP/rosavia.keychain-db"
password=$(openssl rand -hex 24)
mkdir -p private_keys
trap 'security delete-keychain "$chain" || true; rm -f dist.p12 "private_keys/AuthKey_$ASC_KEY_ID.p8"' EXIT
printf %s "$IOS_P12" | base64 -D > dist.p12
printf %s "$IOS_PROFILE" | base64 -D > "$app/embedded.mobileprovision"
security cms -D -i "$app/embedded.mobileprovision" > profile.plist
plutil -extract Entitlements xml1 -o rights.plist profile.plist
/usr/libexec/PlistBuddy -c "Print :application-identifier" rights.plist | grep -Fx "HV9TQBP67W.$bundle"
/usr/libexec/PlistBuddy -c "Set :keychain-access-groups:0 HV9TQBP67W.$bundle" rights.plist
/usr/libexec/PlistBuddy -c "Delete :keychain-access-groups:1" rights.plist
security create-keychain -p "$password" "$chain"
security set-keychain-settings -lut 3600 "$chain"
security unlock-keychain -p "$password" "$chain"
security import dist.p12 -k "$chain" -P "$IOS_P12_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$chain" >/dev/null
security list-keychains -d user -s "$chain" "$HOME/Library/Keychains/login.keychain-db"
identity=$(security find-identity -v -p codesigning "$chain" | awk '/Apple Distribution/ {print $2;exit}')
test -n "$identity"
for item in "$app"/Frameworks/*.framework "$app"/Frameworks/*.dylib; do
  if test -e "$item"; then
    codesign --force --sign "$identity" --timestamp=none "$item"
  fi
done
codesign --force --sign "$identity" --timestamp=none --entitlements rights.plist --generate-entitlement-der "$app"
codesign --verify --strict --deep "$app"
ditto -c -k --keepParent Payload Rosavia.ipa
printf %s "$ASC_KEY" | base64 -D > "private_keys/AuthKey_$ASC_KEY_ID.p8"
xcrun altool --upload-app --type ios --file Rosavia.ipa --apiKey "$ASC_KEY_ID" --apiIssuer "$ASC_ISSUER_ID"

