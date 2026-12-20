//! Borrow small values in a clean primary hive, retaining their exact byte ranges.
//! Layout: https://github.com/msuhanov/regf/blob/master/Windows%20registry%20file%20format%20specification.md

use anyhow::{Context, Result, ensure};
use std::{borrow::Cow, collections::HashSet};
mod edit;
pub(super) use edit::{Editor, Field};

const PAGE: usize = 4096;
const CORRUPT: &str =
    "The Windows registry is damaged or incomplete. Restart Windows, then choose Linux and try again.";
const MAX_ENTRIES: usize = 16_384;

pub(super) struct Hive<'a> {
    bins: &'a [u8],
    allocated: Cow<'a, [u8]>,
    root: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Key<'a> {
    hive: &'a Hive<'a>,
    offset: u32,
    node: &'a [u8],
}

pub(super) struct Value<'a> {
    pub(super) name: String,
    pub(super) kind: u32,
    pub(super) data: &'a [u8],
    pub(super) offset: usize,
}

fn word(buf: &[u8], pos: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(buf.get(pos..pos + 2).context(CORRUPT)?.try_into()?))
}

fn dword(buf: &[u8], pos: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(buf.get(pos..pos + 4).context(CORRUPT)?.try_into()?))
}

pub(super) fn header_length(bytes: &[u8]) -> Result<usize> {
    ensure!(bytes.starts_with(b"regf"), "Select the Windows SYSTEM registry file.");
    let header = bytes.get(..PAGE).context(CORRUPT)?;
    ensure!(
        dword(header, 20)? == 1
            && matches!(dword(header, 24)?, 3..=6)
            && dword(header, 28)? == 0
            && dword(header, 32)? == 1
            && matches!(dword(header, 44)?, 1 | 8),
        "Select a supported primary Windows SYSTEM registry file."
    );
    let checksum = header[..508]
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0, |sum, word| sum ^ u32::from_le_bytes(*word))
        .clamp(1, u32::MAX - 1);
    ensure!(dword(header, 508)? == checksum, CORRUPT);
    ensure!(
        dword(header, 4)? == dword(header, 8)?,
        "Windows has pending registry changes. Restart Windows, then choose Linux and try again."
    );

    let len = dword(header, 40)? as usize;
    ensure!((PAGE..=i32::MAX as usize).contains(&len) && len.is_multiple_of(PAGE), CORRUPT);
    Ok(len)
}

impl<'a> Hive<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> Result<Self> {
        let len = header_length(bytes)?;
        let header = &bytes[..PAGE];
        let bins = bytes[PAGE..].get(..len).context(CORRUPT)?;
        let hive =
            Self { bins, allocated: Cow::Owned(allocated_cells(bins)?), root: dword(header, 36)? };
        let root = hive.key(hive.root)?;
        ensure!(word(root.node, 2)? & 4 != 0, CORRUPT);
        root.name()?;
        Ok(hive)
    }

    fn cell(&self, offset: u32) -> Result<&'a [u8]> {
        let pos = offset as usize;
        ensure!(
            pos < self.bins.len()
                && pos.is_multiple_of(8)
                && self.allocated[pos / 64] & (1 << (pos / 8 % 8)) != 0,
            CORRUPT
        );
        let size = (dword(self.bins, pos)? as i32).unsigned_abs() as usize;
        Ok(&self.bins[pos + 4..pos + size])
    }

    fn key(&self, offset: u32) -> Result<Key<'_>> {
        let node = self.cell(offset)?;
        ensure!(node.len() >= 76 && node.starts_with(b"nk"), CORRUPT);
        Ok(Key { hive: self, offset, node })
    }

    pub(super) fn open(&self, path: &str) -> Result<Option<Key<'_>>> {
        let mut key = self.key(self.root)?;
        for part in path.split('\\').filter(|part| !part.is_empty()) {
            let Some(next) = key.child(part)? else {
                return Ok(None);
            };
            key = next;
        }
        Ok(Some(key))
    }
}

// One bit per 8 bytes distinguishes cell starts from arbitrary aligned bytes in a payload.
fn allocated_cells(bins: &[u8]) -> Result<Vec<u8>> {
    let mut allocated = vec![0; bins.len() / 64];
    let mut start = 0;
    while start < bins.len() {
        let bin = &bins[start..];
        ensure!(bin.starts_with(b"hbin") && dword(bin, 4)? as usize == start, CORRUPT);
        let len = dword(bin, 8)? as usize;
        ensure!(len > 0 && len.is_multiple_of(PAGE) && len <= bin.len(), CORRUPT);
        let mut pos = start + 32;
        while pos < start + len {
            let raw = dword(bins, pos)? as i32;
            let size = raw.unsigned_abs() as usize;
            ensure!(size > 0 && size.is_multiple_of(8) && size <= start + len - pos, CORRUPT);
            if raw < 0 {
                allocated[pos / 64] |= 1 << (pos / 8 % 8);
            }
            pos += size;
        }
        start += len;
    }
    Ok(allocated)
}

