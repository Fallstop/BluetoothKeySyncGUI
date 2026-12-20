use super::*;
use regf_rs::{Header, Hive as Builder, RegValue};

fn fixture() -> Vec<u8> {
    let mut builder = Builder::new_empty("Root");
    let path = r"Services\Écran\音";
    builder.create_key(path).unwrap();
    for (name, value) in [
        ("Word", RegValue::Dword(0xaabbccdd)),
        ("Large", RegValue::Qword(u64::MAX)),
        ("画像", RegValue::Binary((1..=16).collect())),
        ("", RegValue::None),
    ] {
        builder.set_value(path, name, value).unwrap();
    }
    builder.to_bytes()
}

fn set(bytes: &mut [u8], pos: usize, value: u32) {
    bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
}

fn payload(bytes: &[u8], reference: usize) -> usize {
    PAGE + dword(bytes, reference).unwrap() as usize + 4
}

#[test]
fn borrows_original_inline_and_external_bytes_at_absolute_offsets() {
    let mut bytes = fixture();
    let hive = Hive::parse(&bytes).unwrap();
    let root = hive.open("").unwrap().unwrap();
    assert_eq!(root.name().unwrap(), "Root");
    assert!(root.values().unwrap().is_empty());
    assert!(hive.open("Missing").unwrap().is_none());
    let key = hive.open(r"\sErViCeS\ÉCRAN\音").unwrap().unwrap();
    assert!(key.children().unwrap().is_empty());
    let values = key.values().unwrap();
    assert_eq!(values.len(), 4);
    assert_eq!(values[0].name, "Word");
    assert_eq!(values[0].kind, 4);
    assert_eq!(values[0].data, 0xaabbccdd_u32.to_le_bytes());
    assert_eq!(values[1].kind, 11);
    assert_eq!(values[1].data, u64::MAX.to_le_bytes());
    assert_eq!(values[2].kind, 3);
    assert_eq!(values[2].name, "画像");
    assert_eq!(values[2].data, (1..=16).collect::<Vec<_>>());
    assert!(values[3].name.is_empty() && values[3].data.is_empty());
    for value in &values {
        let slot = &bytes[value.offset..value.offset + value.data.len()];
        assert!(std::ptr::eq(slot, value.data));
    }

    let inline = values[0].offset;
    let external = values[2].offset;
    set(&mut bytes, inline, 42);
    bytes[external..external + 16].fill(9);
    let check = Builder::from_bytes(bytes).unwrap();
    let path = r"Services\Écran\音";
    assert_eq!(check.get_value(path, "Word").unwrap(), RegValue::Dword(42));
    assert_eq!(check.get_value(path, "画像").unwrap(), RegValue::Binary(vec![9; 16]));
}

#[test]
fn supports_multiple_bins_and_ignores_trailing_padding() {
    let mut builder = Builder::new_empty("Root");
    for i in 0..100 {
        builder.create_key(&format!("Child{i:02}")).unwrap();
    }
    let mut bytes = builder.to_bytes();
    assert!(bytes.len() > 2 * PAGE);
    bytes.extend([0xff; 1024]);
    let hive = Hive::parse(&bytes).unwrap();
    let root = hive.open("").unwrap().unwrap();
    assert_eq!(root.children().unwrap().len(), 100);
    assert!(root.child("child88").unwrap().is_some());
}

#[test]
fn accepts_li_lf_lh_and_one_level_of_ri() {
    let mut builder = Builder::new_empty("Root");
    let a = builder.create_key("A").unwrap().offset();
    let b = builder.create_key("B").unwrap().offset();
    let mut bytes = builder.to_bytes();
    let root = payload(&bytes, 36);
    let index = payload(&bytes, root + 28);
    for sig in [b"lf", b"lh", b"li"] {
        bytes[index..index + 2].copy_from_slice(sig);
        if sig == b"li" {
            set(&mut bytes, index + 8, b);
        }
        let hive = Hive::parse(&bytes).unwrap();
        assert!(hive.open("A").unwrap().is_some());
        assert!(hive.open("B").unwrap().is_some());
    }

    // A new bin holds two leaf cells and one free cell.
    let start = bytes.len();
    let len = dword(&bytes, 40).unwrap();
    bytes.resize(start + PAGE, 0);
    bytes[start..start + 4].copy_from_slice(b"hbin");
    set(&mut bytes, start + 4, len);
    set(&mut bytes, start + 8, PAGE as u32);
    set(&mut bytes, 40, len + PAGE as u32);
    let sum = Header::checksum(&bytes);
    set(&mut bytes, 508, sum);
    bytes[index..index + 2].copy_from_slice(b"ri");
    for (i, entry) in [a, b].into_iter().enumerate() {
        let cell = start + 32 + 16 * i;
        set(&mut bytes, cell, (-16i32) as u32);
        bytes[cell + 4..cell + 8].copy_from_slice(b"li\x01\x00");
        set(&mut bytes, cell + 8, entry);
        set(&mut bytes, index + 4 + 4 * i, (cell - PAGE) as u32);
    }
    set(&mut bytes, start + 64, PAGE as u32 - 64);
    let hive = Hive::parse(&bytes).unwrap();
    assert!(hive.open("A").unwrap().is_some());
    assert!(hive.open("B").unwrap().is_some());

    set(&mut bytes, index + 4, (index - PAGE - 4) as u32);
    assert!(Hive::parse(&bytes).unwrap().open("A").is_err());
}

