#!/usr/bin/env bash
# Merges the installed trees of every platform, from build/stages/<platform>/, into the release package
# build/package/pwc-provider-cpp-<version>.zip, then builds and runs tests/package against the extracted package.
# With --release <tag>, also uploads the package to the GitHub Release of <tag>, created if missing; <tag> must be
# pwc-provider-cpp-v<version>.
# Usage, from pwc-provider-cpp/: ci/package.sh [--release <tag>]
set -euo pipefail
PLATFORMS="linux-x86_64 linux-aarch64 macos-aarch64 windows-x86_64"

library_files() {
    case "$1" in
        linux-*) echo libpwc_provider_c.so ;;
        macos-*) echo libpwc_provider_c.dylib ;;
        windows-*) echo pwc_provider_c.dll pwc_provider_c.dll.lib ;;
    esac
}

version=$(sed -n 's/^project(pwc_provider_cpp VERSION \([0-9.]*\).*/\1/p' CMakeLists.txt)
name="pwc-provider-cpp-$version"
out="$PWD/build/package"
rm -rf "$out"
mkdir -p "$out/$name/lib"

echo "downloaded:"; find build/stages -type f | sort
for p in $PLATFORMS; do
    # The artifact download may nest the tree below build/stages/<platform>/.
    config=$(find "build/stages/$p" -type f -name pwc_provider_cppConfig.cmake | head -n 1)
    [ -n "$config" ] || { echo "no installed tree under build/stages/$p" >&2; exit 1; }
    tree=$(dirname "$(dirname "$config")")
    for f in $(library_files "$p"); do
        [ -f "$tree/lib/$p/$f" ] || { echo "missing lib/$p/$f under $tree" >&2; exit 1; }
    done
    cp -R "$tree/lib/$p" "$out/$name/lib/"
    [ -f "$out/$name/LICENSE" ] || cp -R "$tree/LICENSE" "$tree/cmake" "$tree/include" "$tree/src" "$out/$name/"
done
(cd "$out" && cmake -E tar cf "$name.zip" --format=zip "$name")

mkdir "$out/extracted"
(cd "$out/extracted" && cmake -E tar xf "../$name.zip")
cmake "-DPWC_PREFIX=$out/extracted/$name" "-DPWC_WORK=$out/check" -P tests/package/check.cmake
echo "$out/$name.zip: the libraries of $PLATFORMS"

if [ "${1:-}" = --release ]; then
    tag="${2:?the tag}"
    [ "$tag" = "pwc-provider-cpp-v$version" ] || { echo "tag $tag does not match version $version" >&2; exit 1; }
    : "${PWC_RELEASE_TOKEN:?}" "${PWC_REPOSITORY:?}"
    api="https://api.github.com/repos/$PWC_REPOSITORY/releases"
    headers=(-H "Authorization: Bearer $PWC_RELEASE_TOKEN" -H "Accept: application/vnd.github+json"
        -H "X-GitHub-Api-Version: 2022-11-28")
    status=$(curl -sS "${headers[@]}" -o "$out/release.json" -w '%{http_code}' "$api/tags/$tag")
    if [ "$status" = 404 ]; then
        curl -sS --fail-with-body "${headers[@]}" -o "$out/release.json" -X POST "$api" \
            -d "{\"tag_name\": \"$tag\", \"name\": \"$tag\"}"
    elif [ "$status" != 200 ]; then
        cat "$out/release.json" >&2
        exit 1
    fi
    upload=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["upload_url"].split("{")[0])' \
        "$out/release.json")
    curl -sS --fail-with-body "${headers[@]}" -o /dev/null -H "Content-Type: application/zip" \
        --data-binary "@$out/$name.zip" "$upload?name=$name.zip"
    echo "uploaded $name.zip to the release $tag"
fi
