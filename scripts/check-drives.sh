#!/usr/bin/env bash
# Debian 12 x86-64. Only the isolated QEMU guest sees or mounts the test disks.
# APT downloads the guest userland and kernel into a temporary directory.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
[[ $(uname -m) == x86_64 && $(cat /etc/debian_version) == 12* ]] || {
    echo 'Use a Debian 12 x86-64 build environment.' >&2
    exit 1
}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work"/{archives/partial,root/fixture}
cargo test --locked --no-default-features --lib --message-format=json --no-run >"$work/build.json"
binary=$(python3 - "$work/build.json" <<'PY'
import json, sys
with open(sys.argv[1]) as log:
    print(next(item["executable"] for item in map(json.loads, log)
               if item.get("executable") and item["target"]["kind"] == ["lib"]))
PY
)
cp "$binary" "$work/root/fixture/check"
strip "$work/root/fixture/check"
BKS_FIXTURE_DIR="$work/root/fixture/windows" "$binary" write_interop_fixtures --ignored
cd "$work"

# Use only the published cryptsetup compatibility example and its two test
# inputs. Verify the Debian source archive before reading the fixture as data.
curl --fail --silent --show-error --location --retry 3 -o cryptsetup.tar.gz \
    https://deb.debian.org/debian/pool/main/c/cryptsetup/cryptsetup_2.6.1.orig.tar.gz
echo "b8adeb071bb396a1a8515f1d54b4cc8901a536d0da3f5970971beb2ec8427c17  cryptsetup.tar.gz" |
    sha256sum --check -
tar -xOzf cryptsetup.tar.gz cryptsetup-2.6.1/tests/bitlk-images.tar.xz >bitlk-tests.tar.xz
tar -xOJf bitlk-tests.tar.xz bitlk-images/bitlk-aes-xts-128.img >bitlk-aes-xts-128.img
tar -xOJf bitlk-tests.tar.xz bitlk-images/images.conf >images.conf
python3 - <<'PY'
import configparser, re, shlex
from pathlib import Path
config = configparser.ConfigParser(interpolation=None, strict=False)
config.read("images.conf")
example = config["bitlk-aes-xts-128"]
password, recovery = (shlex.split(example[name])[0] for name in ("PW", "RP"))
assert re.fullmatch(r"(?:[0-9]{6}-){7}[0-9]{6}", recovery)
Path("root/fixture/bitlocker-input").write_text(password)
Path("root/fixture/bitlocker-recovery").write_text(recovery)
PY
truncate -s 5G windows.img

touch status
# Let APT use its unprivileged downloader in a root-owned build container.
if (( EUID == 0 )); then chmod 0711 "$work"; fi
apt-get -o Dir::State::status="$work/status" -o Dir::Cache::archives="$work/archives" \
    --no-install-recommends --download-only -y -qq install linux-image-amd64 busybox-static udev \
    dbus-daemon libblockdev-crypto2 udisks2 cryptsetup-bin ntfs-3g kmod util-linux polkitd
