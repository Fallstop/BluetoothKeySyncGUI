#!/usr/bin/env bash
# Optional end-to-end test on Debian 12 x86-64. All Bluetooth commands run
# inside diskless virtual machines with no network or hardware passthrough.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
kernel=$(realpath "${1:?Pass a directory containing an unpacked Debian kernel and modules}")
images=("$kernel"/boot/vmlinuz-*)
[[ ${#images[@]} == 1 && -r ${images[0]} ]] || { echo "Expected one kernel image." >&2; exit 1; }
version=${images[0]##*/vmlinuz-}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
daemon=$(realpath "${BKS_BLUETOOTHD:-/usr/libexec/bluetooth/bluetoothd}")
emulator=$(realpath "${BKS_BTVIRT:-/usr/bin/btvirt}")
cargo test --locked --lib --no-default-features --no-run --message-format=json > "$work/build.json"
test_bin=$(python3 - "$work/build.json" <<'PY'
import json, sys
with open(sys.argv[1]) as log:
    entries = (json.loads(line) for line in log)
    print(next(item['executable'] for item in entries if item.get('executable')
               and item['target']['kind'] == ['lib'] and item['profile']['test']))
PY
)
mkdir "$work/root"
cd "$work/root"
mkdir -p bin drivers sys dev proc run tmp var/lib etc fixture
cp "${BKS_BUSYBOX:-/bin/busybox}" bin/busybox
copy_bin() {
    cp -L "$1" "bin/$2"
    ldd "$1" | awk '{for(i=1;i<=NF;i++) if($i ~ /^\//) print $i}' | xargs -r cp --parents -L -t .
}
for cmd in dbus-daemon dbus-send btmgmt bluetoothctl l2test; do
    copy_bin "$(command -v "$cmd")" "$cmd"
done
copy_bin "$daemon" bluetoothd
copy_bin "$emulator" btvirt
copy_bin "$test_bin" round-trip
strip bin/round-trip
# Resolve the guest kernel's names without loading any modules on the host.
# Recent kernels list these built-ins without the old _generic suffix.
probe=(modprobe --show-depends -d "$kernel" -S "$version")
drivers=()
for name in aes sha256 sha512 sha3; do
    if "${probe[@]}" "${name}_generic" >/dev/null 2>&1; then name=${name}_generic; fi
    drivers+=("$name")
done
"${probe[@]}" -a algif_hash algif_skcipher cmac ecb cbc "${drivers[@]}" hmac ctr jitterentropy_rng drbg \
    rfcomm bnep uinput hci_vhci | awk '$1 == "insmod" && !seen[$2]++ {print $2}' > "$work/modules"
i=0
while read -r ko; do
    i=$((i+1))
    module="drivers/$(printf '%03d' "$i").ko"
    case $ko in
        *.ko.zst) zstd -qdc "$ko" >"$module" ;;
        *.ko.xz) xz -dc "$ko" >"$module" ;;
        *.ko.gz) gzip -dc "$ko" >"$module" ;;
        *) cp "$ko" "$module" ;;
    esac
done < "$work/modules"
echo 'root:x:0:0:root:/:/bin/sh' >etc/passwd
echo 'root:x:0:' >etc/group
dbus-uuidgen >etc/machine-id
cat >etc/dbus-bks.conf <<'CONF'
<busconfig>
  <type>system</type>
  <listen>unix:path=/run/dbus/system_bus_socket</listen>
  <policy context="default">
    <allow user="root"/>
    <allow own="*"/>
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
  </policy>
</busconfig>
CONF

