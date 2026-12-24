#!/usr/bin/env bash
# Builds target/real.ipa on a Mac with Xcode and Rust. It is not signed: sign it with your own Apple ID to install it.
#   ios/build.sh        for iPhone and iPad
#   ios/build.sh sim    target/sim/Real.app, for the simulator
set -euo pipefail
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=14.0
arch=arm64
if [ "${1:-}" = sim ] && [ "$(uname -m)" = x86_64 ]; then arch=x86_64 t=x86_64-apple-ios sdk=iphonesimulator min=-mios-simulator-version-min=14.0 app=target/sim/Real.app
elif [ "${1:-}" = sim ]; then t=aarch64-apple-ios-sim sdk=iphonesimulator min=-mios-simulator-version-min=14.0 app=target/sim/Real.app
else t=aarch64-apple-ios sdk=iphoneos min=-miphoneos-version-min=14.0 app=target/Payload/Real.app; fi
cargo rustc --release --lib --crate-type staticlib --target $t
rm -rf "$app"; mkdir -p "$app"
xcrun --sdk $sdk clang -arch $arch $min -fobjc-arc -fmodules -O2 -Wno-deprecated-declarations ios/main.m "target/$t/release/libreal.a" -o "$app/Real" \
  -framework UIKit -framework GLKit -framework OpenGLES -framework QuartzCore -framework AVFoundation -framework AudioToolbox -framework CoreAudio \
  -framework PhotosUI -framework MetricKit -framework CoreMedia -framework CoreGraphics -framework UniformTypeIdentifiers -framework Security -framework CoreFoundation -framework Foundation -lc++ -liconv
strip -x "$app/Real" 2>/dev/null || true
cp ios/Info.plist "$app/"
plutil -insert DTPlatformName -string $sdk -insert CFBundleSupportedPlatforms -json "[\"$([ $sdk = iphoneos ] && echo iPhoneOS || echo iPhoneSimulator)\"]" "$app/Info.plist" 2>/dev/null || \
  { plutil -insert DTPlatformName -string $sdk "$app/Info.plist"; plutil -insert CFBundleSupportedPlatforms -json "[\"$([ $sdk = iphoneos ] && echo iPhoneOS || echo iPhoneSimulator)\"]" "$app/Info.plist"; }
for i in "Icon@2x 120" "Icon@3x 180" "IconPad@2x~ipad 152"; do set -- $i; sips -z $2 $2 assets/icon.png --out "$app/$1.png" >/dev/null; done
codesign --force --sign - "$app"
[ $sdk = iphonesimulator ] || (cd target && rm -f real.ipa && zip -qr real.ipa Payload && ls -la real.ipa)