fn decode_name(bytes: &[u8], len: u16, compressed: bool) -> Result<String> {
    ensure!(len <= 1024, "A Windows registry name is too long.");
    let bytes = bytes.get(..len as usize).context(CORRUPT)?;
    let text: String = if compressed {
        bytes.iter().copied().map(char::from).collect()
    } else {
        let (units, extra) = bytes.as_chunks::<2>();
        ensure!(extra.is_empty(), CORRUPT);
        char::decode_utf16(units.iter().copied().map(u16::from_le_bytes))
            .collect::<Result<_, _>>()
            .ok()
            .context(CORRUPT)?
    };
    ensure!(!text.contains('\0'), CORRUPT);
    Ok(text)
}

fn offsets(list: &[u8], count: usize, stride: usize) -> Result<impl Iterator<Item = u32>> {
    ensure!(count <= MAX_ENTRIES, "The Windows registry list is too large.");
    let data = list.get(..count * stride).context(CORRUPT)?;
    Ok(data.as_chunks::<4>().0.iter().step_by(stride / 4).copied().map(u32::from_le_bytes))
}

impl<'a> Key<'a> {
    pub(super) fn name(&self) -> Result<String> {
        let name = decode_name(&self.node[76..], word(self.node, 72)?, word(self.node, 2)? & 32 != 0)?;
        ensure!(!name.is_empty() && !name.contains('\\'), CORRUPT);
        Ok(name)
    }

    pub(super) fn child(&self, name: &str) -> Result<Option<Key<'a>>> {
        let mut found = None;
        for key in self.children()? {
            let candidate = key.name()?;
            if candidate.eq_ignore_ascii_case(name)
                || (!name.is_ascii() && candidate.to_uppercase() == name.to_uppercase())
            {
                ensure!(found.is_none(), CORRUPT);
                found = Some(key);
            }
        }
        Ok(found)
    }

    pub(super) fn children(&self) -> Result<Vec<Key<'a>>> {
        let count = dword(self.node, 20)? as usize;
        if count == 0 {
            return Ok(vec![]);
        }
        ensure!(count <= MAX_ENTRIES, "The Windows registry key has too many children.");
        let index = self.hive.cell(dword(self.node, 28)?)?;
        let mut children = Vec::with_capacity(count);
        let mut seen = HashSet::new();
        let mut read_leaf = |leaf: &[u8]| -> Result<()> {
            let stride = match &leaf[..2] {
                b"li" => 4,
                b"lf" | b"lh" => 8,
                _ => anyhow::bail!(CORRUPT),
            };
            let n = word(leaf, 2)? as usize;
            ensure!(n > 0 && children.len() + n <= count, CORRUPT);
            for off in offsets(&leaf[4..], n, stride)? {
                ensure!(off != self.hive.root && seen.insert(off), CORRUPT);
                let key = self.hive.key(off)?;
                ensure!(dword(key.node, 16)? == self.offset, CORRUPT);
                children.push(key);
            }
            Ok(())
        };
        // REGF permits a single root index above the leaf lists.
        if index.starts_with(b"ri") {
            for off in offsets(&index[4..], word(index, 2)? as usize, 4)? {
                read_leaf(self.hive.cell(off)?)?;
            }
        } else {
            read_leaf(index)?;
        }
        ensure!(children.len() == count, CORRUPT);
        Ok(children)
    }

    pub(super) fn values(&self) -> Result<Vec<Value<'a>>> {
        let count = dword(self.node, 36)? as usize;
        if count == 0 {
            return Ok(vec![]);
        }
        let list = dword(self.node, 40)?;
        let mut used = HashSet::from([self.offset, self.hive.root, dword(self.node, 44)?]);
        if self.offset != self.hive.root {
            used.insert(dword(self.node, 16)?);
        }
        if dword(self.node, 20)? > 0 {
            used.insert(dword(self.node, 28)?);
        }
        ensure!(used.insert(list), CORRUPT);
        let mut names = HashSet::new();
        let mut result = Vec::new();
        for off in offsets(self.hive.cell(list)?, count, 4)? {
            ensure!(used.insert(off), CORRUPT);
            let vk = self.hive.cell(off)?;
            ensure!(vk.len() >= 20 && vk.starts_with(b"vk"), CORRUPT);
            let name = decode_name(&vk[20..], word(vk, 2)?, word(vk, 16)? & 1 != 0)?;
            ensure!(names.insert(name.to_uppercase()), CORRUPT);
            let raw = dword(vk, 4)?;
            let len = (raw & 0x7fff_ffff) as usize;
            let (data, offset) = if raw >> 31 == 1 || len == 0 {
                ensure!(len <= 4, CORRUPT);
                (&vk[8..8 + len], PAGE + off as usize + 4 + 8)
            } else {
                ensure!(len <= 16_344, "Segmented Windows registry values are unsupported.");
                let pos = dword(vk, 8)?;
                ensure!(used.insert(pos), CORRUPT);
                let data = self.hive.cell(pos)?.get(..len).context(CORRUPT)?;
                (data, PAGE + pos as usize + 4)
            };
            result.push(Value { name, kind: dword(vk, 12)?, data, offset });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
