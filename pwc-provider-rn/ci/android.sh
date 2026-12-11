#!/usr/bin/env bash
# Builds the release library for the Android ABIs into android-libs.tgz, which holds
# android/src/main/jniLibs/<abi>/libpwc_provider_rn.so. Needs the Rust targets of the ABIs.
# Usage, from pwc-provider-rn/: ci/android.sh
set -euo pipefail
. "$(dirname "$0")/common.sh"

# The agents have no Android NDK: r27c, the long-term support release, goes under ~/.cache unless it is there,
# checked against the SHA-1 sum of Google's repository index, as node_install does with nodejs.org.
ndk=android-ndk-r27c
dir="$HOME/.cache/pwc-$ndk"
if [ ! -x "$dir/home/toolchains/llvm/prebuilt/linux-x86_64/bin/clang" ]; then
    rm -rf "$dir"
    mkdir -p "$dir/unpacked"
    repository=https://dl.google.com/android/repository
    curl -fsSL "$repository/repository2-3.xml" -o "$dir/repository.xml"
    sum=$(tr -d '\n' <"$dir/repository.xml" | grep -oE "[0-9a-f]{40}</checksum>[[:space:]]*<url>$ndk-linux.zip</url>" |
        cut -c1-40)
    [ -n "$sum" ] || { echo "no SHA-1 of $ndk-linux.zip in the repository index" >&2; exit 1; }
    curl -fsSL "$repository/$ndk-linux.zip" -o "$dir/ndk.zip"
    echo "$sum  $dir/ndk.zip" | sha1sum -c -
    unzip -q "$dir/ndk.zip" -d "$dir/unpacked"
    mv "$dir/unpacked/$ndk" "$dir/home"
    rm -rf "$dir/unpacked" "$dir/ndk.zip" "$dir/repository.xml"
fi
export ANDROID_NDK_HOME="$dir/home"
# ubrn builds through cargo-ndk, which links with the NDK's clang.
cargo install cargo-ndk --version 4.1.2 --locked
node_install
npm ci
npx ubrn build jsi2 android --config ubrn.config.yaml --release
for abi in $ABIS; do
    [ -f "android/src/main/jniLibs/$abi/$LIBRARY" ] || { echo "no $LIBRARY for $abi" >&2; exit 1; }
done
tar -czf android-libs.tgz android/src/main/jniLibs
