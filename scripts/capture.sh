#!/usr/bin/env bash
# Reproduce the README media from a real GPUI window on a private X display.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
for command in Xvfb xvfb-run xauth xdotool xsetroot ffmpeg import convert timeout tesseract; do
    command -v "$command" >/dev/null || { echo "Missing $command" >&2; exit 1; }
done
if [[ -n ${BKS_CAPTURE_WM:-} ]]; then
    for command in "$BKS_CAPTURE_WM" xprop hsetroot; do
        command -v "$command" >/dev/null || { echo "Missing $command" >&2; exit 1; }
    done
fi

work=$(mktemp -d)
trap 'if [[ -n ${BKS_CAPTURE_DEBUG:-} ]]; then echo "Capture directory $work"; else rm -rf -- "$work"; fi' EXIT
unset BKS_REDUCED_MOTION
export XCURSOR_SIZE=22 XCURSOR_THEME=Adwaita
run_test_display "$work" <<'X11'
source scripts/ui-test.sh
bin=$1
work=$2
xsetroot -cursor_name left_ptr
xdotool mousemove 1200 920
# A compositor is optional. For the floating-window recordings, launch a
# fresh WM on *this* Xvfb display and capture the desktop through the hinges.
margin=0
if [[ -n ${BKS_CAPTURE_WM:-} ]]; then
    "$BKS_CAPTURE_WM" --compositor=on --sm-client-disable &
    manager=$!
    for _ in {1..60}; do
        if xprop -root _NET_SUPPORTED | grep -q _GTK_FRAME_EXTENTS; then break; fi
        sleep 0.1
    done
    kill -0 "$manager"
    hsetroot -solid '#bcc5ed'
    margin=42
fi
start_test_window "$bin"
if (( margin )); then
    xdotool windowmove "$window" 140 112 sleep 0.5
fi
read -r left top width height < <(xdotool getwindowgeometry --shell "$window" |
    awk -F= '{v[$1]=$2} END {print v["X"],v["Y"],v["WIDTH"],v["HEIGHT"]}')
[[ $width == 1000 && $height == 736 ]] || { echo 'Expected the default 1000 × 736 window.' >&2; exit 1; }

region="$((width+2*margin))x$((height+2*margin))"
origin="$((left-margin)),$((top-margin))"
shot() {
    local geometry=$region
    if [[ $1 == compact ]]; then
        geometry="$((694+2*margin))x$((height+2*margin))"
    fi
    timeout -k 1 3 import -window root -crop "$geometry+${origin%,*}+${origin#*,}" +repage -strip "$work/$1.png"
}

# Move the actual X pointer with a smooth acceleration curve.
x=695 y=119
move() {
    local tx=$1 ty=$2 n=${3:-24} i t d
    local -a steps=()
    d=$((n*n*n))
    for ((i=1; i<=n; i++)); do
        t=$((i*i*(3*n-2*i)))
        steps+=(mousemove "$((left+x+(tx-x)*t/d))" "$((top+y+(ty-y)*t/d))" sleep 0.016)
    done
    xdotool "${steps[@]}"
    x=$tx y=$ty
}

press() {
    local tx ty
    if [[ $1 =~ ^[0-9]+$ ]]; then
        move "$@"
    else
        read -r tx ty < <(position "$1")
        move "$tx" "$ty" "${2:-24}"
    fi
    xdotool sleep 0.12 mousedown 1 sleep 0.09 mouseup 1 sleep 0.22
}

record() {
    mkfifo "$work/$1.control"
    exec 3<>"$work/$1.control"
    ffmpeg -hide_banner -loglevel error -f x11grab -framerate 30 \
        -draw_mouse 1 -video_size "$region" -i "${DISPLAY}+$origin" \
        -an -c:v libx264 -threads 4 -preset veryfast -pix_fmt yuv420p -crf 15 -movflags +faststart "$work/$1.mp4" <&3 &
    recording=$!
}

stop_recording() {
    printf q >&3
    wait "$recording"
    exec 3>&-
}

sleep 0.8
xdotool mousemove "$((left+x))" "$((top+y))"
shot drives
record bitlocker
sleep 0.9
press locked-drive
move 674 411
sleep 0.9
shot bitlocker
press primary
move 682 224
sleep 1.1
shot unlock
# Only the test executable handles this synthetic, masked value.
xdotool type --delay 43 "$(printf '123456%.0s' {1..8})"
sleep 0.85
press primary
move 697 113
sleep 1.25
stop_recording

