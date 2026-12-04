//! RocksDB log files, read-only: the write-ahead log (`*.log`) and the `MANIFEST`, both written in
//! RocksDB's log format. Used by [`crate::sst::open`] so a project's last changes are read even
//! when the device did not flush them into an SST file, and only the live SST files are read.
//!
//! Log format: the file is cut into 32 KiB blocks; a record never straddles a block, a longer
//! payload is split into first / middle / last fragments, and a block tail shorter than a header is
//! zero padding. Each fragment has a header: masked CRC32C (u32 LE) of the type byte and the
//! payload, length (u16 LE), type (1 full, 2 first, 3 middle, 4 last; 5-8 the same in the
//! "recyclable" form, whose header adds the log number as a u32 LE). Other types are metadata
//! (compression, timestamp sizes) and carry no data. Reading stops at the first torn or corrupt
//! fragment, as RocksDB's default point-in-time recovery does.
//!
//! A write-ahead log record is a write batch: sequence number (u64 LE), count (u32 LE), then
//! operations, each a tag byte and length-prefixed slices: `0x01` put (key, value), `0x00` / `0x07`
//! delete (key), `0x0F` range delete (start, end), and the same in a column family (`0x05`,
//! `0x04` / `0x08`, `0x0E`, preceded by a varint family id). Each operation takes the next sequence
//! number. Only the default family (0) is kept: the Tonverk uses no other.
//!
//! A `MANIFEST` record is a version edit: varint tags, each followed by its fields. Read here: log
//! number (2), next file number (3), last sequence (4), deleted file (6), new file (7, 100, 102,
//! 103, the last one followed by length-prefixed custom fields up to tag 1), previous log number
//! (9), column family (200, which family the next fields are about), and every tag with bit 13 set,
//! which is length-prefixed and safe to skip. Any other tag fails the read; the caller then falls
//! back to reading every SST of the folder.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use crate::sst::varint;

pub const BLOCK_SIZE: usize = 32 * 1024;
const HEADER: usize = 7;
const RECYCLABLE_HEADER: usize = 11;

fn crc_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0x82f6_3b78 } else { c >> 1 };
            }
            *slot = c;
        }
        t
    })
}

/// CRC32C (Castagnoli), the checksum RocksDB uses.
pub fn crc32c(data: &[u8]) -> u32 {
    let t = crc_table();
    !data.iter().fold(!0u32, |c, &b| t[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

/// RocksDB stores checksums masked, so a CRC of data holding CRCs stays well distributed.
pub fn mask(crc: u32) -> u32 {
    ((crc >> 15) | (crc << 17)).wrapping_add(0xa282_ead8)
}

/// The records of a log file, reassembled from their fragments.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Records {
    pub records: Vec<Vec<u8>>,
    /// False when reading stopped at a torn or corrupt fragment before the end of the file.
    pub complete: bool,
}

pub fn records(file: &[u8]) -> Records {
    let mut out = Records { records: Vec::new(), complete: true };
    let mut pending: Option<Vec<u8>> = None;
    let mut recycled_log: Option<u32> = None;
    let mut pos = 0;
    while pos < file.len() {
        let left = BLOCK_SIZE - pos % BLOCK_SIZE;
        if left < HEADER {
            pos += left; // block trailer: zero padding
            continue;
        }
        if pos + HEADER > file.len() {
            out.complete = file[pos..].iter().all(|&b| b == 0);
            break;
        }
        let stored = u32::from_le_bytes(file[pos..pos + 4].try_into().unwrap());
        let len = u16::from_le_bytes(file[pos + 4..pos + 6].try_into().unwrap()) as usize;
        let kind = file[pos + 6];
        if kind == 0 && len == 0 && stored == 0 {
            pos += left; // preallocated space, or padding
            continue;
        }
        let header = if (5..=8).contains(&kind) || kind == 11 { RECYCLABLE_HEADER } else { HEADER };
        if header + len > left || pos + header + len > file.len() {
            out.complete = false;
            break;
        }
        if mask(crc32c(&file[pos + 6..pos + header + len])) != stored {
            out.complete = false;
            break;
        }
        if header == RECYCLABLE_HEADER {
            // A recycled file still holds an older log's records after the new ones.
            let log = u32::from_le_bytes(file[pos + 7..pos + 11].try_into().unwrap());
            if *recycled_log.get_or_insert(log) != log {
                break;
            }
        }
        let payload = &file[pos + header..pos + header + len];
        pos += header + len;
        match kind {
            1 | 5 => {
                pending = None;
                out.records.push(payload.to_vec());
            }
            2 | 6 => pending = Some(payload.to_vec()),
            3 | 7 => {
                if let Some(p) = pending.as_mut() {
                    p.extend_from_slice(payload);
                }
            }
            4 | 8 => {
                if let Some(mut p) = pending.take() {
                    p.extend_from_slice(payload);
                    out.records.push(p);
                }
            }
            _ => {} // metadata records
        }
    }
    out
}

fn slice<'a>(buf: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let len = usize::try_from(varint(buf, pos)?).map_err(|_| "bad length")?;
    let end = pos.checked_add(len).filter(|&e| e <= buf.len()).ok_or("truncated record")?;
    let s = &buf[*pos..end];
    *pos = end;
    Ok(s)
}

/// One operation of a write batch, on the default column family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
    /// Deletes the keys from the first (included) to the second (excluded).
    DeleteRange(Vec<u8>, Vec<u8>),
}

