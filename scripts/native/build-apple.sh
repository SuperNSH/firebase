#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
triple=${1:?usage: build-apple.sh aarch64-apple-ios | aarch64-apple-ios-sim}
case $triple in
  aarch64-apple-ios)
    sdk=iphoneos destination="generic/platform=iOS" slice=ios-arm64 ;;
  aarch64-apple-ios-sim)
    sdk=iphonesimulator destination="generic/platform=iOS Simulator" slice=ios-arm64_x86_64-simulator ;;
  *) echo "no Firebase archives for $triple" >&2; exit 2 ;;
esac

version=$(tr -d '[:space:]' < "$ROOT/crates/nsh-firebase-native/apple.version")
out="${NSH_FIREBASE_APPLE_DIR:-$HOME/Library/Caches/nsh-firebase/apple/$version}/$triple"
package="$ROOT/native/ios/NshFirebase"
work="$package/.build/apple"

(cd "$package" && xcodebuild -quiet -scheme NshFirebaseNative -configuration Release \
  -sdk "$sdk" -destination "$destination" \
  -derivedDataPath "$work/$triple" -clonedSourcePackagesDirPath "$work/packages" \
  ARCHS=arm64 ONLY_ACTIVE_ARCH=NO CODE_SIGNING_ALLOWED=NO build)

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
for object in "$work/$triple/Build/Products/Release-$sdk"/*.o; do
  libtool -static -no_warning_for_no_symbols -o "$staging/lib$(basename "$object" .o).a" "$object"
done
while IFS= read -r framework; do
  name=$(basename "$framework" .framework)
  binary="$framework/$name"
  if lipo -archs "$binary" | grep -q ' '; then
    lipo "$binary" -thin arm64 -output "$staging/lib$name.a"
  else
    cp "$binary" "$staging/lib$name.a"
  fi
done < <(find "$work/packages/artifacts" -path "*/$slice/*" -name '*.framework' \
  \( -name 'FirebaseAnalytics.framework' -o -name 'GoogleAppMeasurement*.framework' -o -name 'GoogleAdsOnDeviceConversion.framework' \))

products=$(swift package --package-path "$package" dump-package | jq -r '.products[] | select(.name == "NshFirebaseNative") | .targets[]')
for name in $products FirebaseAnalytics GoogleAppMeasurement GoogleAppMeasurementIdentitySupport GoogleAdsOnDeviceConversion; do
  [ -f "$staging/lib$name.a" ] || { echo "xcodebuild left no $name" >&2; ls "$staging" >&2; exit 1; }
done
rm -rf "$out"
mkdir -p "$out"
cp "$staging"/*.a "$out/"
echo "Firebase archives for $triple in $out:"
(cd "$out" && du -h ./*.a | sort -h && du -sh .)
