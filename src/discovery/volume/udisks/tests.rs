use super::*;

#[test]
fn unsupported_backends_do_not_keep_asking_for_a_key() {
    let failed = "org.freedesktop.UDisks2.Error.Failed";
    assert!(can_retry(failed, Some("Incorrect passphrase.")));
    // Unknown and translated messages can also mean rejected user input.
    assert!(can_retry(failed, None));
    for reason in ["BitLocker not supported", "Device-mapper target unavailable", "No such device"] {
        assert!(!can_retry(failed, Some(reason)));
    }
    assert!(!can_retry("org.freedesktop.UDisks2.Error.NotAuthorized", None));
    assert!(!can_retry("org.freedesktop.DBus.Error.UnknownInterface", None));
    assert!(matches!(options().get("auth.no_user_interaction"), Some(Value::Bool(true))));
}

#[test]
fn check_actual_mount_identity_and_flags() {
    let info = "31 1 0:1 / /media/Windows ro,nosuid,nodev,noexec,relatime - fuseblk /dev/vda ro";
    assert!(valid_mount(info, 31, false));
    assert!(!valid_mount(info, 32, false));
    assert!(!valid_mount(info, 31, true));
    for flag in ["ro", "nosuid", "nodev", "noexec"] {
        assert!(!valid_mount(&info.replace(flag, "other"), 31, false));
    }
    assert!(!valid_mount(&info.replace("fuseblk", "ext4"), 31, false));
    assert!(!valid_mount(&info.replace(" / ", " /somewhere "), 31, false));
    let ntfs = info.replace("fuseblk", "ntfs3").replace("ro,", "rw,");
    assert!(valid_mount(&ntfs, 31, true));
    assert!(!valid_mount(&ntfs, 31, false));
}