shot empty-queue
record walkthrough
sleep 0.85
kill -0 "$recording"
press select-all
move 669 112 14
sleep 0.72
shot devices
# Turn the switch between the keycaps, then drag the mouse back to Linux.
press direction 30
move 470 265
sleep 0.55
move 685 113 14
shot reverse
move 466 266
xdotool mousedown 1 sleep 0.22
move 148 238 47
sleep 0.33
shot drag
xdotool mouseup 1 sleep 0.28
move 677 112
sleep 0.68
shot keyway
# Fold the actual window, leaving the three-device queue intact.
press hinge
move 317 107 14
sleep 0.75
press folded-hinge
move 668 111 22
sleep 0.65
press match
move 661 403
sleep 1.4
shot match
press primary
move 685 115
sleep 0.85
shot mixed
press primary
move 655 468
sleep 1.5
shot review
press primary
move 639 495
sleep 1.35
shot done
press back
move 629 474
sleep 1.3
shot undo
press primary
move 619 493
sleep 1.25
press primary
sleep 0.6

# Queue a Linux addition in the list, then review it with a Windows addition.
move 851 520
sleep 0.7
shot add-linux
press add-linux 5
move 692 117
sleep 1.05
shot queued-linux
press add-windows
move 692 117
sleep 1.1
shot add-windows
press primary
move 648 416
sleep 1.25
shot added-windows
press primary
move 601 504
sleep 1.35
shot added
press primary
press mouse-detail
move 687 431
sleep 0.95
shot remove
press remove-windows
move 696 439
sleep 0.8
shot remove-queued
press primary
move 675 114
sleep 0.7
press primary
move 586 411
sleep 1.1
shot remove-review
press primary
move 584 499
sleep 1.2
shot removed
press back
move 649 490
sleep 1
press primary
move 638 506
sleep 1.35
shot restored
stop_recording

# Reopen the isolated fixture so the mouse is missing on Linux again.
press primary
press back
sleep 0.7
press windows-drive
press primary
move 687 115
sleep 0.9

# A new pairing and an existing one can both be configured before Apply.
record settings
sleep 0.85
press add-linux
sleep 0.7
press new-linux
move 671 439
sleep 1.05
shot new-device
press settings-linux
sleep 0.65
press new-name
xdotool type --delay 81 "Travel mouse"
move 618 118
sleep 0.8
shot new-settings
press primary
sleep 0.7
press audio-detail
move 664 441
sleep 0.85
shot device-detail
# Show a direct return to the device without losing the existing queue.
press settings-win
sleep 0.65
move 590 55
sleep 0.18
shot breadcrumbs
press crumb-device 4
move 685 441
sleep 0.75
press settings-linux
sleep 0.7
press name
xdotool type --delay 74 "Studio headphones"
sleep 0.45
press wake
sleep 0.5
press prefer-classic
move 619 468
sleep 1.1
shot settings
press windows-tab
sleep 0.62
press name
xdotool key ctrl+a
xdotool type --delay 83 "Desk audio"
move 627 239
sleep 0.8
shot settings-windows
press primary
move 661 109
sleep 1.1
shot settings-queued
press primary
move 662 328
sleep 1.15
move 675 521
sleep 0.88
shot settings-review
press primary
move 599 498
sleep 1.15
shot settings-saved
press back
move 671 488
sleep 1
shot settings-undo
press primary
move 596 493
sleep 1.3
stop_recording

