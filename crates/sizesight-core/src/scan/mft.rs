//! NTFS Master File Table reader.
//!
//! Opens the raw volume (`\\.\C:`, requires administrator rights), locates the
//! `$MFT` from the boot sector, streams it in large sequential reads and parses
//! every FILE record for its name, parent, size and modification time. The tree
//! is then assembled from parent references in one pass. This is typically an
//! order of magnitude faster than enumerating directories.

use super::ScanState;
use crate::tree::{NodeId, Tree, flags};
use std::sync::atomic::Ordering;

const ROOT_RECORD: u64 = 5;
const REF_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const CHUNK: usize = 8 << 20;

const ATTR_STANDARD_INFORMATION: u32 = 0x10;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_END: u32 = 0xFFFF_FFFF;

const NS_DOS: u8 = 2;

/// Whether the MFT engine can be used for `root` (an NTFS drive root we can open raw).
pub fn can_use(root: &str) -> bool {
    let b = root.as_bytes();
    if !(b.len() == 3 && b[1] == b':' && b[2] == b'\\' && b[0].is_ascii_alphabetic()) {
        return false;
    }
    sys::open_volume(b[0] as char).is_ok_and(|v| read_boot(&v).is_ok())
}

pub fn scan(root: &str, st: &ScanState) -> Result<(), String> {
    let letter = root.as_bytes()[0] as char;
    let vol = sys::open_volume(letter).map_err(|e| e.to_string())?;
    let boot = read_boot(&vol)?;

    // Record 0 is $MFT itself; its $DATA attribute tells where the MFT lives.
    let mut rec0 = vec![0u8; boot.record_size];
    sys::read_at(&vol, boot.mft_lcn * boot.cluster, &mut rec0).map_err(|e| e.to_string())?;
    if !apply_fixup(&mut rec0, boot.sector) {
        return Err("registro $MFT inválido".into());
    }
    let (runs, mft_size) = mft_data_runs(&rec0).ok_or("runs do $MFT não encontrados")?;
    let total = (mft_size / boot.record_size as u64) as usize;
    st.progress.records_total.store(total as u64, Ordering::Relaxed);

    let mut recs = Records::with_capacity(total);
    let mut buf = vec![0u8; CHUNK];
    let mut rec_no: u64 = 0;
    'runs: for (lcn, clusters) in runs {
        let mut remaining = clusters * boot.cluster;
        let mut offset = lcn * boot.cluster;
        while remaining > 0 {
            if st.is_cancelled() {
                return Ok(());
            }
            let n = remaining.min(CHUNK as u64) as usize;
            let chunk = &mut buf[..n];
            sys::read_at(&vol, offset, chunk).map_err(|e| e.to_string())?;
            for rec in chunk.chunks_exact_mut(boot.record_size) {
                if rec_no as usize >= total {
                    break 'runs;
                }
                recs.parse(rec_no, rec, boot.sector);
                rec_no += 1;
            }
            offset += n as u64;
            remaining -= n as u64;
            st.progress.records_done.store(rec_no, Ordering::Relaxed);
        }
    }

    let tree = recs.build(root, st);
    *st.tree.write() = tree;
    Ok(())
}

// ---------------------------------------------------------------------------

struct Boot {
    sector: usize,
    cluster: u64,
    mft_lcn: u64,
    record_size: usize,
}

fn read_boot(vol: &sys::Volume) -> Result<Boot, String> {
    let mut b = [0u8; 512];
    sys::read_at(vol, 0, &mut b).map_err(|e| e.to_string())?;
    parse_boot(&b)
}

fn parse_boot(b: &[u8]) -> Result<Boot, String> {
    if &b[3..11] != b"NTFS    " {
        return Err("o volume não é NTFS".into());
    }
    let sector = u16le(b, 0x0B) as usize;
    let spc = b[0x0D] as u64;
    let cluster = sector as u64 * spc;
    let mft_lcn = u64le(b, 0x30);
    let cpr = b[0x40] as i8;
    let record_size = if cpr > 0 { cpr as usize * cluster as usize } else { 1usize << (-(cpr as i32)) };
    if sector < 256 || cluster == 0 || !(256..=65536).contains(&record_size) || record_size % sector != 0 {
        return Err("setor de boot NTFS inesperado".into());
    }
    Ok(Boot { sector, cluster, mft_lcn, record_size })
}

