#!/usr/bin/env bash
# Builds target/real.apk. Needs the Android SDK (platform 35, build tools 35), an NDK, a JDK and Rust.
#   ANDROID_JAR   .../platforms/android-35/android.jar
#   BUILD_TOOLS   .../build-tools/35.0.0
#   NDK           .../ndk/<version>
#   ABIS          "arm64-v8a" by default; also armeabi-v7a, x86_64
#   KEYSTORE, KEYSTORE_PASS   signing key; a throwaway one is made if not given
set -euo pipefail
cd "$(dirname "$0")/.."
out=$PWD/target/apk; mkdir -p "$out"; rm -rf "$out/stage" "$out/classes" "$out/dex"; mkdir -p "$out/stage" "$out/classes" "$out/dex"
bin=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
for abi in ${ABIS:-arm64-v8a}; do
  case $abi in
    arm64-v8a) t=aarch64-linux-android; c=$t;;
    armeabi-v7a) t=armv7-linux-androideabi; c=armv7a-linux-androideabi;;
    x86_64) t=x86_64-linux-android; c=$t;;
    *) echo "Unknown ABI $abi"; exit 1;;
  esac
  u=${t//-/_}; U=${u^^}
  env "CC_$u=$bin/${c}26-clang" "CXX_$u=$bin/${c}26-clang++" "AR_$u=$bin/llvm-ar" "CXXSTDLIB_$u=c++_static" "CARGO_TARGET_${U}_LINKER=$bin/${c}26-clang" \
    "CARGO_TARGET_${U}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-lc++_static -C link-arg=-lc++abi -C link-arg=-Wl,-z,defs" \
    cargo rustc --release --lib --crate-type cdylib --target "$t"
  mkdir -p "$out/stage/lib/$abi"; cp "target/$t/release/libreal.so" "$out/stage/lib/$abi/"
done
javac -nowarn -source 11 -target 11 -classpath "$ANDROID_JAR" -d "$out/classes" android/java/app/real/studio/*.java
"$BUILD_TOOLS/d8" --release --min-api 26 --lib "$ANDROID_JAR" --output "$out/dex" $(find "$out/classes" -name '*.class')
"$BUILD_TOOLS/aapt2" compile --dir android/res -o "$out/res.zip"
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest android/AndroidManifest.xml -o "$out/raw.apk" "$out/res.zip"
cp "$out/dex/classes.dex" "$out/stage/"; (cd "$out/stage" && zip -qr "$out/raw.apk" classes.dex lib)
"$BUILD_TOOLS/zipalign" -f -p 4 "$out/raw.apk" "$out/aligned.apk"
if [ -z "${KEYSTORE:-}" ]; then
  KEYSTORE=$out/debug.keystore; KEYSTORE_PASS=android
  [ -f "$KEYSTORE" ] || keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android -alias real -dname "CN=Real debug" -keyalg RSA -keysize 2048 -validity 10000 >/dev/null 2>&1
fi
export KEYSTORE_PASS
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASS --out target/real.apk "$out/aligned.apk"
"$BUILD_TOOLS/apksigner" verify target/real.apk && ls -la target/real.apk