for archive in archives/*.deb; do dpkg-deb -x "$archive" root; done
cd root
mkdir -p proc sys dev root var/lib/{dbus,bluetooth,udisks2,polkit-1} run mnt tmp drivers etc/polkit-1/rules.d usr/share/polkit-1/rules.d
ln -sf /bin/lsblk usr/bin/lsblk
ln -sf /bin/busybox bin/sh
ln -sf /proc/self/mounts etc/mtab
touch etc/fstab etc/crypttab
echo 'root:x:0:0:root:/root:/bin/sh
messagebus:x:100:100:dbus:/run/dbus:/bin/false
polkitd:x:101:101:polkitd:/var/lib/polkit-1:/bin/false' >etc/passwd
echo 'root:x:0:
messagebus:x:100:
polkitd:x:101:
disk:x:6:
kmem:x:15:
tty:x:5:
plugdev:x:46:
adm:x:4:
systemd-journal:x:102:
systemd-network:x:103:
nogroup:x:65534:' >etc/group
dbus-uuidgen >etc/machine-id
cp etc/machine-id var/lib/dbus/machine-id
echo 'hosts: files
passwd: files
group: files' >etc/nsswitch.conf
echo '127.0.0.1 localhost' >etc/hosts
cat >etc/dbus-vm.conf <<'DBUS'
<busconfig>
  <type>system</type>
  <listen>unix:path=/run/dbus/system_bus_socket</listen>
  <policy context="default">
    <allow user="root"/>
    <allow user="polkitd"/>
    <allow own="*"/>
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
  </policy>
</busconfig>
DBUS
kernel=(boot/vmlinuz-*)
version=${kernel#boot/vmlinuz-}
depmod -b "$PWD" "$version"
modprobe --show-depends -d "$PWD" -S "$version" -a virtio_pci virtio_blk fuse dm_mod dm_crypt \
    dm_zero aesni_intel xts cbc ecb algif_skcipher algif_hash crc32c_generic |
    awk '$1=="insmod" && !seen[$2]++ {print $2}' >../modules
i=0
while read -r ko; do
    i=$((i + 1))
    cp "$ko" "drivers/$(printf '%03d' "$i").ko"
done <../modules

cat >init <<'GUEST'
#!/bin/busybox sh
[ "$$" = 1 ] || exit 1
set -eu
export PATH=/sbin:/usr/sbin:/bin:/usr/bin
/bin/busybox --install -s /bin
mount -t devtmpfs devtmpfs /dev
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t tmpfs tmpfs /run
mkdir -p /run/dbus /run/udev /run/lock /dev/pts
ln -sfn /run /var/run
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/dbus/system_bus_socket
mount -t devpts devpts /dev/pts
exec </dev/console >/dev/console 2>&1
trap 'poweroff -f' EXIT
for ko in /drivers/*.ko; do insmod "$ko"; done
test "$(cat /sys/block/vda/serial)" = BKS-SYNTHETIC
test "$(cat /sys/block/vdb/serial)" = BKS-BITLOCKER
grep -qw bks.drive_test=1 /proc/cmdline
/lib/systemd/systemd-udevd --daemon
udevadm trigger --action=add
udevadm settle --timeout=6 || :
# All writes below land in disposable QEMU snapshots.
prepare_test_volume() {
  mkfs.ntfs -Q -F -L "$2" "$1" >/tmp/format.log 2>&1 || { tail /tmp/format.log; exit 1; }
  ntfs-3g "$1" /mnt
  mkdir -p /mnt/Windows/System32/config
  cp /fixture/windows/before /mnt/Windows/System32/config/SYSTEM
  umount /mnt
}
prepare_test_volume /dev/vda "Work"
cryptsetup open --type bitlk --key-file /fixture/bitlocker-input /dev/vdb guest-fixture
prepare_test_volume /dev/mapper/guest-fixture "Windows"
cryptsetup close guest-fixture
udevadm trigger --action=change /sys/block/vda
udevadm settle --timeout=8 || :
dbus-daemon --config-file=/etc/dbus-vm.conf --fork
/usr/lib/polkit-1/polkitd --no-debug > /tmp/polkit.log 2>&1 &
/usr/libexec/udisks2/udisksd --no-debug >/tmp/udisks.log 2>&1 &
sleep 3
/fixture/check virtual_windows_drives --ignored --nocapture --test-threads=1
echo DRIVE_VM_PASS
GUEST
chmod +x init
find . \( -path ./lib/modules -o -path ./usr/share/locale -o -path ./usr/share/doc \
    -o -path ./usr/share/man -o -path ./boot \) -prune -o -print |
    cpio -o -H newc --quiet --owner=0:0 | gzip -1 >../vm.gz
timeout 180 qemu-system-x86_64 -nodefaults -no-reboot -nic none -display none -serial stdio \
    -accel tcg -m 1408M -smp 2 -cpu max -kernel boot/vmlinuz-* -initrd ../vm.gz \
    -append "console=ttyS0 quiet panic=-1 loglevel=3 bks.drive_test=1" \
    -drive file=../windows.img,format=raw,if=none,id=ntfs,snapshot=on -device virtio-blk-pci,drive=ntfs,serial=BKS-SYNTHETIC \
    -drive file=../bitlk-aes-xts-128.img,format=raw,if=none,id=bitlk,snapshot=on -device virtio-blk-pci,drive=bitlk,serial=BKS-BITLOCKER \
    | tee ../vm.log
grep -q DRIVE_VM_PASS ../vm.log