#[inline]
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
#[inline]
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
#[inline]
fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Applies the update-sequence fixup in place. Returns false for corrupt / non-FILE records.
fn apply_fixup(rec: &mut [u8], sector: usize) -> bool {
    if rec.len() < 48 || &rec[0..4] != b"FILE" {
        return false;
    }
    let usa_off = u16le(rec, 4) as usize;
    let usa_cnt = u16le(rec, 6) as usize;
    if usa_cnt == 0 || usa_off + usa_cnt * 2 > rec.len() {
        return false;
    }
    let usn = [rec[usa_off], rec[usa_off + 1]];
    for i in 1..usa_cnt {
        let pos = i * sector - 2;
        if pos + 2 > rec.len() {
            break;
        }
        if rec[pos..pos + 2] != usn {
            return false;
        }
        rec[pos] = rec[usa_off + i * 2];
        rec[pos + 1] = rec[usa_off + i * 2 + 1];
    }
    true
}

/// Decodes a non-resident attribute's mapping pairs into `(lcn, length)` runs.
/// Sparse runs are skipped.
fn decode_runs(mut p: &[u8]) -> Vec<(u64, u64)> {
    let mut runs = Vec::new();
    let mut lcn: i64 = 0;
    while let Some(&h) = p.first() {
        if h == 0 {
            break;
        }
        let len_n = (h & 0x0F) as usize;
        let off_n = (h >> 4) as usize;
        if len_n == 0 || len_n > 8 || off_n > 8 || p.len() < 1 + len_n + off_n {
            break;
        }
        let mut len: u64 = 0;
        for i in 0..len_n {
            len |= (p[1 + i] as u64) << (8 * i);
        }
        if off_n > 0 {
            let mut off: i64 = 0;
            for i in 0..off_n {
                off |= (p[1 + len_n + i] as i64) << (8 * i);
            }
            // sign-extend
            let shift = 64 - 8 * off_n as u32;
            off = (off << shift) >> shift;
            lcn += off;
            runs.push((lcn as u64, len));
        }
        p = &p[1 + len_n + off_n..];
    }
    runs
}

/// Iterates the attributes of a fixed-up FILE record: `(type, attr_bytes)`.
fn attributes(rec: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut off = u16le(rec, 0x14) as usize;
    std::iter::from_fn(move || {
        if off + 16 > rec.len() {
            return None;
        }
        let ty = u32le(rec, off);
        if ty == ATTR_END {
            return None;
        }
        let len = u32le(rec, off + 4) as usize;
        if len < 16 || off + len > rec.len() {
            return None;
        }
        let a = &rec[off..off + len];
        off += len;
        Some((ty, a))
    })
}

fn resident_value(a: &[u8]) -> Option<&[u8]> {
    if a[8] != 0 || a.len() < 0x18 {
        return None;
    }
    let len = u32le(a, 0x10) as usize;
    let off = u16le(a, 0x14) as usize;
    a.get(off..off + len)
}

fn mft_data_runs(rec0: &[u8]) -> Option<(Vec<(u64, u64)>, u64)> {
    for (ty, a) in attributes(rec0) {
        if ty == ATTR_DATA && a[8] != 0 && a[9] == 0 {
            let size = u64le(a, 0x30);
            let runs_off = u16le(a, 0x20) as usize;
            return Some((decode_runs(a.get(runs_off..)?), size));
        }
    }
    None
}

#[derive(Default, Clone)]
struct Rec {
    parent: u64,
    size: u64,
    alloc: u64,
    mtime: u64,
    name_off: u32,
    name_len: u32,
    /// FILE_NAME namespace of the stored name; 0xFF = no name yet.
    ns: u8,
    used: bool,
    dir: bool,
}

