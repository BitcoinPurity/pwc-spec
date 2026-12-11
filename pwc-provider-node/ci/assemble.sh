#!/usr/bin/env bash
# Packs the npm package with the native libraries of every platform from natives/<platform>/ and checks it.
# With --publish <tag>, also publishes it to GitHub Packages; <tag> must be pwc-provider-node-v<version>.
# Usage, from pwc-provider-node/: ci/assemble.sh [--publish <tag>]
set -euo pipefail
. "$(dirname "$0")/node.sh"

# The artifact download may nest each library below natives/<platform>/; bring it to natives/<platform>/<library>.
echo "downloaded:"; find natives -type f | sort
for p in $PLATFORMS; do
    found=$(find "natives/$p" -type f -name "$LIBRARY" 2>/dev/null | head -n 1)
    [ -n "$found" ] || { echo "missing $LIBRARY under natives/$p" >&2; exit 1; }
    [ "$found" = "natives/$p/$LIBRARY" ] || mv "$found" "natives/$p/$LIBRARY"
done
node_install
npm ci
npm run build
version=$(node -p 'require("./package.json").version')
npm pack
tarball="bitcoinpurity-pwc-provider-node-$version.tgz"
listing=$(tar -tzf "$tarball")
for entry in package/package.json package/dist/index.js package/dist/index.d.ts package/dist/demo.js \
    $(for p in $PLATFORMS; do echo "package/natives/$p/$LIBRARY"; done); do
    grep -qx "$entry" <<<"$listing" || { echo "$tarball lacks $entry" >&2; exit 1; }
done
echo "$tarball: dist and the libraries of $PLATFORMS"

if [ "${1:-}" = --publish ]; then
    tag="${2:?the tag}"
    [ "$tag" = "pwc-provider-node-v$version" ] || { echo "tag $tag does not match version $version" >&2; exit 1; }
    : "${PWC_PACKAGES_TOKEN:?}"
    # npm reads the token from the environment through this file, which holds only the variable's name.
    npmrc="$(mktemp)"
    trap 'rm -f "$npmrc"' EXIT
    echo '//npm.pkg.github.com/:_authToken=${PWC_PACKAGES_TOKEN}' >"$npmrc"
    npm publish "$tarball" --userconfig "$npmrc"
fi