/// The operations of one write-ahead log record, each with its sequence number.
pub fn batch(rec: &[u8]) -> Result<Vec<(u64, Op)>, String> {
    if rec.len() < 12 {
        return Err("write batch too short".into());
    }
    let base = u64::from_le_bytes(rec[..8].try_into().unwrap());
    let mut out = Vec::new();
    let mut n = 0u64;
    let mut pos = 12;
    while pos < rec.len() {
        let tag = rec[pos];
        pos += 1;
        let family = match tag {
            0x04 | 0x05 | 0x08 | 0x0e => varint(rec, &mut pos)?,
            _ => 0,
        };
        let op = match tag {
            0x01 | 0x05 => Op::Put(slice(rec, &mut pos)?.to_vec(), slice(rec, &mut pos)?.to_vec()),
            0x00 | 0x07 | 0x04 | 0x08 => Op::Delete(slice(rec, &mut pos)?.to_vec()),
            0x0f | 0x0e => Op::DeleteRange(slice(rec, &mut pos)?.to_vec(), slice(rec, &mut pos)?.to_vec()),
            0x03 => {
                slice(rec, &mut pos)?; // log data: no sequence number
                continue;
            }
            0x0d => continue, // no-op
            other => return Err(format!("unsupported write batch entry type {other:#04x}")),
        };
        if family == 0 {
            out.push((base + n, op));
        }
        n += 1;
    }
    Ok(out)
}

/// What the `MANIFEST` says about the database, for the default column family.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// Logs numbered below this one are flushed into SST files.
    pub log_number: u64,
    pub prev_log_number: u64,
    pub next_file_number: u64,
    pub last_sequence: u64,
    /// Numbers of the live SST files (`000123.sst` = 123).
    pub live_files: BTreeSet<u64>,
}

impl Manifest {
    /// Whether the log file numbered `n` may hold changes not yet in an SST file.
    pub fn replays_log(&self, n: u64) -> bool {
        n >= self.log_number || (self.prev_log_number != 0 && n == self.prev_log_number)
    }
}

const TAG_SAFE_IGNORE: u64 = 1 << 13;

