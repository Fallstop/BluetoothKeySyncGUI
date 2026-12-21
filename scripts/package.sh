#!/usr/bin/env bash
set -euo pipefail

[[ $# -eq 0 || ( $# -eq 1 && $1 == --native ) ]] || { echo "Usage: $0 [--native]" >&2; exit 1; }
cd -- "$(dirname -- "$0")/.."
source scripts/artifacts.sh
app=bluetooth-key-sync
target=${CARGO_TARGET_DIR:-target}
APP_BIN="$target/release/$app"
[[ -x $APP_BIN ]] || { echo "Build first with cargo build --release --locked." >&2; exit 1; }
version=$(binary_version "$APP_BIN")
APP_VERSION=${version##* }
[[ $APP_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Unexpected version '$version'." >&2; exit 1; }
if [[ ${GITHUB_REF_TYPE:-} == tag && $GITHUB_REF_NAME != "v$APP_VERSION" ]]; then
    echo "Tag $GITHUB_REF_NAME disagrees with version $APP_VERSION." >&2
    exit 1
fi

arch=$(binary_arch "$APP_BIN")
stem="$app-$APP_VERSION-linux-$arch"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
bundle="$work/$stem"
artifacts="$work/packages"
mkdir -p "$artifacts"
install -Dm755 -t "$bundle" "$APP_BIN" scripts/install.sh
install -Dm644 -t "$bundle" LICENSE.md dist/INSTALL.txt
install -Dm644 -t "$bundle/docs" docs/cli.md
install -Dm644 -t "$bundle/assets/fonts" assets/fonts/OFL.txt assets/fonts/SpaceGrotesk-OFL.txt
install -Dm644 -t "$bundle/dist" dist/logo.svg dist/nz.jmw."$app".{desktop,metainfo.xml,mime.xml}

export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(stat -c %Y "$APP_BIN")}
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    -C "$work" -cJf "$artifacts/$stem.tar.xz" "$stem"

if [[ ${1:-} == --native ]]; then
    case $arch in
        x86_64) APP_ARCH=amd64 ;;
        aarch64) APP_ARCH=arm64 ;;
        *) echo "Only the portable archive supports $arch." >&2; exit 1 ;;
    esac
    # Measure the actual linked baseline, which varies between build hosts.
    GLIBC=$(readelf --version-info "$APP_BIN" | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' |
        cut -d_ -f2 | sort -V | tail -1)
    export APP_VERSION APP_ARCH GLIBC
    config="$PWD/dist/nfpm.yaml"
    for format in deb rpm archlinux; do
        (cd "$bundle" && nfpm package --config "$config" --packager "$format" --target "$artifacts/")
    done
fi

(cd "$artifacts" && sha256sum -- ./* > "SHA256SUMS-$arch")
install -Dm644 -t "$target/packages" "$artifacts/"*
echo "Packages and checksums are in $target/packages."
