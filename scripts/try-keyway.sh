#!/usr/bin/env bash
# Open the test-only GPUI fixture on the current desktop. No privileged worker.
set -euo pipefail
unset BKS_SAMPLE_CONFIG
if (( $# )); then
    [[ $# == 1 && ${1,,} == *.json && -f $1 ]] || { echo "Usage: $0 [FILE.json]" >&2; exit 1; }
    if [[ $1 == /* ]]; then export BKS_SAMPLE_CONFIG=$1; else export BKS_SAMPLE_CONFIG=$PWD/$1; fi
fi
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
(( EUID != 0 )) || { echo 'Run this as your normal desktop user.' >&2; exit 1; }
[[ -n ${WAYLAND_DISPLAY:-}${DISPLAY:-} ]] || { echo 'Open a Linux desktop first.' >&2; exit 1; }

bin=$(test_program)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work" BKS_UI_TEST_DIR="$work" BKS_INTERACTIVE_SAMPLE=1
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/no-system" RUST_MIN_STACK=16777216
echo 'Keyway is using sample devices. Changes disappear on close. Exported JSON files are kept.'
"$bin" --ignored --exact ui::flow::desktop::rendered_window --test-threads=1 --nocapture