fn apply_edit(m: &mut Manifest, rec: &[u8]) -> Result<(), String> {
    let mut pos = 0;
    let mut family = 0u64;
    while pos < rec.len() {
        let tag = varint(rec, &mut pos)?;
        match tag {
            1 => {
                slice(rec, &mut pos)?; // comparator name
            }
            2 => {
                let v = varint(rec, &mut pos)?;
                if family == 0 {
                    m.log_number = v;
                }
            }
            3 => m.next_file_number = varint(rec, &mut pos)?,
            4 => m.last_sequence = varint(rec, &mut pos)?,
            5 => {
                varint(rec, &mut pos)?;
                slice(rec, &mut pos)?; // compaction cursor
            }
            6 => {
                varint(rec, &mut pos)?;
                let n = varint(rec, &mut pos)?;
                if family == 0 {
                    m.live_files.remove(&n);
                }
            }
            7 | 100 | 102 | 103 => {
                varint(rec, &mut pos)?; // level
                let n = varint(rec, &mut pos)?;
                if tag == 102 {
                    varint(rec, &mut pos)?; // path id
                }
                varint(rec, &mut pos)?; // size
                slice(rec, &mut pos)?; // smallest key
                slice(rec, &mut pos)?; // largest key
                if tag != 7 {
                    varint(rec, &mut pos)?; // smallest sequence
                    varint(rec, &mut pos)?; // largest sequence
                }
                if tag == 103 {
                    loop {
                        if varint(rec, &mut pos)? == 1 {
                            break; // end of the custom fields
                        }
                        slice(rec, &mut pos)?;
                    }
                }
                if family == 0 {
                    m.live_files.insert(n);
                }
            }
            9 => m.prev_log_number = varint(rec, &mut pos)?,
            10 => {
                varint(rec, &mut pos)?; // min log number to keep
            }
            200 => family = varint(rec, &mut pos)?,
            201 => {
                slice(rec, &mut pos)?; // column family added
            }
            202 => {} // column family dropped
            203 | 300 => {
                varint(rec, &mut pos)?; // max column family, atomic group
            }
            t if t & TAG_SAFE_IGNORE != 0 => {
                slice(rec, &mut pos)?;
            }
            other => return Err(format!("unsupported MANIFEST entry {other}")),
        }
    }
    Ok(())
}

/// Reads the `MANIFEST` that `CURRENT` names.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let current = fs::read_to_string(dir.join("CURRENT")).map_err(|e| format!("cannot read CURRENT: {e}"))?;
    let name = current.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return Err("CURRENT names no MANIFEST".into());
    }
    let file = fs::read(dir.join(name)).map_err(|e| format!("cannot read {name}: {e}"))?;
    let mut m = Manifest::default();
    for rec in records(&file).records {
        apply_edit(&mut m, &rec)?;
    }
    Ok(m)
}

/// The number of a RocksDB file from its name (`000123.sst` → 123).
pub fn file_number(path: &Path) -> Option<u64> {
    path.file_stem()?.to_str()?.parse().ok()
}

/// Encodes `recs` in the log format, fragmented across 32 KiB blocks as RocksDB writes them.
pub fn encode_records(recs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for rec in recs {
        let mut rest: &[u8] = rec;
        let mut first = true;
        loop {
            let left = BLOCK_SIZE - out.len() % BLOCK_SIZE;
            if left < HEADER {
                out.extend(std::iter::repeat_n(0, left));
                continue;
            }
            let n = rest.len().min(left - HEADER);
            let last = n == rest.len();
            let kind: u8 = match (first, last) {
                (true, true) => 1,
                (true, false) => 2,
                (false, false) => 3,
                (false, true) => 4,
            };
            let mut body = vec![kind];
            body.extend_from_slice(&rest[..n]);
            out.extend_from_slice(&mask(crc32c(&body)).to_le_bytes());
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&body);
            rest = &rest[n..];
            first = false;
            if last {
                break;
            }
        }
    }
    out
}

pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn put_slice(out: &mut Vec<u8>, s: &[u8]) {
    put_varint(out, s.len() as u64);
    out.extend_from_slice(s);
}

/// Encodes a write batch on the default column family, its operations numbered from `seq`.
pub fn encode_batch(seq: u64, ops: &[Op]) -> Vec<u8> {
    let mut out = seq.to_le_bytes().to_vec();
    out.extend_from_slice(&(ops.len() as u32).to_le_bytes());
    for op in ops {
        match op {
            Op::Put(k, v) => {
                out.push(0x01);
                put_slice(&mut out, k);
                put_slice(&mut out, v);
            }
            Op::Delete(k) => {
                out.push(0x00);
                put_slice(&mut out, k);
            }
            Op::DeleteRange(a, b) => {
                out.push(0x0f);
                put_slice(&mut out, a);
                put_slice(&mut out, b);
            }
        }
    }
    out
}

