# Keyway internals

One Rust package provides the Linux desktop, [CLI](docs/cli.md) and the privileged worker, with separate entry points in [main.rs](src/main.rs). Both clients share the model, validation, worker protocol, transaction engine and BlueZ discovery. The CLI builds on its own with `cargo build --release --locked --no-default-features`. The optional Windows companion handles native pairing when import is unsuitable.

## From drive to review

1. [Discovery](src/discovery.rs) runs as the desktop user. It reads `lsblk` JSON, looks for Windows on mounted filesystems and lists large unmounted NTFS and BitLocker volumes. If an NTFS mapping is already present it suppresses the encrypted parent. Choosing a file, folder or existing mount checks the canonical installation path, opens the file as the current user without following a final symlink and checks its primary header. Standalone SYSTEM copies are always read-only.
2. [Session](src/session.rs) starts a single authorized worker through [pkexec](https://www.freedesktop.org/software/polkit/docs/latest/pkexec.1.html) for mounting, comparison and the subsequent review. Standard output is a private duplex Unix socket. File mode passes the already open descriptor as standard input. Volume mode sends a bounded block identity and write preference. The worker independently checks the device number, size, filesystem type, UUID, mount state and kernel disk sequence when available. It accepts no arbitrary paths, mount options, replacement bytes, offsets, commands or backup locations.
3. [UDisks access](src/discovery/volume/udisks.rs) uses the system bus with interactive authorization disabled. Only a verified locked BitLocker device can prompt the [masked input](src/ui/unlock.rs). The worker receives a bounded, single-use credential over the socket, verifies the device again, calls [Encrypted.Unlock](https://storaged.org/doc/udisks2-api/latest/gdbus-org.freedesktop.UDisks2.Encrypted.html) and checks the mapping’s backing device. A retry stays in this session. App-owned input buffers are zeroized on replacement or drop. No credential enters a command argument, environment variable, JSON report, file, diagnostic or recovery link. The desktop clipboard, input method and system services have separate memory lifetimes.
4. [Volume access](src/discovery/volume.rs) starts with a read-only, noexec, nodev, nosuid [mount](https://storaged.org/doc/udisks2-api/latest/gdbus-org.freedesktop.UDisks2.Filesystem.html). The worker checks the mount ID, filesystem and flags, then uses `openat2` under a pinned directory to reject symlinks and nested mounts. It leaves system-managed fstab entries to the desktop since UDisks can ignore the requested options there. With **Allow Windows changes** enabled, it checks the hibernation header and hive before remounting writable and rechecking both. Refused write access falls back to read-only. A zero hibernation header alone cannot prove a clean shutdown.
5. [The model](src/model.rs) holds addresses, display metadata, change categories, and blockers. A selection identifies both endpoints of each match, the default direction and a subset of reversed links. Explicit additions and removals identify a device, operation and fixed destination independently of the arrows. Older journals default to empty lists for fields they lack. The worker validates every link and setting against its own report. The report carries editable preferences, defaults for eligible additions and the pairing keys of every saved record. A pending destination becomes editable only while its addition is in the same selection. It rejects duplicates, reversed links outside the selection, conflicts, unsupported address moves and Windows writes on a read-only source. Pairing keys cross the socket to the unprivileged client on purpose, so the user can inspect, edit and export them. `Debug` output of settings, edits and new pairings prints `<redacted>` for each key. Review rows, undo rows and default CLI output carry a fingerprint only, and the desktop editor shows fingerprints until the user chooses Show keys. The engine’s own `Secret` type has no `Debug` or serialization implementation, and the engine uses zeroizing buffers for loaded records, patches, and before images. The key values copied into a report, a queue or a settings file are ordinary strings and are not zeroized.

The worker releases its file, mount and mapping in that order when the session ends, the socket disconnects or ten idle minutes pass. Cleanup rechecks ownership and never forces a busy mount or mapping closed. Drives already open before the session stay open.

The worker runs with administrative privileges. Install only a trusted build and check the path in the polkit prompt. The application installs no persistent authorization rule or system service.

## Matching and compatibility

[The hive reader](src/engine/regf.rs) checks the primary header, sequence numbers, checksum, bins, allocation boundaries, parent references, index lengths, and small registry value ranges. It borrows values directly from the file image. See the [REGF format notes](https://github.com/msuhanov/regf/blob/master/Windows%20registry%20file%20format%20specification.md). The reader rejects dirty hives and does not replay transaction logs.

[The Windows reader](src/engine/windows.rs) uses `Select\Current` to choose the active control set. It recognizes Classic controller values and LE device subkeys in the Bluetooth service trees, retains original value locations, and consults the BTHPORT device cache for display metadata. The Bluetooth layout is an implementation detail. Unknown or incomplete data is unsafe to synthesize.

[The BlueZ reader](src/engine/bluez.rs) checks directory ownership, access modes and file types under `/var/lib/bluetooth`. It parses the recognized groups in each device’s `info` file, retaining the original bytes for targeted edits. Central and peripheral LE records can differ. Conflicting values block a sync. Compatible peripheral aliases stay consistent. Sync preserves service metadata, signing counters and local preferences. An explicit setting edit can change a preference in the same transaction.

[Matching](src/engine/bond.rs) uses both the local adapter and the remote device address. The queue starts empty. Select all includes only eligible exact matches where shared data differs. A changed static LE address with a matching identity or name can be suggested separately. An approved suggestion moves only the Linux record. A separate setting can correct a known address on either system. Sync updates only the shared transports of an existing match. [Compatibility notes](docs/compatibility.md) cover the sources and limitations.

## Adding and removing devices

[Device management](src/engine/manage.rs) checks that both systems know the adapter and that the source has a stable, complete pairing. An add reserves both endpoints and never overwrites another bond. A removal reserves just its target. Removing both sides is possible with two explicit actions.

[The queue](src/queue.rs) keeps explicit additions, confirmed matches, syncs, removals and settings in memory. Either destination can be queued from the device list. Bulk direction changes affect ordinary syncs. The model pins confirmed match suggestions to Linux. Bulk actions skip devices with an explicit address correction. **Back** from review keeps the entire queue. Removing an addition discards any dependent settings. Review can remove linked settings together when dropping a single field would leave an invalid group. Only **Apply changes** sends the selection to the worker.

[Settings](src/settings.rs) defines each field’s type, range, applicable systems and transports. [The editor](src/ui/advanced.rs) retains one draft per OS, including pending destinations. The keycaps switch drafts. One-field copy maps equivalent fields, such as Linux alias and Windows friendly name, before normalizing them on the destination. The [text control](src/ui/input.rs) supports selection, keyboard editing, clipboard operations and input methods. The worker applies the same validation to each submitted field and to the final group of values. A missing value restores a system default. The client cannot supply file sections, registry paths, registry types or arbitrary binary values.

[Pairing keys](src/settings/keys.rs) are settings with a fixed place in each store, read and written by the [BlueZ](src/engine/bluez/keys.rs) and [Windows](src/engine/windows/keys.rs) key modules. A key edit changes a saved value. Only the identity key, signing keys and Windows `AuthReq` can be added or removed. A key edit is exclusive with a sync, addition or removal of that device, because those copy the other system’s keys. It stays available when the Windows display cache cannot be edited. The worker reparses the staged record and requires the stored keys to equal the reviewed values exactly. Unknown numeric values beside the Windows keys are listed read-only, and unknown binary values are never shown.

A [creation](src/creation.rs) builds a missing pairing from reviewed values in place of the other system’s record. [The worker](src/engine/create.rs) converts the values to a bond, runs the same writers and import checks as an addition, applies the remaining fields as edits and verifies that every requested field was saved and no other key appeared. The journal records it as a new record, so undo removes it.

[Linux preference edits](src/engine/bluez/preferences.rs) preserve unrelated lines, comments and line endings. A sync, address move or new record and its preferences become one file or directory edit. [Windows edits](src/engine/windows/preferences.rs) operate on the controller-independent device cache. Editing is disabled for shared addresses or unsupported formats. The engine reparses the staged result, checks the expected metadata and verifies that a settings-only edit preserved the pairing.

Address edits are exclusive with pairing actions on that device. The worker checks the source, adapter, address type and destination again before writing. Linux moves the device directory. [Windows](src/engine/windows/identity.rs) renames the matching Classic value, LE subkey and unambiguous device cache, including known address mirrors. The [registry editor](src/engine/regf/edit.rs) retains the underlying cells, rebuilds the affected index and preserves unknown child data. Undo verifies and restores the original paths and bytes.

[Configuration files](src/configuration.rs) use an explicit versioned schema. Capture projects saved preferences into one list per system and, on request, each record’s keys into a separate `keys` object. A file with keys is version 2, so an older release refuses it instead of ignoring them. The unprivileged client saves through a private temporary file, readable by the user only, without replacing an existing destination. Import checks the format, size, unique fields and device IDs. It uses exact saved endpoints and supported settings. A record whose pairing is missing becomes a creation when the file holds a link key or long-term key for it. [The picker](src/ui/config.rs) selects records on either side, then passes the proposed edits and new pairings through normal review.

[Desktop metadata](dist/nz.jmw.bluetooth-key-sync.mime.xml) associates only `*.keyway.json` with the launcher. Opening a settings file before comparison holds a parsed snapshot on the unprivileged drive screen until the user chooses a drive. It never selects a device for syncing, authorizes drive access or writes data. The packaged CLI continues to accept plain `.json` paths.

[The CLI](src/cli/mod.rs) resolves selectors against the same report. Ambiguity stops staging. The interactive shell keeps a private working copy when staging multiple flags, so a malformed command cannot partially change a queue. The [terminal password reader](https://docs.rs/rpassword/latest/rpassword/fn.prompt_password.html) uses a hidden prompt. The terminal client allows [pkexec’s text agent](https://polkit.pages.freedesktop.org/polkit/pkexec.1.html) when standard input is a terminal. JSON output includes only selected metadata, review rows and receipts. The 128-bit keys appear only with `--keys`.

**Linux.** [The writer](src/engine/bluez.rs) creates a BlueZ device record or completes an existing metadata-only one. It preserves local preferences and defaults a fresh device to untrusted. [Directory edits](src/engine/directory.rs) cover the known device files, including attributes and subscriptions. They reject symlinks, unknown files, multiple links or permission mismatches. After saving an addition the desktop checks the unique BlueZ bus owner for a bonded device with the expected adapter and address. An unavailable service or unconfirmed bond produces a warning.

**Windows.** [The Windows writer](src/engine/windows/manage.rs) adds or removes pairing data on one registered controller. It supports the combined BTHPORT and older separate BTHLE layouts. It can fill in missing name, device class, appearance and address metadata. Removal leaves the radio-independent display cache, Plug and Play records, services and controller identity intact. Using the same radio matters even when two devices present identical names.

[The structural hive editor](src/engine/regf/edit.rs) works on a staged REGF 1.5 or 1.6 image. It allocates within existing free cells, updates the affected value lists, indexes and security descriptor references, and never grows the file. Insufficient space, complex indexes, unsupported nested pairing records and unsafe ownership of shared data can stop a change. The engine reparses the image and compares every affected and unaffected pairing before constructing a bounded list of changed byte ranges. The format is undocumented by the Bluetooth driver vendor. See [compatibility and verification limits](docs/compatibility.md#how-a-missing-device-is-added).

### Manual pairing

The native OS flows are available under **Pair manually**. They form a new association with the physical accessory. The user separately approves any subsequent sync.

- [BlueZ discovery](src/radio.rs) owns one connection and one discovery session on the matching powered adapter. It keeps cached unpaired objects without signal data out of results while allowing newly created objects with no RSSI. Users must pick an accessory. The picker rechecks its object and properties before calling `Device1.Pair`. The desktop agent handles pairing by default. With PIN entry enabled, a [temporary agent](src/radio/pin.rs) accepts one request from the BlueZ bus owner for the selected device on the initiating connection. It never becomes the default agent. Dropping the search releases the app’s discovery session. A generation counter discards late events.
- [The Linux pairing screen](src/ui/pairing/mod.rs) queues the selected adapter, address, displayed name and PIN prompt preference. The [masked input](src/ui/masked.rs) sends the code directly to the pending request. After a successful store transaction the unprivileged [client](src/tasks.rs) starts a new discovery session, rechecks the selection and asks BlueZ to pair. A successful pairing refreshes the comparison. Syncing it back to Windows is a new user decision.
- [The Windows app](windows/PairWindow.cs) runs unelevated. [Radio.cs](windows/Radio.cs) subscribes to Windows Runtime watchers for unpaired Classic and LE endpoints. Stopping a scan invalidates its callbacks. The companion shows a separate review and prevents a double click from applying it. It rechecks the selected endpoint before a `PairAsync` request. Opting into PIN entry uses a [one-shot deferral](windows/PinRequest.cs) for a ProvidePin event. Cancel and close release the request. Users can also open Windows Settings. Microsoft documents [calling WinRT from .NET Framework](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/winrt-apis-desktop-apps).
- [The file chooser](src/ui/pairing/export.rs) queues a destination. At Apply, [the exporter](src/companion.rs) saves the packaged executable unchanged and refuses to overwrite an existing file. A CLI export by itself can run without a worker. The executable carries no pairing data and does not access either key store. Neither live pairing nor file export participates in rollback. A failed follow-up action leaves the saved batch and its undo receipt intact.

## Writes and recovery

[The engine](src/engine/mod.rs) runs the following steps for an approved batch.

1. Acquire the private backup directory lock and an advisory lock on the open hive. Any Windows write requires the exclusive hive lock. [Pause Bluetooth](src/engine/service.rs) for Linux writes if it was running. Handle systemd and OpenRC separately.
2. Reread the hive, check its BLAKE3 digest, and compare selected BlueZ records with the reviewed snapshot. Partition approved syncs, additions and removals by destination. Compute both sets of edits in memory before touching either store. Reparse the proposed result and verify the intended changes before writing.
3. [Create a backup](src/engine/backup.rs) in a private directory under `/var/lib/bluetooth-key-sync`. Journal the affected Linux files, directory snapshots and changed Windows byte ranges in one batch. Retain the display metadata needed to review undo after deletion. Write the journal and flush the backup before committing.
4. [Recheck each target](src/engine/store.rs) just before writing. Replace Linux files using a temporary file in the same directory and an atomic rename. Address moves refuse to overwrite an existing device or collide with a cached destination. Directory creation and removal stage a private directory and use a no-replace rename on the same filesystem. Windows syncs use positional writes of existing fixed-size values. Batches with structural changes write only the differing ranges in each page of the staged image. Both preserve the file length and header.
5. Verify Linux records and the full resulting hive. If anything fails, attempt to restore the started edits in reverse order and report an incomplete recovery. After success, mark this backup as the latest one. Restart Bluetooth only if the app stopped it. A restart failure is reported separately from a verified sync.

Undo rechecks the backup and the written state, then restores every affected store in one operation. It is available for the last successful batch on an unchanged hive and unchanged affected records. A new Windows boot or a BlueZ update may invalidate it. Backup files remain private on disk after undo and uninstall.

**Failure limits.** The batch can span several files or registry fields. Each Linux file replacement is atomic, but the entire batch cannot be made atomic across a power failure. An advisory lock cannot exclude unrelated writers that ignore locks. An interrupted write may require restoring a system backup.

## Desktop

[The GPUI view](src/ui/mod.rs) owns both halves of one Linux window. [Window geometry](src/ui/chrome.rs) places the two panels and the hinges, arranges the desktop’s window buttons and builds the resize handles. A floating window with client decorations has a transparent surround. Its input region follows the rounded edges using GPUI on Wayland and the Shape extension on X11. A server-decorated or tiled window has a solid surround. Below 836 logical pixels the left panel becomes a header. Clicking a hinge or pressing `Ctrl+B` resizes a floating window where the compositor allows it. Both layouts use the same queue, editor and focus state.

[Breadcrumbs](src/ui/breadcrumbs.rs) and Back share a page hierarchy. Settings and a single-device export keep the original comparison row as their parent. [Navigation](src/ui/flow.rs) preserves the device filter and scroll handle, checks for unqueued edits on either tab and prevents switching drives with a pending queue. Breadcrumb buttons handle presses before the window drag handler.

[The left panel](src/ui/deck.rs) shows the selected drive, the source and destination of a sync, or separate destination counts for a mixed batch. [The mechanism](src/ui/motion/mechanism.rs) paints the two [keycaps](assets/keyway/) and contact lights on a GPUI canvas. The direction switch has its own keyboard and pointer target between the two drop areas. It moves into the header when folded. [Springs](src/ui/motion/mod.rs) preserve momentum through reversals. Each new selection presses the destination key. The lights indicate direction and activity. The mechanism requests up to 60 frames per second during short transitions and 20 at idle. Low power mode stops ambient motion. An inactive, folded or hidden window stops driving the mechanism.

[Device rows](src/ui/devices.rs) support search, keyboard selection and in-window dragging. The [drop targets](src/ui/routing.rs) accept exact matches and valid additions. A repeated drop on the same system leaves the device queued once. Suggested address matches require explicit confirmation in [details](src/ui/review.rs). [Flow](src/ui/flow.rs) routes gestures through the existing queue and moves blocking work to the background executor. Apply and Restore ignore double clicks that carry over from the previous screen.

The [theme](src/ui/theme.rs) follows the desktop colour scheme and listens for contrast and reduced motion changes on the XDG settings portal. Help & appearance offers session overrides. Set `BKS_REDUCED_MOTION=1` to start paused. A background save or restore can send a desktop notification with a generic result. [Bluetooth settings](src/ui/bluetooth.rs) launches the installed KDE, GNOME or Blueman panel with fixed arguments. On X11, [the renderer check](src/ui/graphics.rs) retries Mesa 22 software Vulkan with OpenGL before any files are opened. Set `BKS_DEBUG_GRAPHICS=1` to print the selected renderer.

The [launcher mark](dist/logo.svg) also supplies the window icon and the [native Windows companion](windows/PairWindow.cs) artwork. The [companion banner](windows/Banner.cs) and list respect Windows high-contrast colours. The Linux app embeds [Space Grotesk Bold](https://github.com/floriankarsten/space-grotesk/tree/03507d024a01282884232081fc6011c09ff4e849) and static instances of [DM Sans](https://github.com/google/fonts/tree/main/ofl/dmsans) at optical size 14. Both OFL notices ship with each package.

[Test fixtures](src/engine/fixtures.rs) create a synthetic SYSTEM hive and BlueZ tree in a temporary directory. The [desktop test](src/ui/test_desktop.rs) supplies two drives and a worker running in the test process. The test simulates drive discovery, unlocking and service control, then uses the same comparison, write, verification, backup and undo code as the app. Only the Rust test executable includes these fixtures. The development dependency `regf-rs` builds synthetic hives and independently checks the results.

The [interactive sample](scripts/try-keyway.sh) runs the same test executable on the current display, with one unlocked test drive and a visible **SAMPLE DATA** marker. This mode blocks drive browsing, manual radio discovery, external settings and companion export. Settings files use the real chooser and persist after exit. Pass [the example file](docs/examples/Desk.keyway.json) to the launcher to preview a two-system import. The launcher isolates the system bus and removes the temporary stores on exit.

## Building on Linux

Install [rustup](https://rustup.rs/). The checked-in toolchain and Cargo lockfile pin the compiler and dependency graph. On Debian 12 or Ubuntu, install the build dependencies with your package manager.

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libegl1
cargo build --locked --release
./target/release/bluetooth-key-sync
```

For Arch or Manjaro, use `base-devel`, `pkgconf`, `fontconfig`, `wayland`, `libxkbcommon`, `libxkbcommon-x11`, `libxcb`, `libglvnd`, and `vulkan-icd-loader`. Include a Vulkan or OpenGL driver appropriate for the machine. For real devices, install BlueZ, a desktop polkit agent, and the package providing `pkexec`. On Arch, `bluez-utils` supplies `bluetoothctl`. Desktop file selection uses an XDG portal. In-app mounting uses UDisks2 and a Linux NTFS driver. BitLocker needs its crypto plugin. On Debian 12 these are `udisks2`, `ntfs-3g` and `libblockdev-crypto2`. Arch and Manjaro include `libblockdev-crypto` as a dependency of `udisks2`.

### Include the Windows companion

A Cargo-only build offers the release page for the optional companion. To bundle it as in the release packages, run the companion build before Cargo. These additional tools are used on the build machine only.

```sh
sudo apt install curl ca-certificates unzip mono-devel libgdiplus xvfb xauth \
  fonts-dejavu-core imagemagick librsvg2-bin
./scripts/build-windows.sh --test
cargo build --locked --release
```

[The build script](scripts/build-windows.sh) verifies SHA-256 digests of the Roslyn compiler, .NET Framework 4.8 reference assemblies and Windows SDK contracts. It writes the portable executable and checksum to `target/windows/`. [Cargo](build.rs) embeds that executable for export. Set `BKS_WINDOWS_EXE` to require a specific input file. The release workflow builds the helper once and uses the same checked artifact for both Linux architectures.

## Testing and producing packages

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --no-default-features -- -D warnings
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --lib --no-default-features
./scripts/check-stores.sh
cargo build --release --locked
./scripts/check-cli.sh
./scripts/check-ui.sh
./scripts/package.sh --native
./scripts/check-packages.sh
```

Install `dbus-daemon` for the desktop tests. Use `desktop-file-utils`, `shared-mime-info` and `libglib2.0-bin` on Debian for file association checks. The core tests use temporary files. They exercise invalid hives, active control sets, Unicode, multiple adapters, duplicate and conflicting records, mixed LE layouts, stale selections, read-only sources, backup corruption, rollback, and byte-for-byte undo in both directions. A mixed batch test also changes a late registry field and verifies that earlier edits on both stores are rolled back.

[Independent reader checks](scripts/check-stores.sh) require Debian packages `python3-hivex`, `python3-gi` and `gir1.2-glib-2.0`. They walk synthetic hives before and after additions, preference edits, address corrections, removals and recreation. GLib reads all three generated BlueZ formats, escaped names, ID fields and connection parameters. A separate run of Microsoft’s [Offline Registry library](https://learn.microsoft.com/en-us/windows/win32/devnotes/oropenhive) under Wine also opened the original four images and confirmed selected values. These checks establish file readability. They cannot verify the Windows Bluetooth driver, service enumeration or hardware reconnection.

The [private bus tests](src/radio/tests.rs) serve a simulated BlueZ ObjectManager, adapter and accessories on an isolated session bus. [Windows form tests](windows/tests/PairWindowTests.cs) substitute a simulated radio and exercise selection, removal, PIN entry, cancellation and completion. The Windows CI job checks the native device selectors and [opens the synthetic hives](windows/tests/RegistryTests.cs) using [RegLoadAppKeyW](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regloadappkeyw) with a private handle. These checks cannot establish hardware interoperability.

The [CLI check](scripts/check-cli.sh) exercises the release commands, JSON output and file export. It also drives interactive sessions through a pseudo-terminal using util-linux `script`. One exports saved settings and a filtered device, imports edits to both OS records, then restores the comparison. With the companion bundled, one session queues 13 changes across both systems, including an address match, opposite sync directions, additions, removals, edits and a file export. The check verifies that device numbers still identify the same records after the list changes order. Undo restores the original comparison and leaves the exported file intact.

The [desktop test](scripts/check-ui.sh) uses Python 3, Xvfb, xauth, xdotool, ImageMagick and Tesseract with English data. It checks opening and detaching a configuration file in the release window, then launches the test executable for device interactions. It tests appearance, motion, read-only drives, search, breadcrumb navigation, draft protection, both halves of the direction switch, the keycaps, drag and drop, folding and keyboard focus. It also verifies the queue before confirmation, tab changes, cancellation, edits on new and existing devices, linked settings, both sync directions, additions, removals, address corrections, configuration export and import, a pairing key edit, an export with keys, masked passkey entry and byte-for-byte undo.

Run `./scripts/capture.sh` to build the desktop tests and record the README screenshots, videos and GIF. Recording additionally uses FFmpeg with libx264 and xsetroot. Both scripts create private X displays. For floating-window captures with the desktop visible through the hinges, install xfwm4, xprop and hsetroot and run `BKS_CAPTURE_WM=xfwm4 ./scripts/capture.sh`. The default run captures the solid surround. To refresh the simulated Windows form screenshots, run `BKS_CAPTURE="$PWD/docs/media/windows.png" BKS_REVIEW_CAPTURE="$PWD/docs/media/windows-review.png" BKS_PIN_CAPTURE="$PWD/docs/media/windows-pin.png" ./scripts/build-windows.sh --test`.

For an independent Wayland check, run [`./scripts/check-wayland.sh`](scripts/check-wayland.sh) as a regular user with Sway, wtype, grim, ImageMagick and Python 3 installed. It starts a private headless compositor at 150% scale, checks the visible position and size through four fold cycles, activates a folded breadcrumb from the keyboard and verifies that folding leaves a tiled window alone.

### Virtual drive test

[Run the optional drive test](scripts/check-drives.sh) with `./scripts/check-drives.sh` in a Debian 12 x86-64 build environment with current APT indexes, `curl`, `ca-certificates`, `dbus-bin`, `qemu-system-x86`, `cpio`, `kmod`, `python3`, `binutils`, `gzip` and `xz-utils`. It downloads a guest kernel, storage stack and the checksum-pinned [cryptsetup compatibility fixture](https://gitlab.com/cryptsetup/cryptsetup/-/blob/master/tests/bitlk-compat-test) into a temporary directory. No host disk or host system bus is passed to QEMU. The guest has no network.

The [test](src/discovery/volume/tests.rs) runs against real UDisks2, two disposable disk snapshots and synthetic SYSTEM files. It checks both read-only and writable NTFS, a mismatched disk identity, cancellation, password and recovery-key unlock, refusal to borrow existing mounts or mappings, and release and relocking. This path passed on Debian 12 with UDisks 2.9.4 and NTFS-3G, and in a separate Manjaro guest with UDisks 2.12.0 and the kernel ntfs3 driver. A separate graphical VM test of the release app verified that one polkit approval covers opening the drive and comparing pairings. The README recording uses a simulated drive and masked input.

### Virtual radio test

[The optional radio test](scripts/check-radios.sh) uses separate diskless QEMU guests for Classic and LE. Each guest pairs two BlueZ virtual controllers, stops the daemon and destroys both radios. The [test worker](src/engine/manage_tests.rs) imports one pairing into an empty Windows controller record, removes its Linux source and recreates it from that hive. It corrects the saved address on both sides, verifies that undo restored the original files byte for byte, edits both display names and restores them from a settings export. Fresh virtual controllers then start with new pairing disabled. The test requires both bonds on D-Bus and three received frames on an L2CAP channel requesting encryption. The guest has no host controller, disk or network access.

On Debian 12 x86-64, install `bluez`, `bluez-test-tools`, `busybox-static`, `qemu-system-x86`, `dbus-bin`, `dbus-daemon`, `kmod`, `cpio`, `gzip`, `binutils` and `python3`. Use a directory containing a single extracted Debian kernel image and the corresponding module tree. For compressed modules, install the corresponding decoder (`xz`, `zstd` or `gzip`). Generate module dependencies in the extracted directory, then run the test as a regular user.

```sh
dpkg-deb -x /path/to/linux-image-6.1.x-amd64.deb target/guest
depmod -b "$PWD/target/guest" "$(basename target/guest/lib/modules/*)"
./scripts/check-radios.sh target/guest
```

Set `BKS_BLUETOOTHD` and `BKS_BTVIRT` to matching BlueZ executables to test another version. `BKS_BUSYBOX` can point to an extracted static BusyBox binary for the guest. Both reconnect paths ran against BlueZ 5.66 and 5.88 on Linux 6.1. The extended tests with manual address changes, undo and configuration restore passed for Classic and LE with BlueZ 5.88 on Linux 7.3.9. Separate startup tests on BlueZ 5.66 and 5.88 loaded synthetic Classic, LE and dual-mode records as paired and bonded with trust disabled. Virtual radios do not model every peripheral, driver or firmware.

### Packaging

[Packaging](scripts/package.sh) creates a portable archive and architecture-specific SHA-256 checksums in `target/packages`. Pass `--native` with [nFPM](https://nfpm.goreleaser.com/) installed to also build Debian, RPM and Arch packages. [Package checks](scripts/check-packages.sh) extract each package, compare the installed files, and exercise installation and removal in a temporary home. They require dpkg-deb, bsdtar and desktop-file-validate. The [workflow](.github/workflows/build.yml) builds on Debian 12 for x86-64 and ARM64. A matching version tag creates a draft release.

For a cross-build, set `CARGO_TARGET_DIR` for the packaging and verification scripts to the directory containing `release/`, such as `target/aarch64-unknown-linux-gnu`. The scripts read the ELF architecture with `readelf`. To run a foreign binary, install the target's runtime libraries and the matching QEMU user emulator, such as `qemu-aarch64`.
