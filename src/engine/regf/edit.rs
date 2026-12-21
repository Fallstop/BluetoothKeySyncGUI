//! A bounded editor for the small lists beneath Bluetooth Parameters.
//! Operates only on a private, validated snapshot. Never grows a hive,
//! relocates existing keys or touches the header, log files or Enum tree.
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

use super::{CORRUPT, Hive, Key, MAX_ENTRIES, PAGE, dword, offsets, word};

const NONE: u32 = u32::MAX;
const UNSUPPORTED: &str = "This Windows Bluetooth registry layout cannot be edited safely.";
const SPACE: &str = "The Windows registry has too little free space for this change.";
const EXISTS: &str = "Windows already has data at this address. Compare again.";

pub(in crate::engine) struct Field<'a> {
    name: &'a str,
    kind: u32,
    data: Zeroizing<Vec<u8>>,
}

impl<'a> Field<'a> {
    pub(in crate::engine) fn binary(name: &'a str, data: &[u8]) -> Self {
        Self { name, kind: 3, data: Zeroizing::new(data.to_vec()) }
    }

    pub(in crate::engine) fn wide(name: &'a str, text: &str, kind: u32) -> Result<Self> {
        ensure!(matches!(kind, 1..=3), UNSUPPORTED);
        let bytes = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        Ok(Self { name, kind, data: Zeroizing::new(bytes) })
    }

    pub(in crate::engine) fn number(name: &'a str, number: u32) -> Self {
        Self { name, kind: 4, data: Zeroizing::new(number.to_le_bytes().to_vec()) }
    }

    pub(in crate::engine) fn large(name: &'a str, number: u64) -> Self {
        Self { name, kind: 11, data: Zeroizing::new(number.to_le_bytes().to_vec()) }
    }
}

pub(in crate::engine) struct Editor<'a> {
    bins: &'a mut [u8],
    root: u32,
    allocated: Vec<u8>,
    free: BTreeMap<u32, usize>,
}

enum ChildChange<'a> {
    Add,
    Remove,
    Rename(&'a str),
}

// Both address labels have exactly twelve ASCII characters. Retain the
// existing cell, encoding, descriptor, descendants and value payloads.
fn replace_label(bytes: &mut [u8], name: &str) -> Result<()> {
    ensure!(name.len() == 12 && name.bytes().all(|c| c.is_ascii_hexdigit()), UNSUPPORTED);
    match bytes.len() {
        12 => bytes.copy_from_slice(name.as_bytes()),
        24 => {
            for (word, c) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(name.bytes()) {
                *word = [c, 0];
            }
        }
        _ => anyhow::bail!(UNSUPPORTED),
    }
    Ok(())
}

