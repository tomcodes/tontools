//! Read-only reader for RocksDB block-based SST files, enough to open a Tonverk project.
//!
//! A project folder is a RocksDB database (`CURRENT`, `MANIFEST-*`, `OPTIONS-*`, `*.sst`, `*.log`).
//! The Tonverk writes one column family, Snappy-compressed blocks, table format version 5 with
//! delta-encoded index values. This module parses that format directly (`snap` for the blocks) so
//! the app never links the RocksDB C++ library. Nothing here writes.
//!
//! Supported: footer (legacy 48-byte and 53-byte forms), index block (format_version >= 4), data
//! blocks, Snappy or uncompressed, point deletions, and the `rocksdb.range_del` meta block when
//! present. Unsupported: checksums (ignored), and on purpose any other compression: the Tonverk only
//! writes Snappy, so another one means another tool rewrote the project ([`other_compression`] says how
//! to get it back: the Tonverk still reads it, saving it there writes Snappy again).
//!
//! [`open`] reads the `MANIFEST` ([`crate::wal`]) to read only the live SST files, then replays
//! the write-ahead logs not flushed yet, so changes the device did not write out are read too.
//! Without a readable `MANIFEST`, every SST and log of the folder is read.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::fs;
use std::path::Path;

const MAGIC: u64 = 0x88e241b785f4cff7;
/// The footer magic as written in the file (little-endian), for test writers.
pub const MAGIC_BYTES: [u8; 8] = MAGIC.to_le_bytes();
const BLOCK_TRAILER: u64 = 5;
const RANGE_DEL_BLOCK: &[u8] = b"rocksdb.range_del";

const TYPE_DELETION: u8 = 0;
const TYPE_VALUE: u8 = 1;
const TYPE_SINGLE_DELETION: u8 = 7;
const TYPE_RANGE_DELETION: u8 = 15;

/// One live or deleted entry of an SST, with its sequence number for merging across files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: Vec<u8>,
    pub seq: u64,
    /// `None` for a deletion.
    pub value: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RangeDel {
    start: Vec<u8>,
    end: Vec<u8>,
    seq: u64,
}

pub(crate) fn varint(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let b = *buf.get(*pos).ok_or("truncated varint")?;
        *pos += 1;
        v |= u64::from(b & 0x7f) << shift;
        if b < 0x80 {
            return Ok(v);
        }
        shift += 7;
        if shift > 63 {
            return Err("varint too long".into());
        }
    }
}

fn block(file: &[u8], offset: u64, size: u64) -> Result<Vec<u8>, String> {
    let start = usize::try_from(offset).map_err(|_| "bad block offset")?;
    let len = usize::try_from(size).map_err(|_| "bad block size")?;
    let end = start.checked_add(len).ok_or("bad block size")?;
    if end + 1 > file.len() {
        return Err("block past end of file".into());
    }
    let body = &file[start..end];
    match file[end] {
        0 => Ok(body.to_vec()),
        1 => snap::raw::Decoder::new().decompress_vec(body).map_err(|e| format!("snappy: {e}")),
        other => Err(other_compression(other)),
    }
}

/// The error for a block in a compression the Tonverk never writes (RocksDB's `CompressionType`).
fn other_compression(kind: u8) -> String {
    let name = match kind {
        2 => "zlib".to_string(),
        3 => "bzip2".to_string(),
        4 => "LZ4".to_string(),
        5 => "LZ4HC".to_string(),
        6 => "Xpress".to_string(),
        7 => "Zstd".to_string(),
        n => format!("type {n}"),
    };
    format!(
        "This project was rewritten by another tool ({name} compression, the Tonverk only writes Snappy): the Tonverk still reads it, but Tontools does not. Open the project on the Tonverk and save it, then check again."
    )
}

