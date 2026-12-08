#!/usr/bin/env bash
# Build one final native image and generate Kotlin from that exact packaged library.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $# != 4 ]]; then
    echo 'usage: papo-sdk-android.sh <debug|release> <jni-directory> <kotlin-directory> <abis>' >&2
    exit 2
fi
sdk_profile=$1
sdk_jni_directory=$2
sdk_kotlin_directory=$3
sdk_abis=$4
case "$sdk_profile" in
    debug) sdk_cargo_profile=() ;;
    release) sdk_cargo_profile=(--release) ;;
    *) echo 'Unsupported SDK native build profile' >&2; exit 2 ;;
esac

export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_HOME:-$HOME/Android/Sdk}/ndk/30.0.16248370}"
sdk_gstreamer="${GSTREAMER_ROOT_ANDROID:-$HOME/Android/gst}"
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_ALL_STATIC=1 PKG_CONFIG_PATH=
sdk_compilers=("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/clang)
sdk_clang=${sdk_compilers[0]}
[[ -x "$sdk_clang" ]] || { echo 'Missing Android NDK clang' >&2; exit 1; }
IFS=, read -r -a sdk_targets <<< "$sdk_abis"
[[ ${#sdk_targets[@]} -gt 0 ]] || { echo 'No Android ABI selected' >&2; exit 2; }

for sdk_abi in "${sdk_targets[@]}"; do
    case "$sdk_abi" in
        arm64-v8a) sdk_gst_abi=arm64; sdk_clang_target=aarch64-linux-android31 ;;
        x86_64) sdk_gst_abi=x86_64; sdk_clang_target=x86_64-linux-android31 ;;
        *) echo 'Unsupported Android SDK ABI' >&2; exit 2 ;;
    esac
    export PAPO_GST_ABI_ROOT="$sdk_gstreamer/$sdk_gst_abi"
    export PKG_CONFIG_LIBDIR="$PAPO_GST_ABI_ROOT/lib/pkgconfig"
    [[ -f "$PKG_CONFIG_LIBDIR/gstreamer-webrtc-1.0.pc" ]] || {
        echo 'Missing GStreamer Android SDK pkg-config data' >&2; exit 1;
    }
    PAPO_ANDROID_BUILTINS=$("$sdk_clang" --target="$sdk_clang_target" --rtlib=compiler-rt --print-libgcc-file-name)
    export PAPO_ANDROID_BUILTINS
    [[ -f "$PAPO_ANDROID_BUILTINS" ]] || { echo 'Missing Android compiler builtins' >&2; exit 1; }
    # Binding metadata must survive until the generator reads this exact final image.
    CARGO_PROFILE_RELEASE_STRIP=debuginfo cargo ndk -t "$sdk_abi" --platform 31 \
        --link-libcxx-shared -o "$sdk_jni_directory" build --locked \
        -p papo-sdk-android-native "${sdk_cargo_profile[@]}"
done

cargo run --locked -p papo-ffi --features bindgen --bin papo-sdk-bindgen -- \
    generate --library "$sdk_jni_directory/${sdk_targets[0]}/libpapo_sdk_android.so" \
    --language kotlin --out-dir "$sdk_kotlin_directory"
