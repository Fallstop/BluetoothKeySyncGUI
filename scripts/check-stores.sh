#!/usr/bin/env bash
# Validate disposable writer output with readers independent of the app.
# Requires Python 3 with python3-hivex, python3-gi and GLib introspection.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export BKS_FIXTURE_DIR="$work/data"
cargo test --locked --lib --no-default-features write_interop_fixtures -- --ignored
python3 - "$BKS_FIXTURE_DIR" <<'PY'
from pathlib import Path
import sys

import hivex
from gi.repository import GLib

root = Path(sys.argv[1])
for image in ('before', 'added', 'preferences', 'corrected', 'removed', 'recreated'):
    hive = hivex.Hivex(str(root / image))
    def get(path):
        node = hive.root()
        for part in path.split('/'):
            node = hive.node_get_child(node, part)
            assert node, (image, path)
        return node

    def verify_tree(node):
        # Walk even the unrelated and inactive branches.
        for entry in hive.node_values(node):
            hive.value_value(entry)
        for sub in hive.node_children(node):
            verify_tree(sub)
    verify_tree(hive.root())
    get('ControlSet001/Services/BTHPORT/Parameters/Keys')
    prefix = 'ControlSet003/Services/BTHPORT/Parameters'
    controller = get(prefix + '/Keys/021020304050')
    values = {hive.value_key(v).lower() for v in hive.node_values(controller)}
    subkeys = {hive.node_name(n).lower() for n in hive.node_children(controller)}
    def classic(address):
        return address in values
    assert bool(classic('c2b034170005')) == (image != 'before')
    assert bool(classic('c2b034170003')) == (image != 'removed')
    assert bool(classic('c2b034170002')) == (image not in ('removed', 'corrected'))
    assert ('c2b034170002' in subkeys) == (image not in ('removed', 'corrected'))
    assert bool(classic('c2b034170016')) == (image == 'corrected')
    assert ('c2b034170016' in subkeys) == (image == 'corrected')
    if image == 'corrected':
        cache = get(prefix + '/Devices')
        assert not hive.node_get_child(cache, 'c2b034170002')
        dev = get(prefix + '/Devices/c2b034170016')
        assert hive.value_dword(hive.node_get_value(dev, 'LEAddressType')) == 0
        friendly = hive.value_value(hive.node_get_value(dev, 'FriendlyName'))
        assert friendly[0] == 1 and friendly[1].decode('utf-16-le').rstrip('\x00') == 'Studio 🎧'
    if image != 'before':
        name = get(prefix + '/Devices/c2b034170005')
        assert hive.value_value(hive.node_get_value(name, 'Name'))[1] == b'Bose SoundLink\x00'
    if image == 'preferences':
        dev = get(prefix + '/Devices/c2b034170002')
        def read(name):
            return hive.value_value(hive.node_get_value(dev, name))[1]
        assert read('Name').rstrip(b'\x00').decode() == 'Stereo 🎧'
        assert read('LEName').rstrip(b'\x00').decode() == 'Desktop LE'
        assert hive.value_dword(hive.node_get_value(dev, 'COD')) == 0x240414
        assert hive.value_dword(hive.node_get_value(dev, 'LEAppearance')) == 0x0341
    if image == 'recreated':
        le = hive.node_get_child(controller, 'c2b034170002')
        assert hive.value_dword(hive.node_get_value(le, 'KeyLength')) == 16
        assert hive.value_value(hive.node_get_value(le, 'LTK'))[0] == 3
    print('libhivex verified', image)

settings = GLib.KeyFile()
settings.load_from_file(str(root / 'preferences.ini'), GLib.KeyFileFlags.NONE)
assert settings.get_string('General', 'Alias') == r'Studio \ café 🎧'
assert settings.get_string('General', 'PreferredBearer') == 'last-used'
assert settings.get_string('General', 'LastUsedBearer') == 'le'
assert settings.get_boolean('General', 'WakeAllowed')
assert int(settings.get_string('General', 'Class'), 16) == 0x240414
assert int(settings.get_string('General', 'Appearance'), 16) == 0x0341
assert settings.get_integer('DeviceID', 'Source') == 2
assert settings.get_integer('DeviceID', 'Vendor') == 0x1234
for key, value in dict(MinInterval=12, MaxInterval=24, Latency=0, Timeout=200).items():
    assert settings.get_integer('ConnectionParameters', key) == value
settings.load_from_file(str(root / 'corrected.ini'), GLib.KeyFileFlags.NONE)
assert settings.get_string('General', 'AddressType') == 'public'
assert settings.get_string('General', 'Alias') == r'Studio \ café 🎧'
print('GLib verified device preferences, timing and address type')

for suffix, modes in [('02', ['BR/EDR', 'LE']), ('03', ['BR/EDR']), ('08', ['LE'])]:
    path = root / ('C2:B0:34:17:00:' + suffix) / 'info'
    info = GLib.KeyFile()
    info.load_from_file(str(path), GLib.KeyFileFlags.NONE)
    assert info.get_string_list('General', 'SupportedTechnologies') == modes
    assert not info.get_boolean('General', 'Trusted')
    if 'BR/EDR' in modes:
        assert info.get_integer('LinkKey', 'Type') == 4
        assert len(info.get_string('LinkKey', 'Key')) == 32
    if 'LE' in modes:
        assert info.get_string('General', 'AddressType') == 'static'
        assert info.get_integer('LongTermKey', 'Authenticated') == 2
        assert info.get_integer('LongTermKey', 'EncSize') == 16
        assert len(info.get_string('IdentityResolvingKey', 'Key')) == 32
    print('GLib verified', ' + '.join(modes))
PY
