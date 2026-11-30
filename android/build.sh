#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
root=$(pwd)
sdk=${ANDROID_SDK_ROOT:-${ANDROID_HOME:?Set ANDROID_SDK_ROOT}}
ndk=${ANDROID_NDK_HOME:-"$sdk/ndk/27.2.12479018"}
sdk_tools="$sdk/build-tools/35.0.0"
android_jar="$sdk/platforms/android-35/android.jar"
clang="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
: "${JAVA_HOME:?Set JAVA_HOME to JDK 21}"
export JAVA_HOME PATH="$JAVA_HOME/bin:$PATH"
export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$root/target}")"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/javac" "$stage/dex" android/build
export RUSTFLAGS="${RUSTFLAGS:-} -Clink-arg=-Wl,-z,max-page-size=16384"
for arch in aarch64 x86_64; do
    target="$arch-linux-android"
    case "$arch" in
      aarch64) abi=arm64-v8a; linker=CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER ;;
      x86_64) abi=x86_64; linker=CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER ;;
    esac
    compiler="$clang/${target}24-clang"
    env "$linker=$compiler" "CC_${arch}_linux_android=$compiler" "AR_${arch}_linux_android=$clang/llvm-ar" \
      cargo build --locked --release -p octopus-android --target "$target"
    mkdir -p "$stage/lib/$abi"
    "$clang/llvm-strip" --strip-unneeded -o "$stage/lib/$abi/liboctopus_android.so" \
        "$CARGO_TARGET_DIR/$target/release/liboctopus_android.so"
done

javac --release 8 -cp "$android_jar" -d "$stage/javac" android/launcher/OctopusActivity.java
jar cf "$stage/launcher.jar" -C "$stage/javac" .
"$sdk_tools/d8" --min-api 24 --lib "$android_jar" --output "$stage/dex" "$stage/launcher.jar"
cp -R android/res "$stage/res"
mkdir -p "$stage/res/drawable-nodpi"
cp client/assets/home-ambient.png "$stage/res/drawable-nodpi/home_ambient.png"
cp client/assets/octopus-glyph.png "$stage/res/drawable/octopus_glyph.png"
"$sdk_tools/aapt2" compile --dir "$stage/res" -o "$stage/resources.zip"
"$sdk_tools/aapt2" link --manifest android/AndroidManifest.xml -I "$android_jar" \
    -A android/assets -o "$stage/app.apk" "$stage/resources.zip"
cp "$stage/dex/classes.dex" "$stage/"
(cd "$stage" && zip -q -X app.apk classes.dex && zip -0 -q -X app.apk lib/*/*.so)
"$sdk_tools/zipalign" -P 16 -f 4 "$stage/app.apk" "$stage/aligned.apk"

keystore=android/build/debug.keystore
if [ ! -f "$keystore" ]; then
    keytool -genkeypair -keystore "$keystore" -alias androiddebugkey -storepass android \
        -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug'
fi
"$sdk_tools/apksigner" sign --ks "$keystore" --ks-pass pass:android --key-pass pass:android \
    --out "$stage/octopus-debug.apk" "$stage/aligned.apk"
"$sdk_tools/apksigner" verify "$stage/octopus-debug.apk"
mv "$stage/octopus-debug.apk" android/build/octopus-debug.apk
printf '%s\n' "$root/android/build/octopus-debug.apk"
