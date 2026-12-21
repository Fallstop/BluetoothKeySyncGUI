#!/usr/bin/env bash
set -euo pipefail

app=bluetooth-key-sync
id=nz.jmw.$app
data=${XDG_DATA_HOME:-$HOME/.local/share}
binary="$HOME/.local/bin/$app"
launcher="$data/applications/$id.desktop"
icon="$data/icons/hicolor/scalable/apps/$id.svg"
metadata="$data/metainfo/$id.metainfo.xml"
mime="$data/mime/packages/$id.xml"
licenses="$data/licenses/$app"
guide="$data/doc/$app/cli.md"
owned=("$binary" "$icon" "$metadata" "$mime" "$licenses/LICENSE.md" "$licenses/OFL.txt" "$licenses/SpaceGrotesk-OFL.txt" "$guide" "$launcher")
marker=X-BluetoothKeySync-UserInstall=true

fail() { echo "$*" >&2; exit 1; }

refresh_keyway_associations() {
    if command -v update-mime-database >/dev/null; then
        update-mime-database "$data/mime" || echo "Could not refresh file types." >&2
    fi
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$data/applications" || echo "Could not refresh file associations." >&2
    fi
}

[[ $# -eq 0 || ( $# -eq 1 && $1 == --uninstall ) ]] || fail "Usage: $0 [--uninstall]"
[[ -z ${SUDO_USER:-} ]] || fail "Run this installer as your desktop user without sudo."
[[ $HOME == /* && $data == /* ]] || fail "HOME and XDG_DATA_HOME must be absolute paths."
[[ ! $HOME =~ [[:cntrl:]=] ]] || fail "The desktop launcher cannot use this home path."

if ! grep -Fxq "$marker" "$launcher" 2>/dev/null; then
    for file in "${owned[@]}"; do
        [[ ! -e $file && ! -L $file ]] || fail "Another installation owns $file. Leaving it in place."
    done
fi

if [[ ${1:-} == --uninstall ]]; then
    rm -f -- "${owned[@]}"
    refresh_keyway_associations
    rmdir -- "$licenses" "${guide%/*}" 2>/dev/null || true
    echo "Removed Keyway from this account."
    exit 0
fi

dir=$(cd -- "$(dirname -- "$0")" && pwd)
source_bin="$dir/$app"
if [[ ! -f $source_bin ]]; then
    dir="$dir/.."
    source_bin="${CARGO_TARGET_DIR:-$dir/target}/release/$app"
fi
[[ -f $source_bin && -x $source_bin ]] || fail "Build first with cargo build --release --locked."

# Desktop sessions may omit ~/.local/bin from PATH. Exec is parsed twice.
escaped=$(printf '%s' "$binary" | sed 's/[\\$"`]/\\&/g; s/\\/\\\\/g; s/%/%%/g')
entry=$(mktemp)
trap 'rm -f -- "$entry"' EXIT
while IFS= read -r line; do
    case $line in
        '[Desktop Entry]') printf '%s\n%s\n' "$line" "$marker" ;;
        "Exec=$app %f") printf 'Exec="%s" %%f\n' "$escaped" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "$dir/dist/$id.desktop" > "$entry"

install -Dm644 -T "$entry" "$launcher"
install -Dm644 -T "$dir/dist/logo.svg" "$icon"
install -Dm644 -T "$dir/dist/$id.metainfo.xml" "$metadata"
install -Dm644 -T "$dir/dist/$id.mime.xml" "$mime"
install -Dm644 -T "$dir/LICENSE.md" "$licenses/LICENSE.md"
install -Dm644 -t "$licenses" "$dir/assets/fonts/OFL.txt" "$dir/assets/fonts/SpaceGrotesk-OFL.txt"
install -Dm644 -T "$dir/docs/cli.md" "$guide"
install -Dm755 -T "$source_bin" "$binary"
refresh_keyway_associations
echo "Open Keyway from your applications menu or run $binary."