/// What [`append`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appended {
    pub log: std::path::PathBuf,
    /// Sequence number of the first operation.
    pub sequence: u64,
}

/// Writes `ops` into a RocksDB folder as one write batch in a new write-ahead log, the way the
/// database would have written them had it been open: the log takes the next file number and the
/// batch the next sequence number, so the next time the database opens (on the device) it replays
/// the batch, then writes it into its tables. Nothing else in the folder is touched.
///
/// Refused when the folder is not whole ([`crate::sst::incomplete`]), its `MANIFEST` cannot be
/// read, or a log cannot be read: the numbers to follow would be unknown. The log is written under
/// a temporary name, flushed to the disk, then renamed. The database is then read again and must
/// hold exactly what it held plus `ops`; otherwise the log is removed and the call fails.
pub fn append(dir: &Path, ops: &[Op]) -> Result<Appended, String> {
    use std::collections::BTreeMap;
    use std::io::Write;
    if ops.is_empty() {
        return Err("nothing to write".into());
    }
    if let Some(reason) = crate::sst::incomplete(dir) {
        return Err(format!("the database is incomplete: {reason}"));
    }
    let manifest = read_manifest(dir)?;
    let before = crate::sst::open(dir)?;
    if before.unreadable_log {
        return Err("a write-ahead log of the database could not be read".into());
    }
    let mut number = manifest.next_file_number;
    for entry in fs::read_dir(dir).map_err(|e| format!("cannot list {}: {e}", dir.display()))? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        let name = name.to_string_lossy();
        // `000123.log`, `MANIFEST-000124`, `OPTIONS-000125`: every file number is taken.
        let digits = name.rsplit(['-']).next().unwrap_or("").split('.').next().unwrap_or("");
        if let Ok(n) = digits.parse::<u64>() {
            number = number.max(n + 1);
        }
    }
    let sequence = before.last_sequence.max(manifest.last_sequence) + 1;
    let log = dir.join(format!("{number:06}.log"));
    let tmp = dir.join(format!("{number:06}.log.tontools-part"));
    let bytes = encode_records(&[encode_batch(sequence, ops)]);
    let written = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &log)?;
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all(); // the rename itself, where the platform allows it
        }
        Ok(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot write {}: {e}", log.display()));
    }

    let mut expected: BTreeMap<Vec<u8>, Vec<u8>> = before.entries;
    for op in ops {
        match op {
            Op::Put(k, v) => {
                expected.insert(k.clone(), v.clone());
            }
            Op::Delete(k) => {
                expected.remove(k);
            }
            Op::DeleteRange(a, b) => expected.retain(|k, _| !(k >= a && k < b)),
        }
    }
    let check = crate::sst::open(dir).and_then(|after| {
        if after.unreadable_log || after.log_batches != before.log_batches + 1 {
            Err("the new log was not read back".to_string())
        } else if after.entries != expected {
            Err("the database read back does not hold what was written".to_string())
        } else {
            Ok(())
        }
    });
    if let Err(e) = check {
        let _ = fs::remove_file(&log);
        return Err(format!("{e}; nothing was changed"));
    }
    Ok(Appended { log, sequence })
}

/// Writers for tests: the same formats, to build synthetic databases.
#[cfg(test)]
pub mod tests_support {
    use super::*;

    pub use super::{encode_batch, encode_records, put_slice, put_varint};

