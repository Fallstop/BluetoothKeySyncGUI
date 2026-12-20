<p align="center">
  <img src="dist/logo.svg" width="80" height="80" alt="">
</p>

<h1 align="center">Bluetooth Key Sync</h1>

<p align="center">Keep your Bluetooth devices paired when you switch between Windows and Linux.</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/media/walkthrough.mp4">Watch the walkthrough</a> ·
  <a href="#add-a-missing-device">Add a device</a> ·
  <a href="#edit-device-settings">Device settings</a> ·
  <a href="docs/cli.md">CLI</a> ·
  <a href="docs/compatibility.md">Compatibility</a>
</p>

<p align="center">
  <a href="docs/media/walkthrough.mp4"><img src="docs/media/devices.png" width="690" alt="Bluetooth Key Sync in Linux. A circuit connects Windows and Linux. Each changed pairing has its own direction arrow. Other devices offer Check match, Add to Linux or Add to Windows."></a>
</p>

**Run it from Linux on a dual-boot PC.** Keep the pairing from the system where each device last worked. Your headphones can go one way and your keyboard the other in a single sync. If a device is paired on only one side, you can add it to the other from Linux. Queue additions, removals, confirmed matches and settings together, then review them once.

<details>
<summary>Play the walkthrough here</summary>

![Switching direction, confirming an address change, syncing both ways, adding missing devices, removing a pairing and undoing it](docs/media/walkthrough.gif)

The screenshots and recordings show the app running with temporary test drives and example pairings.

</details>

## Install

