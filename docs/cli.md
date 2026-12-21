# Keyway in a terminal

Run `bluetooth-key-sync` as your regular Linux user. In a portable download, use `./bluetooth-key-sync`. Running it without a command opens the desktop. The CLI and desktop use the same device checks, backups and undo.

## Start with a comparison

```sh
bluetooth-key-sync drives
bluetooth-key-sync list
bluetooth-key-sync show "WH-1000XM5"
bluetooth-key-sync settings
```

With one detected Windows drive the CLI selects it automatically. With several drives, pass `-d PATH` or `--drive PATH` to the command. Use a volume shown by `drives`, a mounted Windows folder or a SYSTEM file.

```sh
bluetooth-key-sync list --drive "/run/media/me/Windows" --read-only
bluetooth-key-sync shell --drive /dev/nvme0n1p3
```

Use the actual path from your machine. Restart Windows directly into Linux before making Windows changes. The app requests writable access by default and checks the installation first. Standalone SYSTEM copies, hibernated volumes and read-only mounts stay read-only. `--read-only` allows Linux changes.

The comparison uses polkit. A BitLocker drive may also request a password or recovery key in the terminal. Input stays hidden. The app groups 48 digits as a recovery key. Use `--verbatim-password` if those digits are your literal password. The CLI accepts no drive secrets in arguments. An unlocked drive opened outside the app stays open when the session ends.

## Build one queue

```sh
bluetooth-key-sync shell
```

The shell keeps the comparison open and shows the number of queued changes in its prompt. Each device gets a shortcut such as `@2`. Try `show @2` or `set linux @2 wake=on`. The number stays tied to one adapter and address for that session, including after a refresh. Use `list` to check the current shortcuts. Use full selectors outside the shell.

For example, keep Windows for a keyboard, keep Linux for headphones, and add a mouse with a nickname.

```text
sync linux "Keychron K2"
sync windows WH-1000XM5
add linux "Surface Mouse"
set linux "Surface Mouse" "alias=Travel mouse"
queue
review
apply
```

At the confirmation prompt, type `apply` to save the reviewed batch. Press Enter to cancel and keep editing. A Linux update briefly disconnects Bluetooth. Keep a wired keyboard or mouse handy.

| Shell command | Effect |
| --- | --- |
| `list`, `show DEVICE`, `settings` | Compare pairings, inspect a device or list accepted fields. `show DEVICE --keys` prints the pairing keys in full. |
| `sync linux DEVICE`, `sync windows DEVICE` | Choose the system to update. Use `all` for eligible exact matches. |
| `match WINDOWS LINUX` | Confirm one suggested match and move its Linux record to the Windows address. |
| `add linux DEVICE`, `add windows DEVICE` | Create a missing pairing. You can edit the new destination immediately. |
| `remove linux DEVICE`, `remove windows DEVICE` | Forget one pairing. Queue both commands to remove both sides. |
| `set linux DEVICE FIELD=VALUE`, `reset linux DEVICE FIELD` | Edit a value or remove an override. Replace `linux` with `windows` for Windows. |
| `nearby DEVICE`, `pair DEVICE ADDRESS` | Find unpaired devices on the Windows accessory’s adapter, then queue a Linux pairing. |
| `pair-pin DEVICE ADDRESS` | Pair on Linux and prompt privately if the accessory requests a PIN or numeric passkey. |
| `export-config FILE.json` | Save the current records. Optionally filter with `--os linux\|windows` and `--device DEVICE`. Add `--keys` to include the pairing keys. |
| `import-config FILE.json` | Queue the file’s settings and keys for matching records, and create missing pairings the file has keys for. |
| `save FILE.exe` | Queue a copy of the packaged Windows pairing app. |
| `queue`, `drop N`, `clear` | Number the pending rows, remove a row or clear the queue. Dropping an addition also drops its destination edits. Linked settings are removed together when needed to keep a complete queue valid. |
| `review`, `apply` | Validate and preview, or preview and ask for confirmation. |
| `undo`, `undo --apply` | Preview the latest eligible backup, or confirm its restoration. |
| `refresh`, `help`, `quit` | Compare again with an empty queue, list commands or leave and discard pending changes. |