    /// A `MANIFEST` edit as RocksDB 10 writes it on open: comparator, a db id (safe to ignore),
    /// log, next file and last sequence numbers, then the new (`NewFile4`, with custom fields)
    /// and deleted files.
    pub fn encode_edit(log: u64, next_file: u64, last_seq: u64, added: &[u64], deleted: &[u64]) -> Vec<u8> {
        let mut e = Vec::new();
        put_varint(&mut e, 1);
        put_slice(&mut e, b"leveldb.BytewiseComparator");
        put_varint(&mut e, TAG_SAFE_IGNORE + 1);
        put_slice(&mut e, b"db-id");
        put_varint(&mut e, 2);
        put_varint(&mut e, log);
        put_varint(&mut e, 3);
        put_varint(&mut e, next_file);
        put_varint(&mut e, 4);
        put_varint(&mut e, last_seq);
        for &n in added {
            put_varint(&mut e, 103);
            put_varint(&mut e, 0);
            put_varint(&mut e, n);
            put_varint(&mut e, 1234);
            put_slice(&mut e, b"a\x01\0\0\0\0\0\0\0");
            put_slice(&mut e, b"z\x01\0\0\0\0\0\0\0");
            put_varint(&mut e, 1);
            put_varint(&mut e, 9);
            put_varint(&mut e, 13); // epoch number
            put_slice(&mut e, &[1]);
            put_varint(&mut e, 1);
        }
        for &n in deleted {
            put_varint(&mut e, 6);
            put_varint(&mut e, 0);
            put_varint(&mut e, n);
        }
        e
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;

    /// Read-only check on a real card: `TONTOOLS_CARD=/path/to/card cargo test real_card -- --ignored --nocapture`.
    /// For each project (and the device's working copy), whether its MANIFEST reads, and what the
    /// logs hold.
    #[test]
    #[ignore]
    fn real_card() {
        let card = std::path::PathBuf::from(std::env::var("TONTOOLS_CARD").expect("set TONTOOLS_CARD to the card root"));
        let mut dirs: Vec<std::path::PathBuf> = crate::project::list_projects(&card).unwrap();
        dirs.push(card.join(".system/active_project"));
        println!("active project: {:?}", crate::project::active_project_name(&card));
        for dir in dirs {
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            if let Some(reason) = crate::sst::incomplete(&dir) {
                println!("{name}: INCOMPLETE: {reason}");
                continue;
            }
            let manifest = match read_manifest(&dir) {
                Ok(m) => format!("MANIFEST ok: {} live tables, log {}, last seq {}", m.live_files.len(), m.log_number, m.last_sequence),
                Err(e) => format!("MANIFEST NOT READ: {e}"),
            };
            match crate::sst::open(&dir) {
                Ok(db) => println!(
                    "{name}: {manifest}; read {} tables, {} log batches, {} keys{}",
                    db.sst_files,
                    db.log_batches,
                    db.entries.len(),
                    if db.unreadable_log { ", LOG NOT READ" } else { "" }
                ),
                Err(e) => println!("{name}: {manifest}; OPEN FAILED: {e}"),
            }
        }
    }

    /// Relink on a real project: `TONTOOLS_RELINK=<card>/User/Projects/X TONTOOLS_RELINK_TO=User/…/a.wav
    /// cargo test real_relink -- --ignored --nocapture`. Points the project's first sample at that
    /// file of the card, then reads the project back. Only on a copy of a project.
    #[test]
    #[ignore]
    fn real_relink() {
        let dir = std::path::PathBuf::from(std::env::var("TONTOOLS_RELINK").expect("set TONTOOLS_RELINK to a copied project"));
        let root = dir.parent().unwrap().parent().unwrap().parent().unwrap();
        let to = std::env::var("TONTOOLS_RELINK_TO").unwrap_or_else(|_| {
            fs::write(root.join("User/tontools-relink.wav"), "test").unwrap();
            "User/tontools-relink.wav".into()
        });
        let before = crate::project::inspect(&dir).unwrap();
        let first = &before.samples[0];
        println!("{}: {} samples, sample {} = {}", before.version_tag, before.samples.len(), first.id, first.path);
        let db = crate::sst::open(&dir).unwrap();
        let log = crate::project::relink(&dir, &[crate::project::Relink { wavetable: false, id: first.id, path: to.clone() }]).unwrap();
        let after = crate::project::inspect(&dir).unwrap();
        let again = crate::sst::open(&dir).unwrap();
        println!("wrote {} ({} bytes), sequence {} after {}", log.display(), fs::metadata(&log).unwrap().len(), again.last_sequence, db.last_sequence);
        println!("sample {} = {}", first.id, after.samples.iter().find(|s| s.id == first.id).unwrap().path);
        let changed: Vec<_> = again.entries.iter().filter(|(k, v)| db.entries.get(*k) != Some(*v)).map(|(k, _)| String::from_utf8_lossy(k).into_owned()).collect();
        println!("keys changed: {changed:?}, keys before {} after {}", db.entries.len(), again.entries.len());
    }

    #[test]
    fn crc32c_matches_the_standard_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
        assert_ne!(mask(1), 1);
    }

