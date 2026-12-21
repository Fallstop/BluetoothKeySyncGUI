#!/usr/bin/env bash
# Exercise the release's public commands, then the interactive client in
# a real terminal with a temporary, offline worker from the test executable.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
release=${BKS_RELEASE_BIN:-${CARGO_TARGET_DIR:-target}/release/bluetooth-key-sync}
[[ -x $release ]] || { echo "Run cargo build --release --locked first." >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
unset DISPLAY WAYLAND_DISPLAY
"$release" --help | grep -F -- '--set-linux' >/dev/null
"$release" settings --json >"$work/fields"
if "$release" apply --json --add-linux Headphones >"$work/result" 2>"$work/error"; then
    echo "Apply unexpectedly succeeded without confirmation." >&2
    exit 1
fi
python3 - "$work" <<'PY'
from pathlib import Path
import sys, json
work = Path(sys.argv[1])
fields = json.loads((work / 'fields').read_text())['settings']
assert len(set(f['key'] for f in fields)) == len(fields) == 43
assert {'address', 'address-type', 'link-key', 'ltk', 'irk'} <= {f['key'] for f in fields}
assert all(f['input'] and f['description'] for f in fields)
assert '--yes' in json.loads((work / 'error').read_text())['error']
assert not (work / 'result').read_bytes()
PY
companion=${BKS_WINDOWS_EXE:-${CARGO_TARGET_DIR:-target}/windows/BluetoothKeySync.exe}
if [[ -f $companion ]]; then
    "$release" review --save-windows "$work/Setup.exe" --json >"$work/review"
    [[ ! -e $work/Setup.exe ]]
    "$release" apply --save-windows "$work/Setup.exe" --json --yes >"$work/receipt"
    cmp "$companion" "$work/Setup.exe"
    if "$release" apply --save-windows "$work/Setup.exe" --yes >"$work/conflict" 2>&1; then
        echo "Export overwrote an existing file." >&2
        exit 1
    fi
    cmp "$companion" "$work/Setup.exe"
    python3 - "$work" <<'PY'
from pathlib import Path
import sys, json
work = Path(sys.argv[1])
preview = json.loads((work / 'review').read_text())
outcome = json.loads((work / 'receipt').read_text())
assert preview['changes'] == outcome['changes']
assert outcome['applied']['exported'] and not outcome['applied']['errors']
PY
fi
binary=$(test_program)
[[ -x $binary ]]
run_terminal() (
    cd "$work"
    # Pass the executable as data. script -c accepts shell source.
    # shellcheck disable=SC2016
    env BKS_TEST_BIN="$binary" RUST_MIN_STACK=16777216 \
        DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/no-system" DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-session" \
        timeout 30 script -qe -c '"$BKS_TEST_BIN" --exact cli::tests::interactive_session --ignored --test-threads=1 --nocapture' /dev/null >terminal || { cat terminal; exit 1; }
)
run_terminal <<'COMMANDS'
show "MX Master 3S"
show @1
show @0
set linux @1 alias=Numbered
queue
clear
add windows "Bose SoundLink"
add linux "Surface Mouse"
sync linux "Keychron K2"
set linux WH-1000XM5 "alias=Studio headphones"
queue
drop 1
set linux WH-1000XM5 wake=maybe
review
apply

queue
apply
apply
show "Studio headphones"
undo
undo --apply
apply
quit
COMMANDS
for expected in 'Unknown device number' '→ Numbered' 'Review  ·  4 changes' 'Choose on or off' 'Review  ·  3 changes' 'Cancelled. No changes applied.' \
    'Saved and verified.' 'Restore backup  ·  3 changes' 'Restored and verified.' '1 passed'; do
    grep -Fq "$expected" "$work/terminal" || { cat "$work/terminal"; exit 1; }
done
# Export both OS records and one filtered row, then restore the edits in
# a fresh queue. Each undo must leave the original stores byte for byte.
run_terminal <<'COMMANDS'
set linux "MX Master 3S" "alias=Desk mouse"
set windows WH-1000XM5 "friendly-name=Studio audio"
export-config before.json
apply
apply
export-config "Both systems.json"
export-config Mouse.json --device "Desk mouse" --os linux
undo --apply
apply
import-config "Both systems.json"
review
apply
apply
undo --apply
apply
quit
COMMANDS
for expected in '6 Windows · 6 Linux' '0 Windows · 1 Linux' 'Review  ·  2 changes' '→ Desk mouse' '→ Studio audio' '1 passed'; do
    grep -Fq "$expected" "$work/terminal" || { cat "$work/terminal"; exit 1; }
done
[[ $(grep -Fc 'Restored and verified.' "$work/terminal") == 2 ]]
python3 - "$work" <<'PY'
from pathlib import Path
import sys, json
work = Path(sys.argv[1])
before = json.loads((work / 'before.json').read_text())
both = json.loads((work / 'Both systems.json').read_text())
mouse = json.loads((work / 'Mouse.json').read_text())
assert not mouse['windows'] and len(mouse['linux']) == 1
assert mouse['linux'][0] in both['linux']
assert mouse['linux'][0]['settings']['alias'] == 'Desk mouse'
assert any(r['settings'].get('friendly-name') == 'Studio audio' for r in both['windows'])
assert 'Desk mouse' not in str(before) and 'Studio audio' not in str(before)
PY
echo "Verified saved settings, filtered export and reviewed import on both systems."
# Keys print as fingerprints until asked for. A file with keys restores an
# edited key and offers to rebuild a removed pairing.
run_terminal <<'COMMANDS'
show WH-1000XM5
export-config Keys.json --keys
set linux WH-1000XM5 ltk=0123456789ABCDEF0123456789ABCDEF
reset linux WH-1000XM5 irk
remove linux "Bose SoundLink"
review
apply
apply
show WH-1000XM5 --keys
import-config Keys.json
review
clear
undo --apply
apply
quit
COMMANDS
for expected in 'ltk                   6666…6666' 'contains pairing keys' 'ltk   6666…6666 → 0123…CDEF' 'irk   2A2A…2A2A → Not saved' \
    'ltk                   0123456789ABCDEF0123456789ABCDEF' 'create   linux    Bose SoundLink' 'ltk   0123…CDEF → 6666…6666' \
    'Restored and verified.' '1 passed'; do
    grep -Fq "$expected" "$work/terminal" || { cat "$work/terminal"; exit 1; }
done
if grep -Fq 6666666666666666 "$work/terminal"; then
    echo "A pairing key was printed without --keys." >&2
    exit 1
fi
python3 - "$work" <<'PY'
from pathlib import Path
import sys, json
path = Path(sys.argv[1]) / 'Keys.json'
saved = json.loads(path.read_text())
assert saved['version'] == 2 and path.stat().st_mode & 0o077 == 0
headphones = next(r for r in saved['linux'] if r['name'] == 'WH-1000XM5')
assert headphones['keys']['ltk'] == '66' * 16 and headphones['keys']['irk'] == '2A' * 16
assert 'ltk' not in headphones['settings']
assert all(r['keys'] for r in saved['windows'] + saved['linux'])
PY
echo "Verified masked keys, key edits, export with keys and import that rebuilds a pairing."
if [[ -f $companion ]]; then
    # Creating and editing a device counts as one restoration. Exported files
    # stay in place. The test process checks the entire report after undo.
    run_terminal <<'COMMANDS'
refresh
sync linux @1
sync windows @2
set windows @3 "name=Studio output"
set linux @3 bearer=last-used
set linux @3 last-bearer=le
remove windows @4
remove linux @4
add windows @7
set windows @7 "name=Desk speaker"
add linux @6
set linux @6 "alias=Travel mouse"
match @5 @8
save "Windows pairing.exe"
review
apply
apply
list
show @6
show @7
undo --apply
apply
list
quit
COMMANDS
    for expected in 'Review  ·  13 changes' 'Windows app saved.' 'Linux   Travel mouse' 'Windows   Desk speaker' \
        'Restore backup  ·  10 changes' 'Restored and verified.' '1 passed'; do
        grep -Fq "$expected" "$work/terminal" || { cat "$work/terminal"; exit 1; }
    done
    cmp "$companion" "$work/Windows pairing.exe"
    echo "Verified 13 changes on both systems, restored records and retained file export."
fi
echo "Verified CLI help, JSON, interactive queue, validation, cancellation, apply and undo."
