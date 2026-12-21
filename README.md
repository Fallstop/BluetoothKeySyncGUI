<p align="center">
  <img src="dist/logo.svg" width="80" height="80" alt="">
</p>

<h1 align="center">Keyway</h1>

<p align="center">Keep your Bluetooth devices paired when you switch between Windows and Linux.</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/media/walkthrough.mp4">Watch the walkthrough</a> ·
  <a href="#add-a-missing-device">Add a device</a> ·
  <a href="#edit-device-settings">Device settings</a> ·
  <a href="#export-and-import">Export and import</a> ·
  <a href="docs/cli.md">CLI</a> ·
  <a href="docs/compatibility.md">Compatibility</a>
</p>

<p align="center">
  <a href="docs/media/walkthrough.mp4"><img src="docs/media/keyway.png" width="890" alt="Keyway’s hinged window with a gold Linux key and a blue Windows key. The mouse is queued for Linux, the headphones and keyboard for Windows."></a>
</p>

**Run it from Linux on a dual-boot PC.** Keep the pairing from the system where each device last worked. Your headphones can go one way and your keyboard the other in a single sync. If a device is paired on only one side, you can add it to the other from Linux. Queue additions, removals, confirmed matches and settings together, then review them once.

<details>
<summary>See the keys in motion</summary>

![Selecting three devices, switching direction, dragging the mouse back to Linux and folding the window](docs/media/walkthrough.gif)

The [full walkthrough](docs/media/walkthrough.mp4) continues through review, sync, additions, removal and undo. The recordings use temporary test drives and example pairings.

</details>