fn put(data: &mut [u8], pos: usize, value: u32) {
    data[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
}

fn put16(data: &mut [u8], pos: usize, value: u16) {
    data[pos..pos + 2].copy_from_slice(&value.to_le_bytes());
}

fn touch(nk: &mut [u8]) {
    // NT FILETIME, in 100 ns intervals since 1601.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let stamp = 116_444_736_000_000_000 + (now.as_nanos() / 100) as u64;
    nk[4..12].copy_from_slice(&stamp.to_le_bytes());
}

// The read API checks cell boundaries, signatures, parent links and duplicates.
// Snapshot the offsets we need before releasing the immutable borrow.
fn value_list(key: Key<'_>) -> Result<(u32, Vec<u32>)> {
    let count = dword(key.node, 36)? as usize;
    if count == 0 {
        return Ok((NONE, vec![]));
    }
    let list = dword(key.node, 40)?;
    let items = offsets(key.hive.cell(list)?, count, 4)?.collect();
    Ok((list, items))
}

impl<'a> Editor<'a> {
    pub(in crate::engine) fn new(bytes: &'a mut [u8]) -> Result<Self> {
        let verified = Hive::parse(bytes)?;
        ensure!(dword(bytes, 24)? >= 5, UNSUPPORTED);
        let mut free = BTreeMap::new();
        let mut bin = 0;
        let bins = verified.bins;
        // Hive::parse has already walked every bin and checked all cell sizes.
        while bin < bins.len() {
            let mut pos = bin + 32;
            bin += dword(bins, bin + 8)? as usize;
            while pos < bin {
                let size = dword(bins, pos)? as i32;
                if size > 0 {
                    free.insert(pos as u32, size as usize);
                }
                pos += size.unsigned_abs() as usize;
            }
        }
        let root = verified.root;
        let allocated = verified.allocated.into_owned();
        Ok(Self { bins: &mut bytes[PAGE..PAGE + bin], root, allocated, free })
    }

    pub(in crate::engine) fn view(&self) -> Hive<'_> {
        Hive { bins: self.bins, root: self.root, allocated: Cow::Borrowed(&self.allocated) }
    }

    fn payload(&mut self, offset: u32) -> Result<&mut [u8]> {
        let size = self.view().cell(offset)?.len();
        let start = offset as usize + 4;
        Ok(&mut self.bins[start..start + size])
    }

    fn key_mut(&mut self, offset: u32) -> Result<&mut [u8]> {
        self.view().key(offset)?;
        let nk = self.payload(offset)?;
        touch(nk);
        Ok(nk)
    }

    fn allocate(&mut self, len: usize) -> Result<u32> {
        ensure!((1..=16344).contains(&len), UNSUPPORTED);
        let size = (len + 4).next_multiple_of(8);
        let (&offset, &available) =
            self.free.iter().filter(|(_, n)| **n >= size).min_by_key(|(_, n)| **n).context(SPACE)?;
        self.free.remove(&offset);
        let pos = offset as usize;
        let leftover = available - size;
        let used = if leftover >= 8 {
            self.free.insert(offset + size as u32, leftover);
            put(self.bins, pos + size, leftover as u32);
            size
        } else {
            available
        };
        put(self.bins, pos, (-(used as i32)) as u32);
        self.bins[pos + 4..pos + used].fill(0);
        self.allocated[pos / 64] |= 1 << (pos / 8 % 8);
        Ok(offset)
    }

    fn release(&mut self, offset: u32) -> Result<()> {
        ensure!(offset != self.root, CORRUPT);
        let mut size = self.view().cell(offset)?.len() + 4;
        let pos = offset as usize;
        self.allocated[pos / 64] &= !(1 << (pos / 8 % 8));
        self.bins[pos..pos + size].fill(0);
        // A bin header is never a cell, so contiguous ranges share one bin.
        if let Some(next) = self.free.remove(&(offset + size as u32)) {
            size += next;
        }
        let mut start = offset;
        if let Some((&previous, &length)) = self.free.range(..offset).next_back()
            && previous + length as u32 == offset
        {
            self.free.remove(&previous);
            start = previous;
            size += length;
        }
        self.free.insert(start, size);
        put(self.bins, start as usize, size as u32);
        Ok(())
    }

    fn replace_list(&mut self, old: u32, bytes: &[u8]) -> Result<u32> {
        if old != NONE {
            if !bytes.is_empty() && self.view().cell(old)?.len() >= bytes.len() {
                let list = self.payload(old)?;
                list.fill(0);
                list[..bytes.len()].copy_from_slice(bytes);
                return Ok(old);
            }
            self.release(old)?;
        }
        if bytes.is_empty() {
            return Ok(NONE);
        }
        let offset = self.allocate(bytes.len())?;
        self.payload(offset)?[..bytes.len()].copy_from_slice(bytes);
        Ok(offset)
    }

    fn value(&mut self, field: &Field<'_>) -> Result<u32> {
        let name = field.name.as_bytes();
        ensure!(name.is_ascii() && (1..=64).contains(&name.len()), UNSUPPORTED);
        let len = field.data.len();
        let data = if len <= 4 {
            None
        } else {
            let off = self.allocate(len)?;
            self.payload(off)?[..len].copy_from_slice(&field.data);
            Some(off)
        };
        let off = self.allocate(20 + name.len())?;
        let cell = self.payload(off)?;
        cell[..2].copy_from_slice(b"vk");
        put16(cell, 2, name.len() as u16);
        if let Some(data) = data {
            put(cell, 4, len as u32);
            put(cell, 8, data);
        } else {
            put(cell, 4, len as u32 | 0x8000_0000);
            cell[8..8 + len].copy_from_slice(&field.data);
        }
        put(cell, 12, field.kind);
        put16(cell, 16, 1);
        cell[20..20 + name.len()].copy_from_slice(name);
        Ok(off)
    }

    fn release_value(&mut self, off: u32) -> Result<()> {
        let hive = self.view();
        let vk = hive.cell(off)?;
        ensure!(vk.starts_with(b"vk") && vk.len() >= 20, CORRUPT);
        let size = dword(vk, 4)?;
        if size > 0 && size < 0x8000_0000 {
            ensure!(size <= 16344, UNSUPPORTED);
            self.release(dword(vk, 8)?)?;
        }
        self.release(off)
    }

    /// Preserve all unrelated vk cells and their relative order.
    pub(in crate::engine) fn values(
        &mut self,
        path: &str,
        add: &[Field<'_>],
        remove: Option<&str>,
    ) -> Result<()> {
        let hive = self.view();
        let key = hive.open(path)?.context(UNSUPPORTED)?;
        let nk = key.offset;
        let (old, mut list) = value_list(key)?;
        let values = key.values()?;
        let mut max_name = 0;
        let mut max_data = 0;
        let mut names = BTreeSet::new();
        let mut victim = None;
        for (i, value) in values.iter().enumerate() {
            if remove.is_some_and(|s| s.eq_ignore_ascii_case(&value.name)) {
                victim = Some(i);
                continue;
            }
            names.insert(value.name.to_uppercase());
            max_name = max_name.max(value.name.encode_utf16().count() * 2);
            max_data = max_data.max(value.data.len());
        }
        ensure!(remove.is_some() == victim.is_some(), CORRUPT);
        if let Some(index) = victim {
            self.release_value(list.remove(index))?;
        }
        for field in add {
            ensure!(names.insert(field.name.to_uppercase()), EXISTS);
            max_name = max_name.max(field.name.len() * 2);
            max_data = max_data.max(field.data.len());
            list.push(self.value(field)?);
        }
        ensure!(list.len() <= MAX_ENTRIES, UNSUPPORTED);
        let bytes: Vec<u8> = list.iter().flat_map(|v| v.to_le_bytes()).collect();
        let offset = self.replace_list(old, &bytes)?;
        let key = self.key_mut(nk)?;
        put(key, 36, list.len() as u32);
        put(key, 40, offset);
        put(key, 60, max_name as u32);
        put(key, 64, max_data as u32);
        Ok(())
    }

    fn change_security(&mut self, security: u32, add: bool) -> Result<()> {
        let sk = self.payload(security)?;
        ensure!(
            sk.starts_with(b"sk") && sk.len() >= 20 && dword(sk, 16)? as usize <= sk.len() - 20,
            CORRUPT
        );
        let count = dword(sk, 12)?;
        ensure!(count != 0, CORRUPT);
        if add {
            put(sk, 12, count.checked_add(1).context(CORRUPT)?);
        } else if count > 1 {
            put(sk, 12, count - 1);
        } else {
            // Unique descriptors are uncommon for Bluetooth records. Do not
            // rewrite the shared hive security chain for an unusual ACL.
            anyhow::bail!(UNSUPPORTED);
        }
        Ok(())
    }

    fn new_key(&mut self, parent: u32, name: &str) -> Result<u32> {
        let security = dword(self.view().key(parent)?.node, 44)?;
        self.change_security(security, true)?;
        let off = self.allocate(76 + name.len())?;
        let key = self.payload(off)?;
        key[..2].copy_from_slice(b"nk");
        put16(key, 2, 0x20);
        touch(key);
        put(key, 16, parent);
        for pos in [28, 32, 40, 48] {
            put(key, pos, NONE);
        }
        put(key, 44, security);
        put16(key, 72, name.len() as u16);
        key[76..76 + name.len()].copy_from_slice(name.as_bytes());
        Ok(off)
    }

    fn release_leaf(&mut self, off: u32) -> Result<()> {
        let hive = self.view();
        let key = hive.key(off)?;
        ensure!(
            dword(key.node, 20)? == 0
                && dword(key.node, 24)? == 0
                && word(key.node, 74)? == 0
                && word(key.node, 2)? & 0x1f == 0,
            UNSUPPORTED
        );
        let security = dword(key.node, 44)?;
        key.values()?;
        let (list, values) = value_list(key)?;
        for value in values {
            self.release_value(value)?;
        }
        if list != NONE {
            self.release(list)?;
        }
        self.change_security(security, false)?;
        self.release(off)
    }

    pub(in crate::engine) fn child(&mut self, path: &str, name: &str, add: bool) -> Result<()> {
        ensure!(
            (name.len() == 12 && name.bytes().all(|b| b.is_ascii_hexdigit()))
                || (name == "Devices" && add && path.ends_with(r"\BTHPORT\Parameters")),
            UNSUPPORTED
        );
        self.change_child(path, name, if add { ChildChange::Add } else { ChildChange::Remove })
    }

    pub(in crate::engine) fn rename_address(
        &mut self,
        path: &str,
        from: crate::Address,
        to: crate::Address,
        value: bool,
    ) -> Result<()> {
        let old = from.compact();
        let new = to.compact();
        if !value {
            return self.change_child(path, &old, ChildChange::Rename(&new));
        }
        let hive = self.view();
        let key = hive.open(path)?.context(UNSUPPORTED)?;
        let values = key.values()?;
        ensure!(!values.iter().any(|v| v.name.eq_ignore_ascii_case(&new)), EXISTS);
        let i = values.iter().position(|v| v.name.eq_ignore_ascii_case(&old)).context(UNSUPPORTED)?;
        let (_, offsets) = value_list(key)?;
        self.key_mut(key.offset)?;
        let cell = self.payload(offsets[i])?;
        let len = word(cell, 2)? as usize;
        replace_label(cell.get_mut(20..20 + len).context(CORRUPT)?, &new)
    }

    /// Only small, flat indices of address-named children are rewritten.
    /// Preserve parent virtualization flags in the high half of MaxNameLen.
    fn change_child(&mut self, path: &str, name: &str, change: ChildChange<'_>) -> Result<()> {
        let hive = self.view();
        let parent = hive.open(path)?.context(UNSUPPORTED)?;
        let off = parent.offset;
        let children = parent.children()?;
        let old = if children.is_empty() {
            NONE
        } else {
            let offset = dword(parent.node, 28)?;
            ensure!(!hive.cell(offset)?.starts_with(b"ri"), UNSUPPORTED);
            offset
        };
        let mut index = BTreeMap::new();
        for key in children {
            let label = key.name()?;
            ensure!(
                label.is_ascii() && index.insert(label.to_ascii_uppercase(), key.offset).is_none(),
                UNSUPPORTED
            );
        }
        let label = name.to_ascii_uppercase();
        match change {
            ChildChange::Add => {
                ensure!(!index.contains_key(&label), EXISTS);
                index.insert(label, self.new_key(off, name)?);
            }
            ChildChange::Remove => {
                let victim = index.remove(&label).context(CORRUPT)?;
                self.release_leaf(victim)?;
            }
            ChildChange::Rename(new) => {
                let child = index.remove(&label).context(UNSUPPORTED)?;
                ensure!(index.insert(new.to_ascii_uppercase(), child).is_none(), EXISTS);
                let cell = self.key_mut(child)?;
                let len = word(cell, 72)? as usize;
                replace_label(cell.get_mut(76..76 + len).context(CORRUPT)?, new)?;
            }
        }
        ensure!(index.len() <= 500, UNSUPPORTED);
        let mut bytes = Vec::new();
        if !index.is_empty() {
            bytes.extend_from_slice(b"lh");
            bytes.extend_from_slice(&(index.len() as u16).to_le_bytes());
        }
        let mut max_len = 0;
        for (upper, offset) in &index {
            let hash = upper.bytes().fold(0u32, |n, b| n.wrapping_mul(37).wrapping_add(u32::from(b)));
            bytes.extend_from_slice(&offset.to_le_bytes());
            bytes.extend_from_slice(&hash.to_le_bytes());
            max_len = max_len.max(upper.len() * 2);
        }
        let slot = self.replace_list(old, &bytes)?;
        let key = self.key_mut(off)?;
        put(key, 20, index.len() as u32);
        put(key, 28, slot);
        put16(key, 52, max_len as u16);
        Ok(())
    }
}