Look for **0.6.0 or newer** in [Releases](https://github.com/Fallstop/BluetoothKeySyncGUI/releases) or download an artifact from a successful [build](https://github.com/Fallstop/BluetoothKeySyncGUI/actions/workflows/build.yml). Choose **x86_64** (amd64) for most PCs or **aarch64** (arm64) for ARM PCs.

- **Portable** — Extract the Linux `.tar.xz`, then run `./bluetooth-key-sync`. Run `./install.sh` to add it to your applications menu. Use `./install.sh --uninstall` to remove the user installation.
- **System package** — Open the matching `.deb`, `.rpm` or Arch/Manjaro `.pkg.tar.zst` in your package manager.
- **From source** — Install the [build dependencies](ARCHITECTURE.md#building-on-linux). Run `cargo run --locked` to open the app or `cargo build --release --locked && ./scripts/install.sh` to install it.

The Linux app is a single native [GPUI](https://github.com/zed-industries/gpui) executable. The x86-64 portable download is about **6 MiB**. There’s no background service to install. Release packages include a small Windows pairing app you can save separately when needed.

Start as your normal user on Wayland or X11. The app opens at drive selection. Both the Linux app and the Windows companion use a dark interface.

You’ll need BlueZ, `pkexec` and a desktop polkit agent. Opening an unmounted drive uses UDisks2 and NTFS support. Run `bluetooth-key-sync --check` to check local support.

## Sync your devices

1. **Restart Windows and choose Linux** from the boot menu. Windows Fast Startup can leave the drive hibernated after a normal shutdown.
2. **Choose your Windows drive** or drop the Windows folder onto the app. **Allow writes to this Windows drive** is on by default. Turn it off to compare or make Linux-only changes. The app checks the drive before requesting write access. Existing read-only mounts and standalone copies of SYSTEM stay read-only.
3. **Compare devices** or **Unlock & compare** for [BitLocker](#unlock-a-bitlocker-drive). Approve Linux access once for this session. The [queue starts empty](docs/media/empty-queue.png). Select a device or use **Select all** for eligible exact matches.
4. **Point each arrow at the system to update.** The [large arrow](docs/media/reverse.png) changes the sync direction. A small arrow queues that device in the opposite direction. Additions, removals, confirmed address changes and settings keep their destinations.
5. **Review changes** shows the whole batch. Remove a row with **×** or go **Back** to keep editing. **Apply changes** saves the batch. A Linux update briefly disconnects Bluetooth, so keep a wired input device handy. [After sync](docs/media/done.png), reconnect without pairing again.

[Undo](docs/media/undo.png) restores the last batch of saved pairings and settings while the affected records and Windows file still match. Another boot or a change by Bluetooth software can make undo unavailable. Quitting discards any pending queue.

<p align="center">
  <a href="docs/media/mixed.png"><img src="docs/media/mixed.png" width="48%" alt="Two devices will use their Windows pairing and two will use Linux"></a>
  <a href="docs/media/review.png"><img src="docs/media/review.png" width="48%" alt="Review of four changes on both systems, including one confirmed address change"></a>
</p>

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

Click **Add to Linux** or **Add to Windows** on the row to [queue a copy](docs/media/queued-linux.png). Click again to uncheck it. You can [review additions to both systems](docs/media/added-windows.png) together. The original pairing stays in place.

To customize the new device, open its **›** and choose **Settings** on the [queued destination](docs/media/new-device.png). You can [give it a nickname](docs/media/new-settings.png) before applying. Removing that addition from the queue also discards its destination edits.

| Where to add it | What happens |
| --- | --- |
| [Linux](docs/media/add-linux.png) | The app creates the missing BlueZ pairing from Windows. Reconnect normally. Linux may ask you to trust the device. |
| [Windows](docs/media/add-windows.png) | The app saves the Linux pairing in the offline Windows registry. Restart into Windows to check the connection. Windows handles device setup and drivers. |

Use the **same Bluetooth adapter and accessory channel** on both systems. Windows import is experimental. Saving a pairing cannot guarantee that Windows will finish setting up every device. The app shows a reason when it cannot safely create a record.

If the saved record cannot be reused, choose **Pair manually**. On Linux, select the nearby accessory and queue it. For Windows, choose a shared drive or USB stick for the [Windows pairing app](docs/media/windows.png). **Apply changes** runs these actions after the saved changes succeed. In Windows, select the accessory, choose **Review pairing** and [confirm the pairing](docs/media/windows-review.png). The companion runs without installation and carries no pairing data.

Live pairing can replace the connection remembered by the accessory. Test it, then queue a sync from the system where it now works. Undo covers saved records only. Delete the exported file separately if you no longer need it.

## Edit device settings

Open **›** beside a device, choose **Settings** on either card and switch between the Windows and Linux tabs. Each tab keeps its draft. Use **Queue edits** to return to the list, or **Cancel** to discard just this draft. Review shows the old value, new value and destination for each change. Removing an edit also clears any queued settings that require it.

<p align="center">
  <a href="docs/media/settings.mp4"><img src="docs/media/settings.png" width="48%" alt="Linux device settings with a nickname, wake switch and preferred connection"></a>
  <a href="docs/media/settings-review.png"><img src="docs/media/settings-review.png" width="48%" alt="Review of queued Windows and Linux preferences with old and new values"></a>
</p>

[Watch the settings walkthrough](docs/media/settings.mp4) · [Windows settings](docs/media/settings-windows.png) · [Connection timing](docs/media/settings-timing.png) · [Review undo](docs/media/settings-undo.png)

Linux offers nicknames, trust, blocking, wake, preferred and last-used connections, app icons, hardware IDs and LE timing. Windows exposes supported cached names, class and appearance. Available fields depend on the transport and existing record. A reconnect can refresh cached values. Pairing keys stay private. The editor shows negotiated security details as read-only.

## Use the CLI

The same executable works without a display. Use the [command guide](docs/cli.md) for exact selectors, all 20 setting names, scripting and JSON output.

```sh
bluetooth-key-sync list
bluetooth-key-sync show "Surface Mouse"
bluetooth-key-sync review --add-linux "Surface Mouse" --set-linux "Surface Mouse" "alias=Travel mouse"
bluetooth-key-sync shell
```

In the shell, use a device number from `list` to inspect a device with `show @2` or queue an edit with `set linux @2 wake=on`. Inspect changes with `queue`, remove a numbered entry with `drop 2` and use `apply` to review and confirm. For a single command, replace `review` with `apply`. The CLI asks for confirmation before writing. Use `undo` to inspect the last eligible backup and `undo --apply` to restore it.

## Remove a pairing

Open [device details](docs/media/remove.png) and choose **Remove** on one or both OS cards. **Keep** cancels a pending removal. Choose **Done**, [review the destination](docs/media/remove-review.png) and select **Apply changes** when ready.

Removal applies to the selected adapter. Windows can still display a cached device name. The accessory keeps its own settings. [Undo changes](docs/media/removed.png) can restore the pairing while the saved state still matches.

## Randomized addresses

The app compares saved pairings on the same local adapter. A device’s temporary Bluetooth Low Energy (LE) address during discovery may differ from the identity the OS stores after pairing.

When two **saved static LE addresses** differ, a shared device identity is stronger evidence than a matching name. [Check match](docs/media/match.png) shows the two records and the evidence. Nothing is selected based on a name alone. Choose **Different devices** if the suggestion is wrong. If Windows worked last, you can confirm the match and move the Linux record to that address. If Linux worked last and the addresses differ, pair in Windows again first.

Classic, LE and dual-mode accessories are supported where the two systems have compatible saved pairing data. For a device present on both systems, sync updates only shared fields. It skips missing transports and incomplete or conflicting records. See [device, address and drive compatibility](docs/compatibility.md) for the limits and research.

## Safety and controls

The app keeps pairing values out of the interface and logs. A local worker saves a private backup under `/var/lib/bluetooth-key-sync/`, verifies the result and attempts rollback on failure. Windows changes edit the offline SYSTEM registry. Adding and removing devices can change its structure. Keep an independent system backup. Never force a hibernated or damaged volume writable.

Run `bluetooth-key-sync --check` for local diagnostics. Add a Windows drive path to count Classic, LE, dual-mode and incomplete Windows records without writing or elevating. Never attach a hive, Bluetooth records or backups to an issue.

Use **Tab** and **Shift+Tab** to move, **Enter** or **Space** to activate, **Ctrl+A** to toggle eligible exact matches, **Ctrl+R** to refresh, **F1** for Help and **Esc** to go back. **Help → Pause motion** stops the animation for this session. Set `BKS_REDUCED_MOTION=1` to start paused.

[Architecture, tests and packaging](ARCHITECTURE.md) · [MIT license](LICENSE.md) · [DM Sans license](assets/fonts/OFL.txt)