/// Restart offsets of a block, and the end of its entry area.
fn restarts(blk: &[u8]) -> Result<(Vec<u32>, usize), String> {
    if blk.len() < 4 {
        return Err("block too small".into());
    }
    let n = u32::from_le_bytes(blk[blk.len() - 4..].try_into().unwrap()) as usize;
    let end = blk.len().checked_sub(4 + 4 * n).ok_or("bad restart count")?;
    let r = (0..n)
        .map(|i| u32::from_le_bytes(blk[end + 4 * i..end + 4 * i + 4].try_into().unwrap()))
        .collect();
    Ok((r, end))
}

/// Entries of a data (or meta) block: `(key, value)`.
fn block_entries(blk: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
    let (_, end) = restarts(blk)?;
    let mut out = Vec::new();
    let mut pos = 0;
    let mut key: Vec<u8> = Vec::new();
    while pos < end {
        let shared = varint(blk, &mut pos)? as usize;
        let non_shared = varint(blk, &mut pos)? as usize;
        let vlen = varint(blk, &mut pos)? as usize;
        if shared > key.len() || pos + non_shared + vlen > end {
            return Err("corrupt block entry".into());
        }
        key.truncate(shared);
        key.extend_from_slice(&blk[pos..pos + non_shared]);
        pos += non_shared;
        out.push((key.clone(), blk[pos..pos + vlen].to_vec()));
        pos += vlen;
    }
    Ok(out)
}

/// Data block handles from an index block with delta-encoded values (format_version >= 4):
/// entries carry no value length; a restart entry holds `(offset, size)`, the others only `size`,
/// their offset being the previous block's end plus the 5-byte trailer.
fn index_handles(blk: &[u8]) -> Result<Vec<(u64, u64)>, String> {
    let (restart_offsets, end) = restarts(blk)?;
    let mut out: Vec<(u64, u64)> = Vec::new();
    let mut pos = 0;
    let mut key_len = 0usize;
    while pos < end {
        let at_restart = restart_offsets.contains(&(pos as u32));
        let shared = varint(blk, &mut pos)? as usize;
        let non_shared = varint(blk, &mut pos)? as usize;
        if shared > key_len {
            return Err("corrupt index entry".into());
        }
        key_len = shared + non_shared;
        pos += non_shared;
        let handle = match (at_restart, out.last()) {
            (false, Some(&(prev_off, prev_size))) => {
                let size = varint(blk, &mut pos)?;
                (prev_off + prev_size + BLOCK_TRAILER, size)
            }
            _ => {
                let off = varint(blk, &mut pos)?;
                let size = varint(blk, &mut pos)?;
                (off, size)
            }
        };
        out.push(handle);
    }
    Ok(out)
}

