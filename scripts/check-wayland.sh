#!/usr/bin/env bash
# Exercise real surface geometry on a private Wayland compositor at 150%.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
(( EUID != 0 )) || { echo 'Run the Wayland test as a regular user.' >&2; exit 1; }
for command in sway swaymsg wtype grim convert cmp; do
    command -v "$command" >/dev/null || { echo "Missing $command" >&2; exit 1; }
done
bin=$(test_program)
work=$(mktemp -d)
app=
server=
cleanup() {
    if [[ -n ${app:-} ]]; then kill "$app" 2>/dev/null || true; fi
    if [[ -n ${server:-} ]]; then
        kill "$server" 2>/dev/null || true
        wait "$server" 2>/dev/null || true
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
unset DISPLAY XAUTHORITY SWAYSOCK I3SOCK WAYLAND_DISPLAY WAYLAND_SOCKET
export HOME="$work" XDG_RUNTIME_DIR="$work" XDG_SESSION_TYPE=wayland
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/no-system" DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-session"
cat >"$work/config" <<'SWAY'
xwayland disable
focus_follows_mouse no
default_border none
default_floating_border none
output HEADLESS-1 mode 1920x1440 scale 1.5
for_window [app_id="nz.jmw.bluetooth-key-sync"] floating enable
SWAY
WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    sway -c "$work/config" >"$work/sway.log" 2>&1 &
server=$!
for _ in {1..80}; do
    SWAYSOCK=$(find "$work" -maxdepth 1 -type s -name 'sway-ipc.*.sock' -print -quit)
    WAYLAND_DISPLAY=$(find "$work" -maxdepth 1 -type s -name 'wayland-*' -printf '%f' -quit)
    [[ -S $SWAYSOCK && -S $work/$WAYLAND_DISPLAY ]] && break
    kill -0 "$server" || break
    sleep 0.1
done
[[ -S $SWAYSOCK && -S $work/$WAYLAND_DISPLAY ]] || { cat "$work/sway.log" >&2; exit 1; }
export SWAYSOCK WAYLAND_DISPLAY
export TMPDIR="$work" BKS_UI_TEST_DIR="$work" BKS_REDUCED_MOTION=1 RUST_MIN_STACK=16777216
"$bin" --ignored --exact ui::flow::desktop::rendered_window --test-threads=1 --nocapture &
app=$!
for _ in {1..80}; do
    if swaymsg -rt get_tree | grep -F nz.jmw.bluetooth-key-sync >/dev/null; then break; fi
    kill -0 "$app"
    sleep 0.15
done

# A compositor can keep the same tile while a client draws a smaller buffer
# inside it. Check the visible pixels and their origin, including on first use.
geometry() {
    sleep 0.45
    grim - | convert - -fuzz 8% -trim -format '%wx%h%O' info: 2>/dev/null
}
fold() { wtype -s 150 -M ctrl -k b -m ctrl -s 80; }
wide=$(geometry)
[[ ${wide%%x*} -gt 1200 ]] || { echo "Expected a wide window, saw $wide." >&2; exit 1; }
for cycle in {1..4}; do
    fold
    small=$(geometry)
    [[ ${small%%x*} -lt 1200 ]] || { echo "Did not fold, saw $small." >&2; exit 1; }
    if (( cycle == 2 )); then
        # Focus the Drive breadcrumb in the folded header. Reduced motion
        # makes the returned view pixel-identical without relying on OCR.
        grim -s 1 -t ppm "$work/drive.ppm"
        wtype -s 120 -k F1 -s 350 -k Tab -s 150
        grim -s 1 -t ppm "$work/help.ppm"
        if cmp -s "$work/drive.ppm" "$work/help.ppm"; then
            echo 'Help did not open in the folded window.' >&2
            exit 1
        fi
        wtype -s 120 -k Return -s 350
        grim -s 1 -t ppm - | cmp "$work/drive.ppm" - || {
            echo 'The Drive breadcrumb did not return from Help.' >&2
            exit 1
        }
        echo 'Verified folded breadcrumb focus and return.'
    fi
    fold
    actual=$(geometry)
    [[ $actual == "$wide" ]] || { echo "Window moved from $wide to $actual." >&2; exit 1; }
done
swaymsg 'floating disable' >/dev/null
tiled=$(geometry)
fold
[[ ${tiled%%x*} -gt ${wide%%x*} && $(geometry) == "$tiled" ]] || { echo 'Unexpected tiled geometry.' >&2; exit 1; }
wtype -s 150 -M ctrl -k q -m ctrl -s 80
wait "$app"
unset app
echo "Verified four folds at $wide and a stable $tiled tile."
