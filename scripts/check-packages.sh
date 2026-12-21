#!/usr/bin/env bash
# Run after ./scripts/package.sh --native.
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
source scripts/artifacts.sh
app=bluetooth-key-sync
id=nz.jmw.$app
target=$(realpath "${CARGO_TARGET_DIR:-target}")
binary="$target/release/$app"
packages="$target/packages"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export HOME="$work/Temporary home" XDG_DATA_HOME="$work/Data"
unset SUDO_USER

checksums="$packages/SHA256SUMS-$(binary_arch "$binary")"
(cd "$packages" && sha256sum --check "$checksums")
[[ $(wc -l < "$checksums") == 4 ]]
while read -r _ file; do
    archive="$packages/$file"
    if [[ $archive == *.tar.xz ]]; then
        tar -C "$work" -xf "$archive" --strip-components=1
        continue
    fi
    root=$(mktemp -d "$work/installed.XXXXXX")
    if [[ $archive == *.deb ]]; then
        dpkg-deb --extract "$archive" "$root"
    else
        bsdtar -xf "$archive" -C "$root"
    fi
    cmp "$binary" "$root/usr/bin/$app"
    cmp "dist/$id.desktop" "$root/usr/share/applications/$id.desktop"
    cmp "dist/$id.metainfo.xml" "$root/usr/share/metainfo/$id.metainfo.xml"
    cmp "dist/$id.mime.xml" "$root/usr/share/mime/packages/$id.xml"
    cmp dist/logo.svg "$root/usr/share/icons/hicolor/scalable/apps/$id.svg"
    cmp docs/cli.md "$root/usr/share/doc/$app/cli.md"
    cmp LICENSE.md "$root/usr/share/licenses/$app/LICENSE.md"
    cmp assets/fonts/OFL.txt "$root/usr/share/licenses/$app/OFL.txt"
    cmp assets/fonts/SpaceGrotesk-OFL.txt "$root/usr/share/licenses/$app/SpaceGrotesk-OFL.txt"
    binary_version "$root/usr/bin/$app"
done < "$checksums"

launcher="$XDG_DATA_HOME/applications/$id.desktop"
installed="$HOME/.local/bin/$app"
"$work/install.sh"
"$work/install.sh"
cmp "$binary" "$installed"
cmp docs/cli.md "$XDG_DATA_HOME/doc/$app/cli.md"
cmp assets/fonts/OFL.txt "$XDG_DATA_HOME/licenses/$app/OFL.txt"
cmp assets/fonts/SpaceGrotesk-OFL.txt "$XDG_DATA_HOME/licenses/$app/SpaceGrotesk-OFL.txt"
desktop-file-validate "$launcher"
cmp "dist/$id.mime.xml" "$XDG_DATA_HOME/mime/packages/$id.xml"
grep -Fxq 'MimeType=application/x-keyway+json;' "$launcher"
if command -v update-desktop-database >/dev/null; then
    grep -Fq "application/x-keyway+json=$id.desktop" "$XDG_DATA_HOME/applications/mimeinfo.cache"
fi
if command -v update-mime-database >/dev/null && command -v gio >/dev/null; then
    # Check type recognition without opening the files or contacting a desktop.
    for file in Settings.keyway.json ordinary.json; do
        printf '{}\n' >"$work/$file"
        expected=application/json
        if [[ $file == *.keyway.json ]]; then expected=application/x-keyway+json; fi
        GIO_USE_VFS=local gio info -a standard::content-type "$work/$file" |
            grep -F "standard::content-type: $expected" >/dev/null
    done
fi
grep -Fxq "Exec=\"$installed\" %f" "$launcher"
[[ $(grep -c '^Exec=' "$launcher") == 1 ]]
if grep -q '^Actions=' "$launcher"; then
    echo "Unexpected extra launcher action." >&2
    exit 1
fi
"$work/install.sh" --uninstall
[[ ! -e $XDG_DATA_HOME/mime/packages/$id.xml ]]
if grep -Fq "$id.desktop" "$XDG_DATA_HOME/applications/mimeinfo.cache" 2>/dev/null; then
    echo "The removed launcher is still registered." >&2
    exit 1
fi
[[ ! -e $XDG_DATA_HOME/doc/$app/cli.md && ! -e $installed && ! -e $launcher && ! -e $XDG_DATA_HOME/licenses/$app/OFL.txt && ! -e $XDG_DATA_HOME/licenses/$app/SpaceGrotesk-OFL.txt ]]

# Never replace or remove a binary installed by another tool.
touch "$installed"
if "$work/install.sh" || "$work/install.sh" --uninstall; then
    exit 1
fi
[[ -f $installed && ! -s $installed ]]