/// Reads every entry of one SST file (point entries) plus its range deletions. `on_block` gets the
/// file offset reached after each data block, for progress.
fn read_sst(path: &Path, on_block: &mut dyn FnMut(u64)) -> Result<(Vec<Entry>, Vec<RangeDel>), String> {
    let file = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if file.len() < 48 {
        return Err(format!("{}: not an SST file", path.display()));
    }
    let magic = u64::from_le_bytes(file[file.len() - 8..].try_into().unwrap());
    if magic != MAGIC {
        return Err(format!("{}: not a RocksDB table (bad magic)", path.display()));
    }
    // Legacy footer: 40 bytes of handles + magic. Newer: checksum type byte, 40 bytes of handles,
    // 4-byte format version, magic.
    let version = u32::from_le_bytes(file[file.len() - 12..file.len() - 8].try_into().unwrap());
    let handles: &[u8] = if version == 0 && file.len() >= 48 && file[file.len() - 48..file.len() - 8].iter().rev().take(4).all(|&b| b == 0) {
        &file[file.len() - 48..file.len() - 8]
    } else {
        &file[file.len() - 52..file.len() - 12]
    };
    let mut p = 0;
    let meta_off = varint(handles, &mut p)?;
    let meta_size = varint(handles, &mut p)?;
    let idx_off = varint(handles, &mut p)?;
    let idx_size = varint(handles, &mut p)?;

    let mut entries = Vec::new();
    for (off, size) in index_handles(&block(&file, idx_off, idx_size)?)? {
        for (ikey, value) in block_entries(&block(&file, off, size)?)? {
            if ikey.len() < 8 {
                return Err("internal key too short".into());
            }
            let (user_key, tail) = ikey.split_at(ikey.len() - 8);
            let packed = u64::from_le_bytes(tail.try_into().unwrap());
            let (seq, kind) = (packed >> 8, (packed & 0xff) as u8);
            let value = match kind {
                TYPE_VALUE => Some(value),
                TYPE_DELETION | TYPE_SINGLE_DELETION => None,
                other => return Err(format!("unsupported entry type {other}")),
            };
            entries.push(Entry { key: user_key.to_vec(), seq, value });
        }
        on_block(off + size);
    }

    let mut ranges = Vec::new();
    for (name, handle) in block_entries(&block(&file, meta_off, meta_size)?)? {
        if name == RANGE_DEL_BLOCK {
            let mut p = 0;
            let off = varint(&handle, &mut p)?;
            let size = varint(&handle, &mut p)?;
            for (ikey, end) in block_entries(&block(&file, off, size)?)? {
                let (start, tail) = ikey.split_at(ikey.len() - 8);
                let packed = u64::from_le_bytes(tail.try_into().unwrap());
                if (packed & 0xff) as u8 == TYPE_RANGE_DELETION {
                    ranges.push(RangeDel { start: start.to_vec(), end, seq: packed >> 8 });
                }
            }
        }
    }
    Ok((entries, ranges))
}

/// Everything a RocksDB folder holds, merged: for each key the entry with the highest sequence
/// number wins, deletions and range deletions drop keys. SST files and the write-ahead log alike.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Database {
    pub entries: BTreeMap<Vec<u8>, Vec<u8>>,
    pub sst_files: usize,
    /// Write batches replayed from the write-ahead logs.
    pub log_batches: usize,
    /// A write-ahead log holds something that could not be read (an unsupported entry, or a
    /// first record that does not check out): the database may miss its last changes.
    pub unreadable_log: bool,
    /// The `MANIFEST`, when it could be read.
    pub manifest: Option<crate::wal::Manifest>,
    /// Highest sequence number seen, in the files or the `MANIFEST`.
    pub last_sequence: u64,
}

/// Drops the entries (given in key order) that a newer range deletion covers. One sweep: a range
/// joins the active set when the keys reach its start and leaves it at its end, so the cost is
/// O((entries + ranges) log ranges). The device's `.system/active_project` holds ~1 M keys and
/// ~40 k ranges, too many to test every pair.
fn drop_range_deleted(entries: impl Iterator<Item = Entry>, mut ranges: Vec<RangeDel>) -> Vec<Entry> {
    ranges.sort_by(|a, b| a.start.cmp(&b.start));
    let mut pending = ranges.into_iter().peekable();
    let mut by_end: BinaryHeap<Reverse<(Vec<u8>, u64)>> = BinaryHeap::new();
    let mut active_seqs: BTreeMap<u64, usize> = BTreeMap::new();
    let mut kept = Vec::new();
    for e in entries {
        while let Some(r) = pending.next_if(|r| r.start <= e.key) {
            *active_seqs.entry(r.seq).or_default() += 1;
            by_end.push(Reverse((r.end, r.seq)));
        }
        while let Some(Reverse((end, seq))) = by_end.peek() {
            if *end > e.key {
                break;
            }
            let seq = *seq;
            by_end.pop();
            if let Some(n) = active_seqs.get_mut(&seq) {
                *n -= 1;
                if *n == 0 {
                    active_seqs.remove(&seq);
                }
            }
        }
        if active_seqs.last_key_value().map_or(true, |(newest, _)| *newest <= e.seq) {
            kept.push(e);
        }
    }
    kept
}

pub fn open(dir: &Path) -> Result<Database, String> {
    open_with_progress(dir, &mut |_, _| {})
}

