#!/usr/bin/env bash
# Reproduce the README media from a real GPUI window on a private X display.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
for command in Xvfb xvfb-run xauth xdotool xsetroot ffmpeg import convert timeout tesseract; do
    command -v "$command" >/dev/null || { echo "Missing $command" >&2; exit 1; }
done

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
unset BKS_REDUCED_MOTION
export XCURSOR_SIZE=22 XCURSOR_THEME=Adwaita
run_test_display "$work" <<'X11'
source scripts/ui-test.sh
bin=$1
work=$2
xsetroot -cursor_name left_ptr
xdotool mousemove 1200 920
start_test_window "$bin"
read -r left top width height < <(xdotool getwindowgeometry --shell "$window" |
    awk -F= '{v[$1]=$2} END {print v["X"],v["Y"],v["WIDTH"],v["HEIGHT"]}')
[[ $width == 760 && $height == 732 ]] || { echo 'Expected the default 760 × 732 window.' >&2; exit 1; }

shot() {
    timeout -k 1 3 import -window "$window" -strip "$work/$1.png"
}

# Move the actual X pointer with a smooth acceleration curve.
x=470 y=232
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
    move "$@"
    xdotool sleep 0.13 mousedown 1 sleep 0.085 mouseup 1 sleep 0.2
}

record() {
    mkfifo "$work/$1.control"
    exec 3<>"$work/$1.control"
    ffmpeg -hide_banner -loglevel error -f x11grab -framerate 30 \
        -draw_mouse 1 -video_size "${width}x${height}" -i "${DISPLAY}+${left},${top}" \
        -an -c:v libx264 -threads 4 -preset veryfast -pix_fmt yuv420p -crf 15 -movflags +faststart "$work/$1.mp4" <&3 &
    recording=$!
}

stop_recording() {
    printf q >&3
    wait "$recording"
    exec 3>&-
}

sleep 1.4
xdotool mousemove "$((left+x))" "$((top+y))"
record bitlocker
sleep 1.4
press 185 450
move 491 528
sleep 1.6
shot bitlocker
press 616 692
move 486 309
sleep 1.6
shot unlock
# Only the test executable handles this synthetic, masked value.
xdotool type --delay 48 "$(printf '123456%.0s' {1..8})"
sleep 1.3
press 616 692
move 470 232
sleep 2
stop_recording

shot empty-queue
record walkthrough
# Start with uninterrupted motion, then change every route and one row.
sleep 2.3
kill -0 "$recording"
press 670 260
move 473 236
sleep 1.2
shot devices
press 380 124
sleep 1.15
move 470 232
sleep 0.95
shot reverse
press 604 362
move 463 392
sleep 1.05
press 614 466
move 528 387
sleep 2.1
shot match
press 605 692
move 482 245 33
sleep 1.35
shot mixed
press 628 692 33
move 490 485
sleep 2.1
shot review
press 635 692
move 483 498
sleep 2.25
shot done
press 92 692 30
move 424 510
sleep 1.25
shot undo
press 635 692
move 476 473
sleep 1.85
press 653 692
sleep 0.6

# Queue a Linux addition in the list, then review it with a Windows addition.
move 618 572 34
sleep 1.7
shot add-linux
press 618 572 4
move 450 253
sleep 2.1
shot queued-linux
press 607 624 36
move 477 389
sleep 2.35
shot add-windows
press 618 692
move 472 469
sleep 2.2
shot added-windows
press 638 692
move 496 496
sleep 2.25
shot added
press 660 692
press 711 364 32
move 488 438
sleep 1.6
shot remove
press 324 257
move 485 427
sleep 1.2
shot remove-queued
press 638 692
move 514 396
sleep 1.3
press 625 692
move 485 386
sleep 1.8
shot remove-review
press 638 692
move 469 489
sleep 2.15
shot removed
press 95 692 32
move 474 484
sleep 1.3
press 635 692
move 474 475
sleep 2.25
shot restored
stop_recording

# Reopen the isolated fixture so the mouse is missing on Linux again.
press 656 692
press 86 692
sleep 0.7
press 184 360
press 612 692
move 482 243
sleep 1.5

# A new pairing and an existing one can both be configured before Apply.
record settings
sleep 1
press 623 571
sleep 1.3
press 708 572
move 474 431
sleep 1.5
shot new-device
press 558 379
sleep 0.9
press 520 184
xdotool type --delay 94 "Travel mouse"
move 404 350
sleep 1.25
shot new-settings
press 620 692
sleep 1.2
press 708 416
move 456 424
sleep 1.25
shot device-detail
press 545 380
sleep 0.9
press 520 184
xdotool type --delay 91 "Studio headphones"
sleep 0.55
press 662 442
sleep 0.65
press 235 550
move 401 463
sleep 1.35
shot settings
press 570 107
sleep 0.8
press 523 183
xdotool key ctrl+a
xdotool type --delay 95 "Desk audio"
move 402 234
sleep 1.25
shot settings-windows
press 620 692
move 458 234
sleep 1.5
shot settings-queued
press 630 692
move 426 314
sleep 1.7
move 457 557
sleep 1.6
shot settings-review
press 633 691
move 461 475
sleep 1.9
shot settings-saved
press 97 693
move 509 455
sleep 1.65
shot settings-undo
press 628 692
move 462 476
sleep 2.2
stop_recording

# Show the timing shortcut without committing the extra draft.
press 652 692
press 709 416
press 549 380
move 399 509
xdotool key Page_Down
sleep 0.5
press 210 516
xdotool key Page_Down sleep 0.4 key Page_Down
sleep 0.55
press 94 253
# The unit labels increase the height of each field once values are set.
xdotool key Page_Up sleep 0.3 key --repeat 4 --delay 110 Down
move 410 335
sleep 1.2
shot settings-timing
xdotool key ctrl+q
wait "$app"
trap - EXIT
X11

ffmpeg -hide_banner -loglevel error -i "$work/walkthrough.mp4" -filter_complex_threads 3 -filter_complex \
    'fps=12,scale=570:-2:flags=lanczos,split[a][b];[a]palettegen=max_colors=96[p];[b][p]paletteuse=dither=none:diff_mode=rectangle' \
    -loop 0 "$work/walkthrough.gif"
# Never replace the published walkthrough with a missed input or stale screen.
verify_screen() {
    local zoom
    for zoom in 100 200 150 240 300; do
        if convert "$work/$1.png" -negate -resize "$zoom%" png:- |
            OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 6 2>/dev/null |
            tr -d ' ' | grep -Fi -- "${2// /}" >/dev/null; then
            return
        fi
    done
    echo "Unexpected screen in $1.png" >&2
    OMP_THREAD_LIMIT=1 tesseract "$work/$1.png" stdout --psm 6 >&2 || true
    exit 1
}
verify_screen bitlocker "Unlock & compare"
verify_screen unlock "Unlock BitLocker"
verify_screen devices "Review changes"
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
verify_screen empty-queue "Select devices to syn"
verify_screen new-device "Queued for Linux"
verify_screen new-settings "New pairing"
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
install -Dm644 -t "${BKS_MEDIA_DIR:-docs/media}" "$work"/*.png "$work"/walkthrough.{mp4,gif} "$work"/bitlocker.mp4 "$work"/settings.mp4