    #[test]
    fn reassembles_records_across_blocks_and_stops_at_a_torn_tail() {
        let big: Vec<u8> = (0..BLOCK_SIZE * 2 + 100).map(|i| (i % 251) as u8).collect();
        // The second record leaves 3 bytes in the first block: zero padding before the third.
        let filler = vec![7u8; BLOCK_SIZE - HEADER - 3 - HEADER - 10];
        let recs = vec![vec![1u8; 10], filler, big.clone(), b"tail".to_vec()];
        let file = encode_records(&recs);
        let r = records(&file);
        assert!(r.complete);
        assert_eq!(r.records, recs);

        // Preallocated zeros after the data are not an error.
        let mut padded = file.clone();
        padded.extend(std::iter::repeat_n(0, 5000));
        assert_eq!(records(&padded), r);

        // A torn last fragment, then a flipped byte: reading stops before them.
        let torn = &file[..file.len() - 2];
        let t = records(torn);
        assert!(!t.complete);
        assert_eq!(t.records, recs[..3]);
        let mut bad = file.clone();
        let at = bad.len() - 1;
        bad[at] ^= 0xff;
        assert_eq!(records(&bad).records, recs[..3]);
    }

    #[test]
    fn decodes_write_batches_with_their_sequence_numbers() {
        let ops = [Op::Put(b"/a".to_vec(), b"1".to_vec()), Op::Delete(b"/b".to_vec()), Op::DeleteRange(b"/c".to_vec(), b"/d".to_vec())];
        let got = batch(&encode_batch(41, &ops)).unwrap();
        assert_eq!(got, vec![(41, ops[0].clone()), (42, ops[1].clone()), (43, ops[2].clone())]);

        // Another column family takes a sequence number but is left out; merges are refused.
        let mut rec = 7u64.to_le_bytes().to_vec();
        rec.extend_from_slice(&2u32.to_le_bytes());
        rec.extend_from_slice(&[0x05, 0x01]);
        put_slice(&mut rec, b"k");
        put_slice(&mut rec, b"v");
        rec.push(0x01);
        put_slice(&mut rec, b"k2");
        put_slice(&mut rec, b"v2");
        assert_eq!(batch(&rec).unwrap(), vec![(8, Op::Put(b"k2".to_vec(), b"v2".to_vec()))]);
        let mut merge = 1u64.to_le_bytes().to_vec();
        merge.extend_from_slice(&1u32.to_le_bytes());
        merge.push(0x02);
        put_slice(&mut merge, b"k");
        put_slice(&mut merge, b"v");
        assert!(batch(&merge).is_err());
    }

    #[test]
    fn reads_the_live_files_and_numbers_from_the_manifest() {
        let d = std::env::temp_dir().join(format!("tontools-wal-manifest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        // Open: files 7 and 9. A flush adds 12; a compaction merges 7 and 12 into 14.
        let edits = vec![encode_edit(10, 11, 500, &[7, 9], &[]), encode_edit(13, 14, 620, &[12], &[]), encode_edit(13, 16, 640, &[14], &[7, 12])];
        fs::write(d.join("MANIFEST-000005"), encode_records(&edits)).unwrap();
        fs::write(d.join("CURRENT"), "MANIFEST-000005\n").unwrap();
        let m = read_manifest(&d).unwrap();
        assert_eq!(m.live_files.iter().copied().collect::<Vec<_>>(), [9, 14]);
        assert_eq!((m.log_number, m.next_file_number, m.last_sequence), (13, 16, 640));
        assert!(m.replays_log(13) && m.replays_log(15) && !m.replays_log(10));

        // An unknown tag that is not safe to ignore fails the read.
        let mut odd = Vec::new();
        put_varint(&mut odd, 77);
        fs::write(d.join("MANIFEST-000005"), encode_records(&[odd])).unwrap();
        assert!(read_manifest(&d).is_err());
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(file_number(Path::new("/x/000123.sst")), Some(123));
        assert_eq!(file_number(Path::new("/x/LOG")), None);
    }
}