**Try it with sample devices.** From a source checkout with the [build dependencies](ARCHITECTURE.md#building-on-linux) and Python 3, run `./scripts/try-keyway.sh`. Choose **Compare devices**, select all, click the round switch between the keycaps and drag the mouse onto Linux. Review, Apply and Undo work on temporary files. Closing the sample window discards the sample stores. JSON files you save remain on disk. This launcher only runs the test build.

To try a [two-device import](docs/examples/Desk.keyway.json), run `./scripts/try-keyway.sh docs/examples/Desk.keyway.json`. Choose **Compare devices** and **Review**. The example names the Windows headphones “Studio audio” and the Linux mouse “Desk mouse”.

## Install

Look for **0.7.0 or newer** in [Releases](https://github.com/Fallstop/BluetoothKeySyncGUI/releases) or download an artifact from a successful [build](https://github.com/Fallstop/BluetoothKeySyncGUI/actions/workflows/build.yml). Choose **x86_64** (amd64) for most PCs or **aarch64** (arm64) for ARM PCs.

- **Portable** — Extract the Linux `.tar.xz`, then run `./bluetooth-key-sync`. Run `./install.sh` to add it to your applications menu. Use `./install.sh --uninstall` to remove the user installation.
- **System package** — Open the matching `.deb`, `.rpm` or Arch/Manjaro `.pkg.tar.zst` in your package manager.
- **From source** — Install the [build dependencies](ARCHITECTURE.md#building-on-linux). Run `cargo run --locked` to open the app or `cargo build --release --locked && ./scripts/install.sh` to install it.

Start **Keyway** as your normal user on Wayland or X11. The Linux app is a single native [GPUI](https://github.com/zed-industries/gpui) executable with no background service to install. The command, package name and backup directory still use `bluetooth-key-sync`. Release packages include a small Windows pairing app you can save separately when needed.

You’ll need BlueZ, `pkexec` and a desktop polkit agent. Opening an unmounted drive uses UDisks2 and NTFS support. Run `bluetooth-key-sync --check` to check local support.

## Sync your devices

1. **Restart Windows and choose Linux** from the boot menu. Windows Fast Startup can leave the drive hibernated after a normal shutdown.
2. [Choose your Windows drive](docs/media/drives.png) or drop a Windows folder or SYSTEM file onto the window. **Allow Windows changes** starts on. Turn it off to compare or make Linux-only changes. Existing read-only mounts and standalone copies of SYSTEM stay read-only.
3. Choose **Compare devices** or **Unlock & compare** for [BitLocker](#unlock-a-bitlocker-drive). Approve Linux access once for this session. The [queue starts empty](docs/media/empty-queue.png).
4. **Choose the system to update.** If your keyboard last worked on Linux, choose **Windows** in its row. You can also [drag the device onto that keycap](docs/media/drag.png). Click the selected destination again to remove it from the queue.
5. **Review** shows the whole batch. Use **×** to drop a row or go **Back** to keep editing. **Apply changes** saves the batch. A Linux update briefly disconnects Bluetooth, so keep a wired input device handy. [After sync](docs/media/done.png), reconnect without pairing again. Where available, **Bluetooth settings** opens your desktop’s pairing panel.

For a batch, [select all eligible matches](docs/media/devices.png) and press the Windows or Linux keycap to choose a destination. Click the [round switch between the keycaps](docs/media/reverse.png) or press **D** to reverse the default and redirect queued syncs. You can still change individual rows. Additions, removals, confirmed address changes and settings keep their destinations.

[Undo](docs/media/undo.png) restores the last batch of saved pairings and settings while the affected records and Windows file still match. Another boot or a change by Bluetooth software can make undo unavailable. Quitting discards any pending queue.

<p align="center">
  <a href="docs/media/mixed.png"><img src="docs/media/mixed.png" width="48%" alt="Two devices will use their Windows pairing and two will use Linux"></a>
  <a href="docs/media/review.png"><img src="docs/media/review.png" width="48%" alt="Review of four changes on both systems, including one confirmed address change"></a>
</p>

## Fold the window

Click either silver hinge or press **Ctrl+B** to fold a floating window into one column. Press again to restore the previous width. Keyway folds automatically in narrow spaces. The direction switch moves into the header. Your queue and unsaved settings stay with you.

<p align="center">
  <a href="docs/media/dark.png"><img src="docs/media/dark.png" width="56%" alt="Keyway in dark mode with one Windows sync and two Linux syncs"></a>
  <a href="docs/media/compact.png"><img src="docs/media/compact.png" width="40%" alt="The same choices in the folded window, with the switch above the list"></a>
</p>

Open [Help & appearance](docs/media/guide.png) with **F1** to switch between system, light and dark appearance or pause motion for the session. Keyway follows reduced motion and higher contrast when the desktop publishes those preferences.

## Unlock a BitLocker drive

[Watch the unlock walkthrough](docs/media/bitlocker.mp4). The recording uses a simulated drive and skips the system approval dialog.

Select the locked drive and choose **Unlock & compare**. After Linux approval, enter the BitLocker password or paste the 48-digit recovery key. You can retry without another administrator prompt. The app opens the drive and compares devices automatically.

If Windows usually unlocks the drive for you, use **Microsoft account** or **Work or school** to look up a saved key in your browser. Your Windows sign-in PIN won’t work here. [Microsoft’s recovery guide](https://support.microsoft.com/en-us/windows/security/encryption/find-your-bitlocker-recovery-key) covers other places to look.

<p align="center">
  <a href="docs/media/bitlocker.png"><img src="docs/media/bitlocker.png" width="48%" alt="The drive picker with a locked BitLocker drive selected"></a>
  <a href="docs/media/unlock.png"><img src="docs/media/unlock.png" width="48%" alt="BitLocker unlock form with links to personal and work or school recovery keys"></a>
</p>

The app doesn’t save the password or recovery key. A clipboard manager may keep pasted text. Returning to **Drives** or quitting releases the app’s mount and requests relocking if the app unlocked it. Drives you opened yourself stay open. See [drive compatibility](docs/compatibility.md#before-changing-a-pairing) for exceptions.

## Add a missing device

Click **Add to Linux** or **Add to Windows** on the row to [queue a copy](docs/media/queued-linux.png). Click the checkmark to take it out of the queue. You can [review additions to both systems](docs/media/added-windows.png) together. The original pairing stays in place.

To customize the new device, open its **›** and choose **Settings** on the [queued destination](docs/media/new-device.png). You can [give it a nickname](docs/media/new-settings.png) before applying. Removing that addition from the queue also discards its destination edits.

| Where to add it | What happens |
| --- | --- |
| [Linux](docs/media/add-linux.png) | The app creates the missing BlueZ pairing from Windows. Reconnect normally. Linux may ask you to trust the device. |
| [Windows](docs/media/add-windows.png) | The app saves the Linux pairing in the offline Windows registry. Restart into Windows to check the connection. Windows handles device setup and drivers. |

Use the **same Bluetooth adapter and accessory channel** on both systems. Windows import is experimental. Saving a pairing cannot guarantee that Windows will finish setting up every device. The app shows a reason when it cannot safely create a record.

If the saved record cannot be reused, choose **Pair manually**. On Linux, select the nearby accessory and queue it. For Windows, choose a shared drive or USB stick for the [Windows pairing app](docs/media/windows.png). **Apply changes** runs these actions after the saved changes succeed. In Windows, select the accessory, choose **Review pairing** and [confirm the pairing](docs/media/windows-review.png). The companion runs without installation and carries no pairing data.

**Need to enter a code?** Enable **Enter PIN in Keyway** when choosing a [nearby device on Linux](docs/media/manual-pin.png) or in the Windows companion. If the accessory requests a code, a masked field opens during pairing on [Linux](docs/media/pin-linux.png) or [Windows](docs/media/windows-pin.png). Use the code supplied by the accessory. Leave the switch off for system prompts, number comparison or a code you type on the accessory. The PIN belongs to the live pairing request. Keyway cannot retrieve an old PIN or change a device’s built-in code.

Live pairing can replace the connection remembered by the accessory. Test it, then queue a sync from the system where it now works. Undo covers saved records only. Delete the exported file separately if you no longer need it.

## Edit device settings

Open **›** beside a device, then **Settings** on either system. Switch sides with the tabs or keycaps. Each side keeps its draft. Where values differ, use the copy icon to bring over one value, such as a Linux nickname or Windows friendly name. Hover over a field for details.

Click the [device name in the breadcrumb trail](docs/media/breadcrumbs.png) to return to that device. Choose **Devices** to jump back to the list with your search, scroll position and queue intact. If you’ve changed either tab, you can keep editing or discard the draft.

Choose **Queue edits** to return to the list, or **Cancel** to discard this draft. Review shows the old value, new value and destination. Removing an edit also clears any queued settings that require it.

<p align="center">
  <a href="docs/media/settings.mp4"><img src="docs/media/settings.png" width="48%" alt="Linux device settings with a nickname, wake switch and preferred connection"></a>
  <a href="docs/media/settings-review.png"><img src="docs/media/settings-review.png" width="48%" alt="Review of queued Windows and Linux preferences with old and new values"></a>
</p>

[Watch the settings walkthrough](docs/media/settings.mp4) · [Windows settings](docs/media/settings-windows.png) · [Connection timing](docs/media/settings-timing.png) · [Review undo](docs/media/settings-undo.png)

**[Correct a saved address](docs/media/address-edit.png)** on Windows, Linux or both. Use the accessory’s known identity address and, for Low Energy, its public or static random type. An incorrect address can prevent reconnection. Keyway checks for conflicts before saving. Remove pending syncs, additions and removals for this device first. This changes where the OS looks for the accessory. The physical radio and adapter addresses stay the same.

Both systems also support cached names, class and appearance. Linux offers nicknames, trust, blocking, wake, connection preferences, icons, hardware IDs and LE timing. Windows supports separate Classic, Low Energy and friendly names. Fields depend on the transport and record. Reconnecting can refresh cached values.

### Pairing keys

Open **Pairing keys** in a device’s settings to see and edit the saved secrets on either system: the Classic link key, the Low Energy long-term key with its key size, EDIV and Rand, the identity resolving key and the signing keys with their counters. Linux also shows the link key type, PIN length, security level and any peripheral-role key. Windows also shows its `AuthReq` bits. Each key shows as a fingerprint until you choose **Show keys**. Lists, review and undo show only a short fingerprint such as `A1B2…E5F6`.

Enter a key as 32 hex digits. Spaces, colons and a `0x` prefix are accepted. The copy icon brings one value over from the other system. A record keeps the kinds of key it was paired with. The identity key, signing keys and `AuthReq` are optional and can be added or removed. To change anything else about a pairing’s shape, remove it and import a file that describes the new one. Key edits use the same review, backup and undo as every other change. Remove a queued sync, addition or removal for the device first, since those copy the other system’s keys.

A wrong key stops the device from reconnecting until you undo the edit or pair again. Anyone who sees these values can connect as the device or decrypt its traffic.

## Export and import

1. Press **Ctrl+E** from **Devices** or an individual device. Click a name for both sides, a keycap for a whole system or a checkbox for one record. **Ctrl+A** toggles all. **Export JSON** saves current Windows and Linux settings in a new file. Apply any drafts you want included first. Turn on **Pairing keys** to save every key as well. That file can unlock the devices in it, so keep it private. It is readable only by your user.
2. Open a `.keyway.json` file from your Linux file manager, press **Ctrl+I** or drop the file onto Keyway. If you haven’t compared devices yet, [choose the Windows drive](docs/media/open-config.png). Opening a file never applies changes.
3. [Choose records to restore](docs/media/import-config.png). Keyway matches the OS, adapter, device address and transport. Incompatible and read-only records are skipped. A missing record is skipped too, unless the file holds its keys. Then Keyway offers to create the pairing from the file.
4. **Review** shows [every proposed change](docs/media/config-review.png) alongside your queue. **Apply changes** saves the batch with the usual backup and undo.

<p align="center">
  <a href="docs/media/configuration.mp4"><img src="docs/media/export-config.png" width="74%" alt="Select individual Windows and Linux device records for export"></a>
</p>

[Watch export and import](docs/media/configuration.mp4) · [File format and CLI](docs/cli.md#export-and-import)

The Linux installer registers the `.keyway.json` file type. With the portable build, use **Ctrl+I** or open the file with `./bluetooth-key-sync Devices.keyway.json`.

## Use the CLI

The same executable works without a display. Use the [command guide](docs/cli.md) for exact selectors, all 43 setting and key names, scripting and JSON output.

```sh
bluetooth-key-sync list
bluetooth-key-sync show "Surface Mouse"
bluetooth-key-sync review --add-linux "Surface Mouse" --set-linux "Surface Mouse" "alias=Travel mouse"
bluetooth-key-sync shell
```

In the shell, use a device number from `list` to inspect a device with `show @2` or queue an edit with `set linux @2 wake=on`. Inspect changes with `queue`, remove a numbered entry with `drop 2` and use `apply` to review and confirm. For a single command, replace `review` with `apply`. The CLI asks for confirmation before writing. Use `undo` to inspect the last eligible backup and `undo --apply` to restore it.

## Remove a pairing

Open [device details](docs/media/remove.png) and use the trash icon on either or both OS cards. **Keep** cancels a pending removal. Choose **Done**, [review the destination](docs/media/remove-review.png) and select **Apply changes** when ready.

Removal applies to the selected adapter. Windows can still display a cached device name. The accessory keeps its own settings. [Undo changes](docs/media/removed.png) can restore the pairing while the saved state still matches.

## Randomized addresses

The app compares saved pairings on the same local adapter. A device’s temporary Bluetooth Low Energy (LE) address during discovery may differ from the identity the OS stores after pairing.

When two **saved static LE addresses** differ, a shared device identity is stronger evidence than a matching name. [Check match](docs/media/match.png) shows the two records and the evidence. Nothing is selected based on a name alone. Choose **Different devices** if the suggestion is wrong. If Windows worked last, you can confirm the match and move the Linux record to that address. If Linux worked last and the addresses differ, pairing again in Windows is the safest way to establish its current identity.

Classic, LE and dual-mode accessories are supported where the two systems have compatible saved pairing data. For a device present on both systems, sync updates only shared fields. It skips missing transports and incomplete or conflicting records. See [device, address and drive compatibility](docs/compatibility.md) for the limits and research.

## Safety and controls

A local worker saves a backup under `/var/lib/bluetooth-key-sync/`, verifies the result and attempts rollback on failure. Windows changes edit the offline SYSTEM registry. Adding and removing devices can change its structure. Keep an independent system backup. Never force a hibernated or damaged volume writable.

Run `bluetooth-key-sync --check` for local diagnostics. Add a Windows drive path to count Classic, LE, dual-mode and incomplete Windows records without writing or elevating.

Use **Tab** and **Shift+Tab** to move, **Enter** or **Space** to activate, **Ctrl+O** to open a folder, **Ctrl+A** to toggle eligible exact matches and **Ctrl+R** to refresh. Set `BKS_REDUCED_MOTION=1` to start paused.

**Ctrl+F** filters devices by name, nickname, type or address. Press **Enter** to focus the first result or **Ctrl+F** again to replace your search. **Esc** closes search without changing the queue or takes you back one screen.

[Architecture, tests and packaging](ARCHITECTURE.md) · [MIT license](LICENSE.md) · [DM Sans license](assets/fonts/OFL.txt) · [Space Grotesk license](assets/fonts/SpaceGrotesk-OFL.txt)
