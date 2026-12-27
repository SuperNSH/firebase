#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
triple=${1:?usage: build-apple.sh aarch64-apple-ios | aarch64-apple-ios-sim | aarch64-apple-darwin | x86_64-apple-darwin}
case $triple in
  aarch64-apple-ios)
    sdk=iphoneos destination="generic/platform=iOS" slice=ios-arm64 arch=arm64 products_dir=Release-iphoneos ;;
  aarch64-apple-ios-sim)
    sdk=iphonesimulator destination="generic/platform=iOS Simulator" slice=ios-arm64_x86_64-simulator arch=arm64 products_dir=Release-iphonesimulator ;;
  aarch64-apple-darwin)
    sdk=macosx destination="generic/platform=macOS" slice=macos-arm64_x86_64 arch=arm64 products_dir=Release ;;
  x86_64-apple-darwin)
    sdk=macosx destination="generic/platform=macOS" slice=macos-arm64_x86_64 arch=x86_64 products_dir=Release ;;
  *) echo "no Firebase archives for $triple" >&2; exit 2 ;;
esac

binaries=(FirebaseAnalytics GoogleAppMeasurement GoogleAppMeasurementIdentitySupport)
case $sdk in
  macosx) products_wanted=(NshFirebaseBridge NshFirebaseAnalytics NshFirebaseAppCheck NshFirebaseAuthUi NshFirebaseCrashlytics NshFirebaseMessaging NshFirebaseRemoteConfig) ;;
  *) binaries+=(GoogleAdsOnDeviceConversion); products_wanted=() ;;
esac

version=$(tr -d '[:space:]' < "$ROOT/crates/nsh-firebase-native/apple.version")
out="${NSH_FIREBASE_APPLE_DIR:-$HOME/Library/Caches/nsh-firebase/apple/$version}/$triple"
package="$ROOT/native/ios/NshFirebase"
work="$package/.build/apple"

(cd "$package" && xcodebuild -quiet -scheme NshFirebaseNative -configuration Release \
  -sdk "$sdk" -destination "$destination" \
  -derivedDataPath "$work/$triple" -clonedSourcePackagesDirPath "$work/packages" \
  ARCHS="$arch" ONLY_ACTIVE_ARCH=NO CODE_SIGNING_ALLOWED=NO build)

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
for object in "$work/$triple/Build/Products/$products_dir"/*.o; do
  libtool -static -no_warning_for_no_symbols -o "$staging/lib$(basename "$object" .o).a" "$object"
done
for name in "${binaries[@]}"; do
  framework=$(find "$work/packages/artifacts" -path "*/$slice/*" -name "$name.framework" -print -quit)
  [ -n "$framework" ] || continue
  binary="$framework/$name"
  [ -f "$binary" ] || binary="$framework/Versions/A/$name"
  if lipo -archs "$binary" | grep -q ' '; then
    lipo "$binary" -thin "$arch" -output "$staging/lib$name.a"
  else
    cp "$binary" "$staging/lib$name.a"
  fi
done

if [ ${#products_wanted[@]} -eq 0 ]; then
  products=$(swift package --package-path "$package" dump-package | jq -r '.products[] | select(.name == "NshFirebaseNative") | .targets[]')
else
  products="${products_wanted[*]}"
fi
for name in $products "${binaries[@]}"; do
  [ -f "$staging/lib$name.a" ] || { echo "xcodebuild left no $name" >&2; ls "$staging" >&2; exit 1; }
done
rm -rf "$out"
mkdir -p "$out"
cp "$staging"/*.a "$out/"
echo "Firebase archives for $triple in $out:"
(cd "$out" && du -h ./*.a | sort -h && du -sh .)
