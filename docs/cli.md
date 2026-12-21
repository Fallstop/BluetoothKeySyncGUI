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
| `list`, `show DEVICE`, `settings` | Compare pairings, inspect a device or list accepted fields. |
| `sync linux DEVICE`, `sync windows DEVICE` | Choose the system to update. Use `all` for eligible exact matches. |
| `match WINDOWS LINUX` | Confirm one suggested match and move its Linux record to the Windows address. |
| `add linux DEVICE`, `add windows DEVICE` | Create a missing pairing. You can edit the new destination immediately. |
| `remove linux DEVICE`, `remove windows DEVICE` | Forget one pairing. Queue both commands to remove both sides. |
| `set linux DEVICE FIELD=VALUE`, `reset linux DEVICE FIELD` | Edit a value or remove an override. Replace `linux` with `windows` for Windows. |
| `nearby DEVICE`, `pair DEVICE ADDRESS` | Find unpaired devices on the Windows accessory’s adapter, then queue a Linux pairing. |
| `pair-pin DEVICE ADDRESS` | Pair on Linux and prompt privately if the accessory requests a PIN or numeric passkey. |
| `export-config FILE.json` | Save the current records. Optionally filter with `--os linux\|windows` and `--device DEVICE`. |
| `import-config FILE.json` | Queue the file’s settings for matching records. |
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
bluetooth-key-sync review --import-config Devices.keyway.json
bluetooth-key-sync apply --import-config Devices.keyway.json
```

Export writes saved Windows and Linux settings to a new `.json` file as the current user. Use the suffix `.keyway.json` for desktop recognition. With the desktop build, `bluetooth-key-sync Devices.keyway.json` opens drive selection with the file attached. Choose a fresh filename for each export. The shell also accepts a shortcut such as `export-config mouse.keyway.json --device @2`.

Import matches records on the same OS by adapter, device address and transport. Missing, incompatible and read-only records are skipped. Invalid fields or conflicting edits leave your existing queue intact. Review before applying. Use `undo --apply` to restore the previous batch while it is still eligible.

The UTF-8 JSON format uses `"format": "keyway.bluetooth"`, `"version": 1` and two arrays, `windows` and `linux`. Each record contains `adapter`, `address`, `name`, `transport` and `settings`. The record name is for display. Inside `settings`, use the field names below, with string values or `null` to clear an override. Omitted fields stay unchanged. Change a device address through the editor or `--set-*` flags only. Files must be regular files up to 8 MiB. Unknown and duplicate fields are rejected.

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

`--json` writes one object to stdout. `list` groups records under `pairs`, `windows_only`, `linux_only` and `suggestions`. `show` separates saved `records` from proposed `additions`. Use `selector` to address a record. Setting values are canonical strings. In review, `changes` contains each operation and destination. A setting’s `values` array holds the old and new values, with `null` for an absent override.

Non-interactive or JSON use of `apply` and `undo --apply` requires `--yes`. This confirms the current batch. Polkit and drive unlocking still apply. Prefer full selectors for unattended commands. Check the exit status. Errors go to stderr. A saved batch can succeed while a subsequent live pairing or file export fails. In that case stdout includes the receipt and `applied.errors`, and the process exits unsuccessfully. Inspect the result before retrying.

Undo restores saved pairing records and settings while the backup still matches. Live pairing and exported files have separate effects. After live pairing, test the device and queue a sync back to Windows if needed. For local diagnostics, use `bluetooth-key-sync --check` or `bluetooth-key-sync --check PATH`.