#[test]
fn checks_header_and_truncation_before_navigation() {
    let mut bytes = fixture();
    for end in [0, 3, 12, 507, PAGE - 1, PAGE, bytes.len() - 1] {
        assert!(Hive::parse(&bytes[..end]).is_err());
    }
    bytes[508] ^= 1;
    assert!(Hive::parse(&bytes).is_err());
    for (pos, invalid) in
        [(0, 0), (20, 2), (24, 1), (28, 1), (32, 0), (40, u32::MAX), (36, 33), (44, 0)]
    {
        let mut damaged = bytes.clone();
        set(&mut damaged, pos, invalid);
        let sum = Header::checksum(&damaged);
        set(&mut damaged, 508, sum);
        assert!(Hive::parse(&damaged).is_err());
    }
    bytes[4] ^= 1;
    let sum = Header::checksum(&bytes);
    set(&mut bytes, 508, sum);
    let error = Hive::parse(&bytes).err().unwrap();
    assert!(error.to_string().contains("Restart Windows"));
}

#[test]
fn rejects_invalid_bins_free_cells_and_misaligned_references() {
    let bytes = fixture();
    let root = payload(&bytes, 36);
    let index = payload(&bytes, root + 28);
    let cell = root - 4;
    let size = (dword(&bytes, cell).unwrap() as i32).unsigned_abs();
    for (pos, value) in [
        (PAGE, 0),
        (PAGE + 4, 1),
        (PAGE + 8, 0),
        (PAGE + 8, 8192),
        (cell, 0),
        (cell, 9),
        (cell, size),
        (cell, i32::MIN as u32),
    ] {
        let mut damaged = bytes.clone();
        set(&mut damaged, pos, value);
        assert!(Hive::parse(&damaged).is_err());
    }
    for (pos, value) in [
        (root + 20, u32::MAX),
        (root + 20, 2),
        (root + 28, 1),
        (root + 28, u32::MAX),
        (index + 4, dword(&bytes, 36).unwrap()),
        (index + 4, 0),
        (payload(&bytes, index + 4) + 16, 0),
    ] {
        let mut damaged = bytes.clone();
        set(&mut damaged, pos, value);
        assert!(Hive::parse(&damaged).unwrap().open("Services").is_err());
    }
}

#[test]
fn rejects_oversized_aliasing_and_malformed_values() {
    let bytes = fixture();
    let path = r"Services\Écran\音";
    let node =
        PAGE + Builder::from_bytes(bytes.clone()).unwrap().open(path).unwrap().offset() as usize + 4;
    let list = payload(&bytes, node + 40);
    let inline = payload(&bytes, list);
    let external = payload(&bytes, list + 4);
    let unicode = payload(&bytes, list + 8);
    for (pos, invalid) in [
        (node + 36, u32::MAX),
        (node + 40, 0),
        (list, u32::MAX),
        (list, dword(&bytes, list + 4).unwrap()),
        (inline + 4, 0x80000005),
        (external + 4, 13),
        (external + 4, 16_345),
        (external + 8, dword(&bytes, 36).unwrap()),
        (external + 8, dword(&bytes, node + 16).unwrap()),
        (external + 8, dword(&bytes, node + 44).unwrap()),
        (external + 8, dword(&bytes, list).unwrap()),
        (external + 8, dword(&bytes, unicode + 8).unwrap()),
        (external + 8, dword(&bytes, unicode + 8).unwrap() + 8),
    ] {
        let mut damaged = bytes.clone();
        set(&mut damaged, pos, invalid);
        let hive = Hive::parse(&damaged).unwrap();
        assert!(hive.open(path).unwrap().unwrap().values().is_err());
    }
    let mut damaged = bytes;
    damaged[unicode + 2] = 3;
    let hive = Hive::parse(&damaged).unwrap();
    assert!(hive.open(path).unwrap().unwrap().values().is_err());
}

#[test]
fn supports_compressed_non_ascii_names_and_refuses_ambiguous_lookups() {
    let mut builder = Builder::new_empty("Root");
    let first = builder.create_key("A").unwrap().offset() as usize;
    let second = builder.create_key("B").unwrap().offset() as usize;
    let mut bytes = builder.to_bytes();
    bytes[PAGE + first + 4 + 76] = 0xc9;
    let hive = Hive::parse(&bytes).unwrap();
    assert_eq!(hive.open("é").unwrap().unwrap().name().unwrap(), "É");
    bytes[PAGE + second + 4 + 76] = 0xe9;
    assert!(Hive::parse(&bytes).unwrap().open("é").is_err());
}

#[test]
fn rejects_duplicate_value_names_and_unpaired_surrogates() {
    let mut builder = Builder::new_empty("Root");
    builder.set_value("", "Red", RegValue::Dword(0)).unwrap();
    builder.set_value("", "Tan", RegValue::Dword(0)).unwrap();
    let mut bytes = builder.to_bytes();
    let root = payload(&bytes, 36);
    let list = payload(&bytes, root + 40);
    let record = payload(&bytes, list + 4);
    bytes[record + 20..record + 23].copy_from_slice(b"red");
    assert!(Hive::parse(&bytes).unwrap().open("").unwrap().unwrap().values().is_err());

    bytes[record + 2] = 2;
    bytes[record + 16] = 0;
    bytes[record + 20..record + 22].copy_from_slice(&0xd800_u16.to_le_bytes());
    assert!(Hive::parse(&bytes).unwrap().open("").unwrap().unwrap().values().is_err());
}