Quote names and values containing spaces. The shell understands quotes and backslash escapes without running system commands. You can also use `queue` followed by any combination of the change flags below. The worker releases an idle session after ten minutes.

## Use a single command

`review` only prints the plan. `apply` prints a fresh review and asks for confirmation. Each invocation opens its own session. To keep one reviewed snapshot, use the shell or the interactive `apply` prompt.

```sh
bluetooth-key-sync review --add-linux "Surface Mouse" \
  --set-linux "Surface Mouse" "alias=Travel mouse" \
  --add-windows "Bose SoundLink" --set-windows "Bose SoundLink" "name=Desk speaker"

bluetooth-key-sync apply --all-to-linux --to-windows "MX Master 3S"
bluetooth-key-sync apply --remove-linux "Old headphones" --remove-windows "Old headphones"
bluetooth-key-sync undo
bluetooth-key-sync undo --apply
```

| Flags for `review` and `apply` | Target |
| --- | --- |
| `--to-linux DEVICE`, `--to-windows DEVICE` | Update one existing pairing. |
| `--all-to-linux`, `--all-to-windows` | Update eligible exact matches. Explicit directions take precedence. Removals are skipped. |
| `--match WINDOWS LINUX` | Accept a suggested address change. Check both addresses and the accessory channel first. |
| `--add-linux DEVICE`, `--add-windows DEVICE` | Create a pairing on the named system. Windows import is experimental. |
| `--remove-linux DEVICE`, `--remove-windows DEVICE` | Forget a pairing on the named system. |
| `--set-linux DEVICE FIELD=VALUE`, `--set-windows DEVICE FIELD=VALUE` | Queue one setting. Repeat the flag for each field. |
| `--reset-linux DEVICE FIELD`, `--reset-windows DEVICE FIELD` | Restore the default by removing an override. |
| `--pair-linux DEVICE ADDRESS` | Ask BlueZ to pair the nearby accessory after saved changes. |
| `--pair-linux-pin DEVICE ADDRESS` | Ask for a code during live pairing. Applying this requires an interactive terminal without `--json`. |
| `--import-config FILE.json` | Restore changed settings on matching devices without changing the device addresses. |
| `--save-windows FILE.exe` | Save the Windows app to a new file. Used alone, this needs no drive or administrator access. |

A device selector can be an exact name, a Bluetooth address or the full `ADAPTER/MAC` shown by `list`. Names are case-insensitive. An ambiguous selector fails. Use the original selector throughout a batch, even after a rename. For a confirmed address move, edit Linux using the original Linux address.

For a PIN, wait for the accessory to request it during pairing. The prompt hides the code and accepts a single response. No code goes in the command line, queue or export. Use the regular `pair` or `--pair-linux` option for system confirmation and codes displayed for you to type on an accessory.

## Export and import

```sh
bluetooth-key-sync export-config Devices.keyway.json
bluetooth-key-sync export-config Mouse.keyway.json --device "MX Master 3S" --os linux
bluetooth-key-sync export-config Everything.keyway.json --keys
bluetooth-key-sync review --import-config Devices.keyway.json
bluetooth-key-sync apply --import-config Devices.keyway.json
```

Export writes saved Windows and Linux settings to a new `.json` file as the current user. Use the suffix `.keyway.json` for desktop recognition. With the desktop build, `bluetooth-key-sync Devices.keyway.json` opens drive selection with the file attached. Choose a fresh filename for each export. The shell also accepts a shortcut such as `export-config mouse.keyway.json --device @2`.

With `--keys`, each record also gets a `keys` object holding every pairing key and the numbers saved with it. The file is created readable by your user only. Anyone who reads it can connect as those devices or decrypt their traffic, so store it like a password and delete copies you no longer need.

