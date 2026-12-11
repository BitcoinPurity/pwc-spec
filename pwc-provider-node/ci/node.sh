# Sourced by the CI scripts: installs Node.js 22 for this agent under ~/.cache unless it is there, checked against
# the SHA-256 sums of nodejs.org, and puts it first in PATH. actions/setup-node is not used because it needs a
# GitHub workflow token, which this pipeline lacks.
node_install() {
    local os arch ext
    case "$(uname -s)" in
        Linux) os=linux ext=tar.gz ;;
        Darwin) os=darwin ext=tar.gz ;;
        MINGW* | MSYS* | CYGWIN*) os=win ext=zip ;;
        *) echo "unsupported system $(uname -s)" >&2; return 1 ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) arch=x64 ;;
        arm64 | aarch64) arch=arm64 ;;
        *) echo "unsupported machine $(uname -m)" >&2; return 1 ;;
    esac
    local dir="$HOME/.cache/pwc-node-22-$os-$arch"
    if [ ! -x "$dir/home/bin/node" ] && [ ! -x "$dir/home/node.exe" ]; then
        rm -rf "$dir"
        mkdir -p "$dir/unpacked"
        local dist=https://nodejs.org/dist/latest-v22.x archive
        curl -fsSL "$dist/SHASUMS256.txt" -o "$dir/SHASUMS256.txt"
        archive="$(grep -o "node-v22\.[0-9.]*-$os-$arch\.$ext" "$dir/SHASUMS256.txt" | head -n 1)"
        curl -fsSL "$dist/$archive" -o "$dir/$archive"
        if command -v sha256sum >/dev/null; then
            (cd "$dir" && grep " $archive\$" SHASUMS256.txt | sha256sum -c -)
        else
            (cd "$dir" && grep " $archive\$" SHASUMS256.txt | shasum -a 256 -c -)
        fi
        if [ "$ext" = zip ]; then
            unzip -q "$dir/$archive" -d "$dir/unpacked"
        else
            tar -xzf "$dir/$archive" -C "$dir/unpacked"
        fi
        mv "$dir/unpacked/$(ls "$dir/unpacked")" "$dir/home"
        rm -rf "$dir/unpacked" "$dir/$archive"
    fi
    if [ "$os" = win ]; then
        export PATH="$dir/home:$PATH"
    else
        export PATH="$dir/home/bin:$PATH"
    fi
    echo "node $(node --version), npm $(npm --version)"
}

LIBRARY=pwc_provider_node.node
PLATFORMS="linux-x86_64 linux-aarch64 macos-aarch64 windows-x86_64"