/// What is missing from a RocksDB folder whose `CURRENT` names a `MANIFEST` that is not there, or
/// whose `MANIFEST` lists SST files that are not there ("MANIFEST-000058 is missing"). That happens
/// when the device is switched off while it saves: it deletes the old files first, and the new ones
/// never reach the card. `None` when the folder looks whole, or is not a database at all.
pub fn incomplete(dir: &Path) -> Option<String> {
    let current = fs::read_to_string(dir.join("CURRENT")).ok()?;
    let name = current.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return Some("its CURRENT file names no MANIFEST".into());
    }
    if !dir.join(name).is_file() {
        return Some(format!("{name} is missing"));
    }
    let manifest = crate::wal::read_manifest(dir).ok()?;
    let missing: Vec<String> = manifest
        .live_files
        .iter()
        .map(|n| format!("{n:06}.sst"))
        .filter(|f| !dir.join(f).is_file())
        .collect();
    match missing.len() {
        0 => None,
        1 => Some(format!("{} is missing", missing[0])),
        _ => Some(format!("{} are missing", missing.join(", "))),
    }
}

/// [`open`], reporting `(bytes read, total bytes)` of the SST and log files as they are decoded.
pub fn open_with_progress(dir: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Result<Database, String> {
    if !dir.join("CURRENT").is_file() {
        return Err(format!("{} is not a RocksDB folder (no CURRENT file)", dir.display()));
    }
    let manifest = crate::wal::read_manifest(dir).ok();
    let mut ssts = Vec::new();
    let mut logs = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("cannot list {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        // macOS leaves AppleDouble companions (`._000123.sst`) on exFAT cards: not tables.
        if entry.file_name().to_string_lossy().starts_with("._") {
            continue;
        }
        let number = crate::wal::file_number(&path);
        match (path.extension().and_then(|e| e.to_str()), &manifest, number) {
            (Some("sst"), ..) => ssts.push(path),
            (Some("log"), Some(m), Some(n)) if !m.replays_log(n) => {}
            (Some("log"), ..) => logs.push((number.unwrap_or(0), path)),
            _ => {}
        }
    }
    // A file the MANIFEST no longer lists is obsolete, waiting to be deleted. When a file it lists
    // is not there, or it lists none, the MANIFEST is not trusted and every SST is read.
    if let Some(m) = manifest.as_ref().filter(|m| !m.live_files.is_empty()) {
        let on_disk: Vec<Option<u64>> = ssts.iter().map(|p| crate::wal::file_number(p)).collect();
        if m.live_files.iter().all(|n| on_disk.contains(&Some(*n))) {
            ssts.retain(|p| crate::wal::file_number(p).is_some_and(|n| m.live_files.contains(&n)));
        }
    }
    ssts.sort();
    logs.sort();
    let size_of = |p: &Path| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let sizes: Vec<u64> = ssts.iter().map(|p| size_of(p)).collect();
    let total: u64 = sizes.iter().sum::<u64>() + logs.iter().map(|(_, p)| size_of(p)).sum::<u64>();
    let mut before = 0u64;
    let mut latest: BTreeMap<Vec<u8>, Entry> = BTreeMap::new();
    let mut ranges: Vec<RangeDel> = Vec::new();
    let keep = |latest: &mut BTreeMap<Vec<u8>, Entry>, e: Entry| match latest.get(&e.key) {
        Some(cur) if cur.seq >= e.seq => {}
        _ => {
            latest.insert(e.key.clone(), e);
        }
    };
    let mut last_sequence = manifest.as_ref().map_or(0, |m| m.last_sequence);
    for (path, size) in ssts.iter().zip(&sizes) {
        let (entries, r) = read_sst(path, &mut |reached| on_progress(before + reached.min(*size), total))?;
        before += size;
        ranges.extend(r);
        for e in entries {
            last_sequence = last_sequence.max(e.seq);
            keep(&mut latest, e);
        }
    }
    let mut log_batches = 0;
    let mut unreadable_log = false;
    for (_, path) in &logs {
        let file = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        before += file.len() as u64;
        let recs = crate::wal::records(&file);
        if recs.records.is_empty() && !recs.complete {
            unreadable_log = true;
        }
        for rec in &recs.records {
            match crate::wal::batch(rec) {
                Ok(ops) => {
                    log_batches += 1;
                    for (seq, op) in ops {
                        last_sequence = last_sequence.max(seq);
                        match op {
                            crate::wal::Op::Put(key, value) => keep(&mut latest, Entry { key, seq, value: Some(value) }),
                            crate::wal::Op::Delete(key) => keep(&mut latest, Entry { key, seq, value: None }),
                            crate::wal::Op::DeleteRange(start, end) => ranges.push(RangeDel { start, end, seq }),
                        }
                    }
                }
                Err(_) => {
                    // Later batches may depend on this one: stop reading this log.
                    unreadable_log = true;
                    break;
                }
            }
        }
        on_progress(before, total);
    }
    let entries = drop_range_deleted(latest.into_values(), ranges)
        .into_iter()
        .filter_map(|e| e.value.map(|v| (e.key, v)))
        .collect();
    Ok(Database { entries, sst_files: ssts.len(), log_batches, unreadable_log, manifest, last_sequence })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_block_in_another_compression_says_how_to_fix_it() {
        // A 3-byte block followed by its compression type (4 = LZ4).
        let file = [1u8, 2, 3, 4, 0, 0, 0, 0, 0];
        let e = super::block(&file, 0, 3).unwrap_err();
        assert!(e.contains("LZ4 compression"), "{e}");
        assert!(e.contains("save it"), "{e}");
        let e = super::block(&[1, 2, 3, 9, 0, 0, 0, 0, 0], 0, 3).unwrap_err();
        assert!(e.contains("type 9 compression"), "{e}");
        assert_eq!(super::block(&[1, 2, 3, 0, 0, 0, 0, 0, 0], 0, 3).unwrap(), vec![1, 2, 3], "uncompressed");
    }

    use super::*;

    #[test]
    fn varint_decodes_multi_byte_values() {
        let mut p = 0;
        assert_eq!(varint(&[0xe7, 0xc6, 0x01], &mut p).unwrap(), 25447);
        assert_eq!(p, 3);
        assert!(varint(&[0x80], &mut 0).is_err());
    }

    #[test]
    fn range_deletion_sweep_matches_the_pairwise_rule() {
        // Small pseudo-random keys and ranges (overlapping, nested, empty, same seq), checked against
        // the definition: dropped when a range with a higher seq has start <= key < end.
        let mut x: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = |m: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % m
        };
        for _ in 0..200 {
            let mut keys: Vec<Vec<u8>> = (0..40).map(|_| vec![next(30) as u8, next(4) as u8]).collect();
            keys.sort();
            keys.dedup();
            let entries: Vec<Entry> = keys.into_iter().map(|key| Entry { key, seq: next(10), value: Some(vec![]) }).collect();
            let ranges: Vec<RangeDel> = (0..next(12))
                .map(|_| {
                    let a = vec![next(30) as u8];
                    let b = vec![next(30) as u8];
                    RangeDel { start: a.clone().min(b.clone()), end: a.max(b), seq: next(10) }
                })
                .collect();
            let expected: Vec<Vec<u8>> = entries
                .iter()
                .filter(|e| !ranges.iter().any(|r| r.seq > e.seq && r.start <= e.key && e.key < r.end))
                .map(|e| e.key.clone())
                .collect();
            let got: Vec<Vec<u8>> = drop_range_deleted(entries.into_iter(), ranges).into_iter().map(|e| e.key).collect();
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn refuses_a_folder_without_current() {
        let d = std::env::temp_dir().join(format!("tontools-sst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert!(open(&d).is_err());
    }
}