Import matches records on the same OS by adapter, device address and transport. Incompatible and read-only records are skipped. Invalid fields or conflicting edits leave your existing queue intact. Review before applying. Use `undo --apply` to restore the previous batch while it is still eligible.

A record that has no saved pairing is skipped, unless its `keys` hold a link key or a long-term key. Then the import queues a `create` row that builds the pairing from the file on that system. The adapter must exist there, a Low Energy record needs `address-type` in its `settings`, and the identity key must not already belong to another saved address. Left-out numbers take the values of a fresh pairing: key size 16, EDIV 0, Rand 0, link key type 4 and PIN length 0. For a pairing that is already saved, the import queues an edit for each key that differs. Such a record is skipped while its device has a queued sync, addition or removal, or when the saved pairing holds different kinds of key. Preferences in a shared or missing Windows display cache are left alone, and the keys are still restored.

The UTF-8 JSON format uses `"format": "keyway.bluetooth"`, a `version` and two arrays, `windows` and `linux`. The version is 1, or 2 when any record has `keys`. Each record contains `adapter`, `address`, `name`, `transport`, `settings` and optionally `keys`. The record name is for display. Inside `settings` and `keys`, use the field names below, with string values or `null` to clear an override or remove an optional key. Omitted fields stay unchanged. Change a device address through the editor or `--set-*` flags only. Files must be regular files up to 8 MiB. Unknown and duplicate fields are rejected.

```json
{
  "adapter": "02:10:20:30:40:50",
  "address": "C2:B0:34:17:00:08",
  "name": "Surface Mouse",
  "transport": "LowEnergy",
  "settings": { "address-type": "static", "name": "Surface Mouse" },
  "keys": {
    "ltk": "0123456789ABCDEF0123456789ABCDEF",
    "key-size": "16",
    "ediv": "0",
    "rand": "0",
    "le-security": "2",
    "irk": "FEDCBA9876543210FEDCBA9876543210"
  }
}
```

## Edit advanced settings

Use `show DEVICE` to see the available fields, current values and defaults for an eligible addition. Each change applies only to the named system.

| System | Fields | Accepted values |
| --- | --- | --- |
| Linux | `alias`, `name`, `icon` | Local nickname, cached name and app icon name. Use a nickname for a lasting local label. |
| Linux | `trusted`, `blocked`, `wake` | `on` or `off`. Reset `wake` for automatic behavior. |
| Linux, dual-mode | `bearer` | `last-used`, `last-seen`, `bredr` or `le`. |
| Linux, dual-mode | `last-bearer` | `bredr` or `le`. Also set `bearer=last-used` to use this value. |
| Linux | `id-source`, `vendor`, `product`, `version` | Source 1 for Bluetooth or 2 for USB. Supply source and vendor together. IDs are 0–65535. |
| Linux, LE | `min-interval`, `max-interval`, `latency`, `timeout` | Intervals 6–3200 in 1.25 ms units, latency 0–499 events, timeout 10–3200 in 10 ms units. |
| Windows | `name`, `le-name`, `friendly-name` | Classic, Low Energy and local display names, where supported. |
| Both, saved devices | `address` | Known peer identity address, e.g. `C2:B0:34:17:00:01`. |
| Both, LE | `address-type` | `public` or `static` (static random). |
| Both | `class`, `appearance` | Classic class up to `0xFFFFFF` and LE appearance up to `0xFFFF`. |

Address corrections move a saved record. Leave the device’s sync, addition, removal and manual pairing out of this batch. You can correct both systems at once with the original selector. Neither address field can be reset. An incorrect identity may prevent reconnection. Never use a rotating scan address.

## View and edit pairing keys

`show DEVICE` lists the key fields each record has. A 128-bit key prints as a fingerprint such as `A1B2…E5F6`. Add `--keys` to print it in full. `list --json --keys` and `show DEVICE --json --keys` include the keys under `settings`. Without the flag those values are left out, and `fields` still names them.