# Show the timing controls without committing this extra draft.
press primary
press audio-detail
press settings-linux
move 623 457
xdotool key Page_Down sleep 0.4
press 489 500
press 406 549
xdotool key Page_Down sleep 0.4
move 602 114
sleep 0.75
shot settings-timing
press crumb-devices
press discard-draft
sleep 0.4
# Use the actual picker surface and JSON reader with the private test path.
# Neither a file chooser nor the desktop's Bluetooth radio is involved.
move 682 117
record configuration
sleep 0.7
press 871 120
move 598 170
sleep 0.75
shot export-config
press upper-key
move 582 168
sleep 0.8
press upper-key
move 598 168
sleep 0.65
press config-mouse
sleep 0.4
press config-mouse
sleep 0.55
press primary
move 667 119
sleep 0.75
edit_sample_settings "$work/stores/Devices.keyway.json"
xdotool key ctrl+i sleep 0.7
move 652 366
sleep 0.7
shot import-config
press primary
move 637 405
sleep 1.2
shot config-review
stop_recording
press back
press clear
press back
xdotool key ctrl+i sleep 0.75
move 659 120
sleep 0.55
shot open-config
xdotool key Escape sleep 0.4
press windows-drive
press primary
sleep 0.6
press audio-detail
press settings-linux
press address
xdotool key ctrl+a type --delay 30 "D2:B0:34:17:00:38"
press upper-key
press copy-address
move 572 371
sleep 0.7
shot address-edit
press crumb-devices
press discard-draft
sleep 0.4
press new-linux
press pair-manually
press primary
sleep 0.4
press nearby
press pin-toggle
move 641 407
sleep 0.65
shot manual-pin
press primary
press primary
sleep 0.55
press primary
move 631 541
sleep 0.55
xdotool type --delay 120 "072615"
sleep 0.65
shot pin-linux
xdotool key Return sleep 0.8
press primary
sleep 0.45
press select-all
press mouse-win
move 674 113
sleep 0.5
xdotool key F1 sleep 0.4
shot guide
press dark
xdotool key Escape sleep 0.35
move 663 109
sleep 0.55
shot dark
press hinge
move 270 113 18
sleep 0.75
shot compact
xdotool key ctrl+q
wait "$app"
trap - EXIT
if (( margin )); then kill "$manager" 2>/dev/null || true; fi
X11

ffmpeg -hide_banner -loglevel error -t 12 -i "$work/walkthrough.mp4" -filter_complex_threads 3 -filter_complex \
    'fps=15,scale=720:-2:flags=lanczos,split[a][b];[a]palettegen=max_colors=192[p];[b][p]paletteuse=dither=none:diff_mode=rectangle' \
    -loop 0 "$work/walkthrough.gif"
# Never replace the published walkthrough with a missed input or stale screen.
verify_screen() {
    local zoom mode crop=668x669+319+32
    if [[ -n ${BKS_CAPTURE_WM:-} ]]; then crop=668x669+361+74; fi
    if [[ $1 == compact ]]; then crop=780x820+0+0; fi
    for mode in 6 11; do
        for zoom in 185 100 225 145; do
            if screen_contains "$work/$1.png" "$2" "$crop" "$zoom" "$mode"; then return; fi
        done
    done
    echo "Unexpected screen in $1.png" >&2
    OMP_THREAD_LIMIT=1 tesseract "$work/$1.png" stdout --psm 6 >&2 || true
    exit 1
}
verify_screen drives "Choose Windows drive"
verify_screen keyway "3 devices queued"
verify_screen guide "Help & appearance"
verify_screen dark "3 devices queued"
verify_screen compact "3 devices queued"
verify_screen bitlocker "Unlock & compare"
verify_screen unlock "Unlock BitLocker"
verify_screen devices "Review"
verify_screen mixed "New address"
verify_screen review "both systems"
verify_screen "done" "4 devices syn"
verify_screen add-linux "Add to Linux"
verify_screen queued-linux "1 change queued"
verify_screen add-windows "2 changes queued"
verify_screen added-windows "Apply 2 changes on both systems"
verify_screen added "2 changes saved"
verify_screen remove "MX Master"
verify_screen remove-review "Remove this pairing from Windows"
verify_screen removed "Removed from Windows"
verify_screen restored "Pairings restored"
verify_screen empty-queue "Select all"
verify_screen new-device "Queued for Linux"
verify_screen new-settings "New pairing"
verify_screen breadcrumbs "Device address"
verify_screen device-detail "Adapter"
verify_screen settings "Studio headphones"
verify_screen settings-windows "Low Energy name"
verify_screen settings-queued "6 changes queued"
verify_screen settings-review "Apply 6 changes on both systems"
verify_screen settings-review "Desk audio"
verify_screen settings-review "Travel mouse"
verify_screen settings-saved "6 changes saved"
verify_screen settings-undo "Undo 5 changes on both systems"
verify_screen settings-timing "Supervision timeout"
verify_screen settings-timing "Queue 4 edits"
verify_screen open-config "Choose Windows drive"
verify_screen open-config "Import Devices"
verify_screen export-config "12 records"
verify_screen import-config "Import settings"
verify_screen config-review "Desk mouse"
verify_screen config-review "Studio audio"
verify_screen address-edit "Queue 2 edits"
verify_screen manual-pin "Enter PIN in Keyway"
verify_screen pin-linux "Enter passkey"
install -Dm644 -t "${BKS_MEDIA_DIR:-docs/media}" "$work"/*.png "$work"/walkthrough.{mp4,gif} "$work"/bitlocker.mp4 "$work"/settings.mp4 "$work"/configuration.mp4