cat >init <<'GUEST'
#!/bin/busybox sh
[ "$$" = 1 ] || exit 1
set -eu
export PATH=/bin
/bin/busybox --install -s /bin
mount -t devtmpfs devtmpfs /dev
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t tmpfs tmpfs /run
mkdir /run/dbus
exec </dev/console >/dev/console 2>&1
trap 'poweroff -f' EXIT
for k in /drivers/*.ko; do insmod "$k"; done
dbus-daemon --config-file=/etc/dbus-bks.conf --fork
if grep -q 'bks.le' /proc/cmdline; then
    flag=-L scan=le type=le_public psm=131
else
    flag=-B scan=on type=bredr psm=4101
fi
local_addr=00:AA:01:00:00:00
peer_addr=00:AA:01:01:00:01

start_radios() {
    btvirt "$flag" -l2 >/tmp/virt.log 2>&1 &
    radio=$!
    sleep 2
    btmgmt -i 0 info | grep -q "addr $local_addr "
    btmgmt -i 1 info | grep -q "addr $peer_addr "
    bluetoothd -n >/tmp/daemon.log 2>&1 &
    daemon_pid=$!
    sleep 2
    for hci in 1 0; do
        btmgmt -i "$hci" power on
        btmgmt -i "$hci" connectable on
        btmgmt -i "$hci" bondable "$1"
        if [ "$1" = on ]; then btmgmt -i "$hci" discov on; fi
        if [ "$hci" = 1 ] && [ "$flag" = -L ]; then btmgmt -i 1 advertising on; fi
    done
}
start_radios on
# Pair once through the standard BlueZ agent on the private guest bus.
{
    echo "select $peer_addr"
    echo "pairable on"
    echo "discoverable on"
    echo "select $local_addr"
    sleep 1
    echo "default-agent"
    echo "scan $scan"
    sleep 5
    echo "scan off"
    sleep 1
    echo "pair $peer_addr"
    if [ "$flag" = -L ]; then sleep 2; echo yes; fi
    sleep 6
    echo "info $peer_addr"
    sleep 1
    echo quit
} | bluetoothctl -a NoInputNoOutput >/tmp/pair.log 2>&1
grep -aq 'Bonded: yes' /tmp/pair.log || { echo 'Guest pairing failed'; exit 1; }
# End the test advertiser before the daemon clears its temporary address.
if [ "$flag" = -L ]; then btmgmt -i 1 advertising off; fi
kill -TERM "$daemon_pid"
wait "$daemon_pid" || :
kill -TERM "$radio"
wait "$radio" || :
sleep 1
btmgmt info | grep 'Index list with 0 items'

# Clear all kernel controller state. Only the saved files survive the cycle.
mkdir -m 700 /fixture/bluetooth
mv "/var/lib/bluetooth/$local_addr" /fixture/bluetooth/
round-trip virtual_radio_round_trip --ignored --nocapture
mv "/fixture/bluetooth/$local_addr" /var/lib/bluetooth/
start_radios off
sleep 1
for id in 0 1; do
    remote=$peer_addr
    [ "$id" = 0 ] || remote=$local_addr
    dbus-send --system --print-reply --dest=org.bluez "/org/bluez/hci${id}/dev_$(echo "$remote" | tr : _)" \
        org.freedesktop.DBus.Properties.Get string:org.bluez.Device1 string:Bonded | grep 'boolean true'
done
# Require an encrypted channel and three received frames with no agent or new pairing.
l2test -r -i hci1 -V "$type" -P "$psm" -E >/tmp/server.log 2>&1 &
sleep 1
timeout 12 l2test -s -i hci0 -V "$type" -P "$psm" -E -N 3 -g 300 "$peer_addr" >/tmp/client.log 2>&1
sleep 1
grep -q 'Connected to' /tmp/client.log
[ "$(grep -c 'bytes in' /tmp/server.log)" = 3 ]
echo "Verified $type reconnect"
GUEST
chmod +x init
find . | cpio -o -H newc --quiet --owner=0:0 | gzip -1 >"$work/guest.gz"
for transport in bredr le; do
    log=$work/$transport.log
    timeout 120 qemu-system-x86_64 -accel tcg -m 384M -smp 2 -cpu max -no-reboot -nic none \
        -display none -monitor none -serial stdio -kernel "${images[0]}" -initrd "$work/guest.gz" \
        -append "console=ttyS0 quiet panic=-1 bks.radio-test bks.$transport" | tee "$log"
    grep -q 'Verified .* reconnect' "$log"
done