| System | Fields | Accepted values |
| --- | --- | --- |
| Both, Classic | `link-key` | 32 hex digits. |
| Linux, Classic | `link-key-type`, `pin-length` | BlueZ key type 0–8 and PIN length 0–16. |
| Both, LE | `ltk`, `key-size`, `ediv`, `rand` | Long-term key as 32 hex digits, size 7–16 bytes, EDIV 0–65535 and a 64-bit Rand. |
| Linux, LE | `le-security` | `0` legacy, `1` legacy with MITM, `2` Secure Connections, `3` Secure Connections with MITM. |
| Windows, LE | `auth-request` | The saved `AuthReq` bits, 0–255. Optional. |
| Linux, LE | `peripheral-ltk`, `peripheral-key-size`, `peripheral-ediv`, `peripheral-rand`, `peripheral-security` | The key used when this PC is the peripheral, where BlueZ saved one. |
| Both, LE | `irk` | Identity resolving key, 32 hex digits. Optional. |
| Both, LE | `local-csrk`, `local-counter`, `remote-csrk`, `remote-counter` | Signing keys and their counters. Optional. |
| Linux, LE | `local-csrk-auth`, `remote-csrk-auth` | `on` or `off`. Optional. |

```sh
bluetooth-key-sync show "Surface Mouse" --keys
bluetooth-key-sync review --set-linux "Surface Mouse" ltk=0123456789ABCDEF0123456789ABCDEF
bluetooth-key-sync apply --reset-windows "Surface Mouse" irk
```

Keys are shown and entered in the byte order each system stores, the same order `regedit` and the BlueZ `info` file use. Sync copies them unchanged, so matching pairings show matching values. An identity key written by another tool can appear byte-reversed on one side. A key accepts spaces, colons, dashes and a `0x` prefix. All zeros and all ones are refused. Rand accepts decimal or `0x` hex. Only the optional fields can be reset, and a signing counter needs its key. A record keeps the kinds of key it was paired with. To add a transport or change roles, remove the pairing and import a file that describes it. Leave the device’s sync, addition and removal out of a batch that edits its keys. Review and undo name a key by its fingerprint.

A value typed after `--set-*` is visible in your shell history and to other processes while the command runs. Use the interactive shell or an imported file to keep a key off the command line. A wrong key stops the device from reconnecting until you undo the edit or pair again.

Numbers accept decimal and hexadecimal. To start or clear a timing override, set or reset all four fields. The final combination must satisfy the controller’s timing constraints. A name or hardware hint can refresh on reconnect. Editing a cached field cannot add a missing driver or hardware feature.

```sh
bluetooth-key-sync review --set-linux WH-1000XM5 min-interval=12 \
  --set-linux WH-1000XM5 max-interval=24 --set-linux WH-1000XM5 latency=0 \
  --set-linux WH-1000XM5 timeout=200
```

## Scripts and JSON

```sh
bluetooth-key-sync list --json
bluetooth-key-sync show "Surface Mouse" --json
bluetooth-key-sync review --set-linux "Surface Mouse" wake=on --json
```

`--json` writes one object to stdout. `list` groups records under `pairs`, `windows_only`, `linux_only` and `suggestions`. `show` separates saved `records` from proposed `additions`. Use `selector` to address a record. Setting values are canonical strings. In review, `changes` contains each operation and destination. A setting’s `values` array holds the old and new values, with `null` for an absent override. For a pairing key, `values` holds fingerprints. `--keys` applies to `list`, `show` and `export-config`.

Non-interactive or JSON use of `apply` and `undo --apply` requires `--yes`. This confirms the current batch. Polkit and drive unlocking still apply. Prefer full selectors for unattended commands. Check the exit status. Errors go to stderr. A saved batch can succeed while a subsequent live pairing or file export fails. In that case stdout includes the receipt and `applied.errors`, and the process exits unsuccessfully. Inspect the result before retrying.

Undo restores saved pairing records and settings while the backup still matches. Live pairing and exported files have separate effects. After live pairing, test the device and queue a sync back to Windows if needed. For local diagnostics, use `bluetooth-key-sync --check` or `bluetooth-key-sync --check PATH`.