struct Records {
    recs: Vec<Rec>,
    names: String,
}

impl Records {
    fn with_capacity(n: usize) -> Self {
        Records { recs: vec![Rec { ns: 0xFF, ..Default::default() }; n], names: String::with_capacity(n * 16) }
    }

    fn parse(&mut self, rec_no: u64, rec: &mut [u8], sector: usize) {
        if !apply_fixup(rec, sector) {
            return;
        }
        let fl = u16le(rec, 0x16);
        if fl & 1 == 0 {
            return; // not in use
        }
        let base = u64le(rec, 0x20) & REF_MASK;
        let target = if base != 0 { base } else { rec_no } as usize;
        if target >= self.recs.len() {
            return;
        }
        if base == 0 {
            let r = &mut self.recs[target];
            r.used = true;
            r.dir = fl & 2 != 0;
        }
        for (ty, a) in attributes(rec) {
            match ty {
                ATTR_STANDARD_INFORMATION => {
                    if let Some(v) = resident_value(a).filter(|v| v.len() >= 16) {
                        self.recs[target].mtime = u64le(v, 8);
                    }
                }
                ATTR_FILE_NAME => {
                    let Some(v) = resident_value(a).filter(|v| v.len() >= 0x42) else { continue };
                    let nlen = v[0x40] as usize;
                    let ns = v[0x41];
                    if v.len() < 0x42 + nlen * 2 {
                        continue;
                    }
                    let cur = self.recs[target].ns;
                    // Prefer a long (Win32 / POSIX) name; keep the first one for hard links.
                    let better = cur == 0xFF || (cur == NS_DOS && ns != NS_DOS);
                    if !better {
                        continue;
                    }
                    let units =
                        v[0x42..0x42 + nlen * 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]]));
                    let off = self.names.len();
                    self.names.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')));
                    let r = &mut self.recs[target];
                    r.parent = u64le(v, 0) & REF_MASK;
                    r.name_off = off as u32;
                    r.name_len = (self.names.len() - off) as u32;
                    r.ns = ns;
                }
                ATTR_DATA if a[9] == 0 => {
                    let r = &mut self.recs[target];
                    if a[8] == 0 {
                        r.size = u32le(a, 0x10) as u64;
                        r.alloc = 0; // resident: lives inside the MFT record
                    } else if a.len() >= 0x40 && u64le(a, 0x10) == 0 {
                        // first extent carries the sizes
                        r.alloc = u64le(a, 0x28);
                        r.size = u64le(a, 0x30);
                        let compressed = u16le(a, 0x0C) & 0x00FF != 0;
                        let sparse = u16le(a, 0x0C) & 0x8000 != 0;
                        if (compressed || sparse) && a.len() >= 0x48 {
                            r.alloc = u64le(a, 0x40);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn build(self, root: &str, st: &ScanState) -> Tree {
        let mut tree = Tree::new(root);
        let n = self.recs.len();
        let mut map: Vec<NodeId> = vec![crate::tree::NONE; n];
        if (ROOT_RECORD as usize) < n {
            map[ROOT_RECORD as usize] = Tree::ROOT;
        }
        let (mut files, mut bytes, mut dirs) = (0u64, 0u64, 0u64);
        for (i, r) in self.recs.iter().enumerate() {
            if !r.used || r.ns == 0xFF || i as u64 == ROOT_RECORD {
                continue;
            }
            let name = &self.names[r.name_off as usize..(r.name_off + r.name_len) as usize];
            let mut fl = if r.dir { flags::DIR } else { 0 };
            if name.starts_with('$') && i < 32 {
                fl |= flags::SYSTEM;
            }
            let (size, alloc) = if r.dir { (0, 0) } else { (r.size, r.alloc) };
            map[i] = tree.bulk_push(name, size, alloc, r.mtime, fl);
            if r.dir {
                dirs += 1;
            } else {
                files += 1;
                bytes += r.size;
            }
        }
        for (i, r) in self.recs.iter().enumerate() {
            let id = map[i];
            if id == crate::tree::NONE || id == Tree::ROOT {
                continue;
            }
            let p = r.parent as usize;
            if p < n && p != i && map[p] != crate::tree::NONE && self.recs[p].dir {
                tree.link(id, map[p]);
            }
        }
        tree.finish_bulk();
        st.progress.files.store(files, Ordering::Relaxed);
        st.progress.dirs.store(dirs, Ordering::Relaxed);
        st.progress.bytes.store(bytes, Ordering::Relaxed);
        tree
    }
}

#[cfg(windows)]
mod sys {
    use std::fs::File;
    use std::os::windows::fs::FileExt;

    pub type Volume = File;

    pub fn open_volume(letter: char) -> std::io::Result<File> {
        std::fs::OpenOptions::new().read(true).open(format!("\\\\.\\{}:", letter.to_ascii_uppercase()))
    }

    pub fn read_at(v: &File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
        while !buf.is_empty() {
            let n = v.seek_read(buf, offset)?;
            if n == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod sys {
    pub type Volume = std::fs::File;
    pub fn open_volume(_letter: char) -> std::io::Result<Volume> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn read_at(_v: &Volume, _offset: u64, _buf: &mut [u8]) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTOR: usize = 512;
    const REC: usize = 1024;

    /// Builds a minimal fixed-up FILE record with the given attributes.
    fn record(flags: u16, base: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vec![0u8; REC];
        r[0..4].copy_from_slice(b"FILE");
        r[4..6].copy_from_slice(&0x30u16.to_le_bytes()); // usa offset
        r[6..8].copy_from_slice(&3u16.to_le_bytes()); // usn + 2 sectors
        r[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes()); // first attribute
        r[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
        r[0x20..0x28].copy_from_slice(&base.to_le_bytes());
        let mut off = 0x38;
        for a in attrs {
            r[off..off + a.len()].copy_from_slice(a);
            off += a.len();
        }
        r[off..off + 4].copy_from_slice(&ATTR_END.to_le_bytes());
        // update sequence: usn = 0xABCD, stash real sector tails
        let usn = [0xCD, 0xAB];
        r[0x30..0x32].copy_from_slice(&usn);
        for i in 1..3 {
            let pos = i * SECTOR - 2;
            let (a, b) = (r[pos], r[pos + 1]);
            r[0x30 + i * 2] = a;
            r[0x30 + i * 2 + 1] = b;
            r[pos..pos + 2].copy_from_slice(&usn);
        }
        r
    }

    fn resident(ty: u32, value: &[u8]) -> Vec<u8> {
        let len = (0x18 + value.len()).next_multiple_of(8);
        let mut a = vec![0u8; len];
        a[0..4].copy_from_slice(&ty.to_le_bytes());
        a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        a[0x10..0x14].copy_from_slice(&(value.len() as u32).to_le_bytes());
        a[0x14..0x16].copy_from_slice(&0x18u16.to_le_bytes());
        a[0x18..0x18 + value.len()].copy_from_slice(value);
        a
    }

    fn file_name(parent: u64, name: &str, ns: u8) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut v = vec![0u8; 0x42 + units.len() * 2];
        v[0..8].copy_from_slice(&(parent | (7u64 << 48)).to_le_bytes()); // with sequence number
        v[0x40] = units.len() as u8;
        v[0x41] = ns;
        for (i, u) in units.iter().enumerate() {
            v[0x42 + i * 2..0x44 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        resident(ATTR_FILE_NAME, &v)
    }

    fn std_info(mtime: u64) -> Vec<u8> {
        let mut v = vec![0u8; 0x48];
        v[8..16].copy_from_slice(&mtime.to_le_bytes());
        resident(ATTR_STANDARD_INFORMATION, &v)
    }

    fn nonresident_data(size: u64, alloc: u64) -> Vec<u8> {
        let mut a = vec![0u8; 0x48];
        a[0..4].copy_from_slice(&ATTR_DATA.to_le_bytes());
        a[4..8].copy_from_slice(&0x48u32.to_le_bytes());
        a[8] = 1;
        a[0x20..0x22].copy_from_slice(&0x40u16.to_le_bytes());
        a[0x28..0x30].copy_from_slice(&alloc.to_le_bytes());
        a[0x30..0x38].copy_from_slice(&size.to_le_bytes());
        a[0x40] = 0x11; // one run: 1 byte len, 1 byte offset
        a[0x41] = 4;
        a[0x42] = 0x20;
        a
    }

    #[test]
    fn decodes_runs() {
        // len=0x18 @ lcn 0x5634, then len=0x10 @ +(-0x10) (negative), then sparse len 4, end
        let runs = decode_runs(&[0x21, 0x18, 0x34, 0x56, 0x11, 0x10, 0xF0, 0x01, 0x04, 0x00]);
        assert_eq!(runs, vec![(0x5634, 0x18), (0x5624, 0x10)]);
    }

    #[test]
    fn fixup_roundtrip_and_detect_corruption() {
        let mut r = record(1, 0, &[]);
        assert!(apply_fixup(&mut r.clone(), SECTOR));
        r[SECTOR - 2] = 0;
        assert!(!apply_fixup(&mut r, SECTOR));
    }

    #[test]
    fn parses_records_into_tree() {
        let mut recs = Records::with_capacity(40);
        let mut root = record(3, 0, &[std_info(1), file_name(5, ".", 3)]);
        recs.parse(5, &mut root, SECTOR);
        let mut dir = record(3, 0, &[file_name(5, "PROGRA~1", NS_DOS), file_name(5, "Program Files", 1)]);
        recs.parse(30, &mut dir, SECTOR);
        let mut big = record(1, 0, &[std_info(99), file_name(30, "big.iso", 3), nonresident_data(10_000, 12_288)]);
        recs.parse(31, &mut big, SECTOR);
        let mut small = record(1, 0, &[file_name(5, "note.txt", 1), resident(ATTR_DATA, b"hello")]);
        recs.parse(32, &mut small, SECTOR);
        // extension record carrying the data of record 33
        let mut base = record(1, 0, &[file_name(5, "frag.bin", 1)]);
        recs.parse(33, &mut base, SECTOR);
        let mut ext = record(1, 33, &[nonresident_data(500, 4096)]);
        recs.parse(34, &mut ext, SECTOR);
        // deleted record is ignored
        let mut del = record(0, 0, &[file_name(5, "gone.txt", 1), resident(ATTR_DATA, b"xx")]);
        recs.parse(35, &mut del, SECTOR);

        let st = crate::scan::start_idle_for_tests();
        let tree = recs.build("C:\\", &st);
        assert_eq!(tree.root().size, 10_000 + 5 + 500);
        assert_eq!(tree.root().files, 3);
        let names: Vec<_> = tree.children(Tree::ROOT).map(|c| tree.name(c).to_string()).collect();
        assert!(names.contains(&"Program Files".to_string()), "{names:?}");
        assert!(!names.contains(&"gone.txt".to_string()));
        let pf = tree.children(Tree::ROOT).find(|c| tree.name(*c) == "Program Files").unwrap();
        assert_eq!(tree.node(pf).alloc, 12_288);
        assert_eq!(tree.node(pf).mtime, 99);
        let iso = tree.children(pf).next().unwrap();
        assert_eq!(tree.path(iso), "C:\\Program Files\\big.iso");
    }

    #[test]
    fn boot_sector() {
        let mut b = [0u8; 512];
        b[3..11].copy_from_slice(b"NTFS    ");
        b[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        b[0x0D] = 8;
        b[0x30..0x38].copy_from_slice(&786_432u64.to_le_bytes());
        b[0x40] = 0xF6; // -10 → 1024 bytes
        let boot = parse_boot(&b).unwrap();
        assert_eq!((boot.cluster, boot.record_size, boot.mft_lcn), (4096, 1024, 786_432));
    }
}
