# Bluetooth on a dual-boot PC

**Keep the pairing from the system where the device last worked.** When both
systems share a Bluetooth adapter, pairing again can [replace the bond the
accessory remembers](https://wiki.archlinux.org/title/Bluetooth_mouse#Mouse_pairing_and_dual_boot).
For a fresh setup, pair on one system and use **Add** on the other. Keep the same adapter and accessory channel. If you need to [pair on both systems](https://wiki.archlinux.org/title/Bluetooth#Dual_boot_pairing), pair in Windows last, test the device there and restart into Linux.

## When a device is missing or looks different

| What you see | What to check |
| --- | --- |
| A device appears on only one side | Choose **Add to Linux** or **Add to Windows** on its row. Check for a [saved bond](https://github.com/bluez/bluez/blob/master/doc/org.bluez.Device.rst#boolean-bonded-readonly) on Linux. A nearby device can appear in discovery without one. |
| Windows cannot find it | Put it in pairing mode. On Windows 11 24H2 and later, choose **Show all devices** in **Add a device**. Earlier Windows 11 releases have [different discovery settings](https://learn.microsoft.com/en-us/windows-hardware/design/accessory-guidelines/bluetooth-accessory-guidelines/bluetooth-accessory-guidelines-pairing-bonding-connecting#add-device-discoverability-filtering). |
| Names match but addresses differ | Two mice may share a name. Low Energy (LE) privacy can change the address seen during discovery. Check the [identity recorded after pairing](https://github.com/bluez/bluez/blob/master/doc/org.bluez.Device.rst#string-addresstype-readonly). Skip uncertain matches. |
| A mouse has several channels | Check the channel number and whether you used Bluetooth or a USB receiver. For example, [Logitech’s MX Master 3S](https://support.logi.com/hc/en-hk/articles/5218056588311-Getting-Started-MX-Master-3S) supports three channels and two connection methods. Separate channels can avoid the need to sync. |
| A headset shows only Classic or only LE | A dual-mode device can bond on just one transport. Some headsets use unbonded LE features alongside Classic audio. [Microsoft describes both cases](https://learn.microsoft.com/en-us/windows-hardware/design/accessory-guidelines/bluetooth-accessory-guidelines/bluetooth-accessory-guidelines-pairing-bonding-connecting#pairing-and-bonding-guidance-for-dual-mode-accessories). |
| Pairings agree but LE Audio is missing | Check **Settings → Bluetooth & devices → Devices → Use LE Audio when available**. Windows also needs compatible radio and audio drivers, hardware and a compatible headset. [Check LE Audio support](https://support.microsoft.com/en-us/windows/hardware/bluetooth/check-if-a-windows-11-device-supports-bluetooth-low-energy-audio). |

## Why a device may have several addresses

The [Bluetooth SIG describes resolvable private addresses](https://www.bluetooth.com/blog/enhancing-device-privacy-and-energy-efficiency-with-bluetooth-randomized-rpa-updates/) that change during advertising. [BlueZ’s Device API](https://github.com/bluez/bluez/blob/5.88/doc/org.bluez.Device.rst) distinguishes the address seen during discovery from the identity known after pairing. Comparing saved identities is more reliable than treating a recent scan result as the device’s permanent address.

The [matcher](../src/engine/bond.rs) uses three levels of evidence.

1. **Same adapter and saved address.** Compare the available Classic and LE records. The queue starts empty. **Select all** queues eligible exact matches that need syncing. An address match does not override a security or transport conflict.
2. **Different saved static LE addresses, shared identity.** Compare the saved peer identity resolving keys, accounting for the two byte orders seen in storage. Suggest a match for confirmation. Suppress weaker name suggestions involving either endpoint.
3. **Different saved static LE addresses, same name.** Show a suggestion, never preselect it. Names can be reused across products and channels. Check the physical accessory and the last working OS. Use **Different devices** if you are unsure.

For different addresses the devices must be on the same adapter, both LE-only, with the static-random bit pattern and a saved random Linux address. A Windows record marked public is ineligible. The app never tries to track or resolve rotating broadcasts itself. A changed adapter, a device using an unrelated channel, or unrelated names and identities may leave two one-sided entries.

Confirming a changed address can move the existing Linux device directory to the Windows address. This preserves the saved record and refuses to overwrite a conflicting device or destination cache. These match suggestions move Linux records only. If a new pairing changed the accessory’s identity in Linux, establish a fresh association in Windows and return to Linux for the final comparison.

## How a missing device is added

The app first looks for a usable pairing on the other OS and the same registered adapter on both sides. You can import Classic, Low Energy or a device with both transports. Import needs a stable peer address, known LE address type and complete pairing data. An existing bond, duplicate identity, blocked Linux device or incompatible address type stops the add. Check the suggested match first if an address has changed.

**Windows to Linux.** BlueZ [loads devices from storage](https://github.com/bluez/bluez/blob/5.88/src/adapter.c#L5021-L5058) and [reads device metadata](https://github.com/bluez/bluez/blob/5.88/src/device.c#L4212-L4284) at startup. Direct creation is possible. BlueZ [discourages editing its private storage](https://github.com/bluez/bluez/blob/5.88/doc/settings-storage.txt), so the app stops the service for the change and checks the saved result before resuming it. On a running desktop it asks BlueZ to confirm **Bonded** on the right adapter. That check needs no live discovery or pairing prompt. A missing confirmation is shown as a warning.

A fresh Linux record starts untrusted unless you explicitly change that setting. A compatible unpaired record can keep its existing alias, trust and other local preferences. Linux discovers the actual services when the device connects. The Windows Classic value lacks the original negotiated [HCI key type](https://github.com/bluez/bluez/blob/5.88/doc/mgmt-protocol.rst#load-link-keys) and PIN length. The app uses unauthenticated combination type 4 and a zero PIN length. For LE, [requested protection](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core-60/out/en/host/security-manager-specification.html) alone cannot establish that authentication occurred. The importer only carries an explicit authentication flag. It infers Secure Connections from full-length LE material with zero diversifier and random fields. A device that needs stronger guarantees may still require native pairing.

**Linux to Windows.** This is experimental. The app adds the missing pairing to the matching controller in the active Windows SYSTEM hive and fills in missing display metadata when possible. It leaves the controller’s own identity and other devices alone. The [Windows driver stack](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/using-the-bluetooth-driver-stack) handles enumeration and profile drivers at boot. Microsoft [reserves the Enum registry tree](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/hklm-system-currentcontrolset-enum-registry-tree) for the OS. Microsoft’s [factory pre-pairing](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/bluetooth-prepairing) requires manufacturer support. The app cannot install drivers or guarantee a functioning Windows association from the offline file alone.

## Device settings

[BlueZ’s device API](https://github.com/bluez/bluez/blob/master/doc/org.bluez.Device.rst) describes the local alias, trust, blocking, wake and preferred connection controls. The app edits the corresponding [stored properties](https://github.com/bluez/bluez/blob/master/doc/settings-storage.txt) while Bluetooth is paused. The installed [BlueZ version](https://github.com/bluez/bluez/blob/master/src/device.c) and hardware determine whether a setting takes effect. For example, enabling wake cannot add missing controller support.

The Linux editor also supports device class, LE appearance, cached name and hardware IDs. With **Last used**, you can choose which transport BlueZ should remember until the next connection. BlueZ stores [the preference and the remembered transport separately](https://github.com/bluez/bluez/blob/master/doc/settings-storage.txt). The icon override affects this app. [BlueZ derives the system icon from device class or appearance](https://github.com/bluez/bluez/blob/master/src/device.c#L1106-L1116). For LE, [BlueZ](https://github.com/bluez/bluez/blob/master/src/adapter.c) stores minimum and maximum connection intervals, peripheral latency and supervision timeout together. The app checks the [Linux controller constraints](https://github.com/torvalds/linux/blob/master/include/net/bluetooth/hci_core.h) and displays the interval and timeout in milliseconds. A device can renegotiate these values.

Windows offers cached name, LE name, friendly name, class and LE appearance where applicable. The cache is shared by address. The editor blocks ambiguous multi-adapter ownership and unsupported encodings. Display metadata can be replaced during discovery. A cache edit does not install a driver or change the accessory itself.

**Address corrections** are separate from match suggestions. Use **Device address** to correct a known error on either OS. The app moves the saved peer record and checks for occupied destinations. Windows uses an address-based cache shared across controllers. A conflicting cache or another controller using that address can block the edit. **LE address type** accepts public and static random identities. Leave these settings alone if you only have a temporary scan address. A mistake can prevent reconnection. The adapter and accessory hardware addresses stay unchanged.

The [command guide](cli.md#edit-advanced-settings) lists the accepted values. A new destination can be configured in the same queue as its addition. Existing preferences on each side stay independent. See [Export and import](cli.md#export-and-import) for the configuration file format.

## Removing a saved pairing

Use the trash icon on either or both device cards. Use **Keep** to cancel a pending removal. **Done** returns to the list. Both additions and removals keep their destinations when you switch sync direction or press a keycap. Check the full queue in **Review**, then choose **Apply changes**.

- On Linux the backup includes the device’s settings, attributes and notification subscriptions when present. Unexpected files or unsafe permissions stop removal. A discovery cache can outlive the pairing.
- On Windows the app removes the selected adapter’s pairing records. It leaves the shared device cache, installed drivers and other adapters alone. A name can remain visible in Settings.
- The app cannot reset the accessory itself. Undo restores the last batch while the saved state still matches. It cannot undo pairing performed through OS settings.

## When native pairing is needed

Choose **Pair manually** if import is unavailable or the device will not reconnect. On Linux the app asks [BlueZ to start discovery](https://github.com/bluez/bluez/blob/5.88/doc/org.bluez.Adapter.rst) on the matching powered adapter. It lists unpaired, unblocked devices seen during the search. The user queues a nearby accessory. After Apply the app scans again and checks the selection before calling [Device1.Pair](https://man.archlinux.org/man/org.bluez.Device.5.en) and normally leaves confirmation to the desktop Bluetooth agent. On success the app rereads the saved records. Test the connection before queuing a separate update to Windows. Without a desktop agent, pair using system settings and refresh.

The [Windows companion](../windows/Radio.cs) is a portable .NET Framework 4.8 desktop app for modern Windows 10 and 11. It requests unpaired [Classic](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth.bluetoothdevice.getdeviceselectorfrompairingstate) and [LE](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth.bluetoothledevice.getdeviceselectorfrompairingstate) endpoints separately. It follows [pairability updates](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/device-information-properties) and normally uses [Windows basic pairing](https://learn.microsoft.com/en-us/windows/uwp/devices-sensors/pair-devices) after you review the chosen accessory and select **Apply pairing**. A dual-mode device may appear more than once. Use the same transport, Bluetooth adapter and accessory channel on both systems.

Enable **Enter PIN in Keyway** only if you expect to type a code. On Linux a temporary [BlueZ agent](https://bluez.readthedocs.io/en/latest/agent-api/) accepts a single PIN or numeric passkey request from the selected device. The Windows app handles a [ProvidePin request](https://learn.microsoft.com/en-us/uwp/api/windows.devices.enumeration.devicepairingkinds?view=winrt-26100) during custom pairing. For other pairing methods, leave the switch off. Canceling the prompt stops that attempt. A new code request requires live pairing with an unpaired accessory. There is no reusable PIN in a saved pairing to edit. Use the accessory’s controls or manufacturer instructions for a fixed code.

No saved pairing, names, device addresses or startup script accompany the executable. You can always use **Settings → Bluetooth & devices → Add device** instead. Once the device works, choose Restart and return to Linux. Keep the new Windows record. Undo covers the later sync only. The accessory and OS keep the new association.

## Before changing a pairing

- **Choose Restart in Windows** and select Linux in the boot menu. A normal shutdown can use [Fast Startup](https://learn.microsoft.com/en-us/windows/win32/power/system-power-states#fast-startup-reduced-hibernation-file). If Windows was hibernated, resume it and restart cleanly. Never force a [dirty NTFS volume](https://docs.kernel.org/filesystems/ntfs3.html) writable.
- **Choose drive access.** The app asks [UDisks2](https://storaged.org/doc/udisks2-api/latest/mount_options.html) for a read-only mount first. Write access is on by default. After checking the shutdown header and registry, the app releases its own mount and requests write access. If the driver or desktop policy refuses, the app tries read-only access again. It leaves an existing mount in its original mode. Turn off **Allow Windows changes** to keep Windows read-only. A blank hibernation header alone cannot guarantee a clean shutdown.
- **Unlock BitLocker in the app.** Windows 11 24H2 expanded eligibility for [automatic device encryption](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/oem-bitlocker). Choose **Unlock & compare** and approve Linux access once. Enter your drive password or 48-digit recovery key. If Windows normally uses the TPM, you may need the [recovery key](https://support.microsoft.com/en-us/windows/security/encryption/find-your-bitlocker-recovery-key). The app cannot recreate a missing key. The account links open in your default browser.
- **If drive support is missing**, check that UDisks2 has its crypto plugin and that Linux can mount NTFS. Automatic opening needs a kernel with `openat2` and mount IDs. For older systems or a mount managed by `/etc/fstab`, open the drive in your disk manager and refresh the list, or select its Windows folder. An already unlocked NTFS volume appears directly. The app only requests [locking](https://storaged.org/doc/udisks2-api/latest/gdbus-org.freedesktop.UDisks2.Encrypted.html) for mappings it created. It never forces a busy drive closed.
- **Have a wired input device handy.** Stopping Bluetooth disconnects keyboards, mice and audio. [BlueZ loads device records at initialization and writes changes immediately](https://github.com/bluez/bluez/blob/master/doc/settings-storage.txt). Editing live records risks losing changes.

## Storage details for maintainers

Windows keeps the active control set number in [`Select\Current`](https://learn.microsoft.com/en-us/troubleshoot/azure/virtual-machines/windows/troubleshoot-windows-stop-error).
Use it consistently for names and pairings. [Registry hives can have transaction logs](https://learn.microsoft.com/en-us/windows/win32/sysinfo/registry-hives).
Let Windows recover an inconsistent hive. Microsoft documents the [Bluetooth driver stack](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/bluetooth-driver-stack),
but the offline bond layout used by [dual-boot tools](https://github.com/Dm1stry/bt-dualboot-sync#how-it-works)
is an implementation detail. Do not infer missing records from advertised device capabilities.

BlueZ separates Classic link keys from LE long-term keys. For LE, [BlueZ 5.88 writes](https://github.com/bluez/bluez/blob/5.88/src/adapter.c#L8746-L8789)
`LongTermKey` for central mode. For peripheral mode it writes both
`PeripheralLongTermKey` and the legacy `SlaveLongTermKey`.
[The reader prefers the newer spelling](https://github.com/bluez/bluez/blob/5.88/src/adapter.c#L3976-L4029).
The two spellings are aliases. Legacy LE keys are role-specific. Secure Connections uses a shared key that [Linux accepts for either role](https://github.com/torvalds/linux/blob/master/net/bluetooth/hci_core.c#L1088-L1114). Some systems store it solely in the peripheral groups, even on the central. Windows import accepts this case when the Secure Connections fields agree. Conflicting keys still block the change.

Despite its name, the LE field `Authenticated` stores a numeric
[management key type](https://github.com/bluez/bluez/blob/master/doc/mgmt-protocol.rst#new-long-term-key).
Values 0 and 1 identify legacy bonds, while 2 and 3 identify Secure Connections.
Reducing the field to a boolean loses that distinction. BlueZ also accepts
an unsigned 64-bit decimal `Rand` or a legacy little-endian hexadecimal byte
sequence. Preserve unrelated settings, including trust, signing counters,
controller identity and service caches.

BlueZ [persists public and static random addresses](https://github.com/bluez/bluez/blob/5.88/src/adapter.c#L8815-L8839). The matcher reads the resulting records and never derives a device identity from a scan alone.
