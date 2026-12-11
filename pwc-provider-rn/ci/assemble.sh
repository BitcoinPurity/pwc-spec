#!/usr/bin/env bash
# Assembles the npm package from the Android libraries of ci/android.sh and the xcframework of ci/ios.sh, and
# checks it. With --publish <tag>, also publishes it to GitHub Packages; <tag> must be pwc-provider-rn-v<version>.
# Usage, from pwc-provider-rn/, with android-libs.tgz and ios-xcframework.tgz anywhere below artifacts/:
# ci/assemble.sh [--publish <tag>]
set -euo pipefail
. "$(dirname "$0")/common.sh"

for archive in android-libs.tgz ios-xcframework.tgz; do
    found=$(find artifacts -type f -name "$archive" | head -n 1)
    [ -n "$found" ] || { echo "missing $archive under artifacts/" >&2; exit 1; }
    tar -xzf "$found"
done
node_install
npm ci
# The bindings are read from any slice; every ABI's library holds the same interface.
npx ubrn generate jsi2 all --config ubrn.config.yaml "android/src/main/jniLibs/arm64-v8a/$LIBRARY"
npm run build
version=$(node -p 'require("./package.json").version')
npm pack
tarball="bitcoinpurity-pwc-provider-rn-$version.tgz"
listing=$(tar -tzf "$tarball")
for entry in package/package.json package/dist/index.js package/dist/index.d.ts \
    package/dist/generated/pwc_provider_rn.js package/dist/generated/pwc_provider_rn.d.ts \
    package/PwcProviderRn.podspec package/android/build.gradle package/android/src/main/AndroidManifest.xml \
    $(for abi in $ABIS; do echo "package/android/src/main/jniLibs/$abi/$LIBRARY"; done) \
    package/ios/pwc_provider_rn.xcframework/Info.plist; do
    grep -qx "$entry" <<<"$listing" || { echo "$tarball lacks $entry" >&2; exit 1; }
done
for slice in ios-arm64 ios-arm64_x86_64-simulator; do
    grep -qx "package/ios/pwc_provider_rn.xcframework/$slice/pwc_provider_rn.framework/pwc_provider_rn" <<<"$listing" ||
        { echo "$tarball lacks the xcframework slice $slice" >&2; exit 1; }
done
# The jsi2 bindings open the library by name through the player; the napi ones of the tests by an absolute path.
tar -xOzf "$tarball" package/dist/generated/pwc_provider_rn-ffi.js | grep -q '{ name: "pwc_provider_rn" }' ||
    { echo "$tarball does not hold the jsi2 bindings" >&2; exit 1; }
tar -xOzf "$tarball" package/package.json |
    node -e 'const p = JSON.parse(require("fs").readFileSync(0, "utf8"));
        if (JSON.stringify(p.dependencies) !== JSON.stringify({ "@ubjs/core": "0.31.0-8" })) process.exit(1);' ||
    { echo "$tarball must depend on @ubjs/core only" >&2; exit 1; }
echo "$tarball: dist with the jsi2 bindings, the libraries of $ABIS and the xcframework"

if [ "${1:-}" = --publish ]; then
    tag="${2:?the tag}"
    [ "$tag" = "pwc-provider-rn-v$version" ] || { echo "tag $tag does not match version $version" >&2; exit 1; }
    : "${PWC_PACKAGES_TOKEN:?}"
    # npm reads the token from the environment through this file, which holds only the variable's name.
    npmrc="$(mktemp)"
    trap 'rm -f "$npmrc"' EXIT
    echo '//npm.pkg.github.com/:_authToken=${PWC_PACKAGES_TOKEN}' >"$npmrc"
    npm publish "$tarball" --userconfig "$npmrc"
fi
