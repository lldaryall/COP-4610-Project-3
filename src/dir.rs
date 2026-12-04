//! Directory handling: the on-disk 32-byte directory entry, name conversion,
//! looking entries up, resolving directory paths, and adding, renaming and
//! removing entries inside a directory's clusters.

use crate::fat32::{le_u16, le_u32, Fat32, FsResult, FAT32_MASK};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ATTR_VOLUME_ID: u8 = 0x08;
pub const ATTR_DIRECTORY: u8 = 0x10;
pub const ATTR_ARCHIVE: u8 = 0x20;
/// Attribute value that marks a long-file-name entry.
const ATTR_LONG_NAME: u8 = 0x0F;

pub const ENTRY_SIZE: usize = 32;
/// First name byte of a deleted entry.
const DELETED_MARK: u8 = 0xE5;
/// First name byte of the entry that ends a directory listing.
const END_MARK: u8 = 0x00;
/// Stand-in stored on disk when a real name starts with 0xE5.
const KANJI_E5: u8 = 0x05;

/// Characters (besides A-Z and 0-9) allowed in an 8.3 short name.
const SPECIAL_NAME_CHARS: &[u8] = b"!#$%&'()-@^_`{}~";

/// A 32-byte FAT32 directory entry, field for field as it is stored on disk.
#[derive(Clone, Copy, Default)]
pub struct DirEntry {
    pub name: [u8; 11],
    pub attr: u8,
    pub nt_reserved: u8,
    pub create_time_tenth: u8,
    pub create_time: u16,
    pub create_date: u16,
    pub access_date: u16,
    pub cluster_high: u16,
    pub write_time: u16,
    pub write_date: u16,
    pub cluster_low: u16,
    pub size: u32,
}

impl DirEntry {
    /// A new entry stamped with the current time.
    pub fn new(name: [u8; 11], attr: u8, cluster: u32, size: u32) -> DirEntry {
        let (date, time) = fat_timestamp();
        let mut entry = DirEntry {
            name,
            attr,
            create_time: time,
            create_date: date,
            access_date: date,
            write_time: time,
            write_date: date,
            size,
            ..DirEntry::default()
        };
        entry.set_entry_cluster(cluster);
        entry
    }

    /// Decodes the little-endian on-disk layout.
    pub fn from_bytes(raw: &[u8]) -> DirEntry {
        let mut name = [0u8; 11];
        name.copy_from_slice(&raw[0..11]);
        DirEntry {
            name,
            attr: raw[11],
            nt_reserved: raw[12],
            create_time_tenth: raw[13],
            create_time: le_u16(raw, 14),
            create_date: le_u16(raw, 16),
            access_date: le_u16(raw, 18),
            cluster_high: le_u16(raw, 20),
            write_time: le_u16(raw, 22),
            write_date: le_u16(raw, 24),
            cluster_low: le_u16(raw, 26),
            size: le_u32(raw, 28),
        }
    }

    /// Encodes the entry into its little-endian on-disk layout.
    pub fn to_bytes(&self) -> [u8; ENTRY_SIZE] {
        let mut raw = [0u8; ENTRY_SIZE];
        raw[0..11].copy_from_slice(&self.name);
        raw[11] = self.attr;
        raw[12] = self.nt_reserved;
        raw[13] = self.create_time_tenth;
        raw[14..16].copy_from_slice(&self.create_time.to_le_bytes());
        raw[16..18].copy_from_slice(&self.create_date.to_le_bytes());
        raw[18..20].copy_from_slice(&self.access_date.to_le_bytes());
        raw[20..22].copy_from_slice(&self.cluster_high.to_le_bytes());
        raw[22..24].copy_from_slice(&self.write_time.to_le_bytes());
        raw[24..26].copy_from_slice(&self.write_date.to_le_bytes());
        raw[26..28].copy_from_slice(&self.cluster_low.to_le_bytes());
        raw[28..32].copy_from_slice(&self.size.to_le_bytes());
        raw
    }

    /// First cluster of the entry's data (0 for an empty file).
    pub fn entry_cluster(&self) -> u32 {
        (((self.cluster_high as u32) << 16) | self.cluster_low as u32) & FAT32_MASK
    }

    pub fn set_entry_cluster(&mut self, cluster: u32) {
        self.cluster_high = (cluster >> 16) as u16;
        self.cluster_low = cluster as u16;
    }

    /// Stamps the entry with the current time as its last write.
    pub fn touch(&mut self) {
        let (date, time) = fat_timestamp();
        self.access_date = date;
        self.write_date = date;
        self.write_time = time;
    }

    pub fn is_dir(&self) -> bool {
        self.attr & ATTR_DIRECTORY != 0
    }
}

/// A directory entry found inside a directory, plus where it is stored.
#[derive(Clone)]
pub struct FoundEntry {
    pub entry: DirEntry,
    /// Name formatted for display, e.g. "FOO" or "FOO.TXT".
    pub name: String,
    /// Absolute byte offset of the 32-byte entry in the image.
    pub offset: u64,
    /// Offsets of long-file-name entries that belong to this entry.
    pub lfn_offsets: Vec<u64>,
}

impl FoundEntry {
    pub fn is_dir(&self) -> bool {
        self.entry.is_dir()
    }

    /// True for the special "." and ".." entries.
    pub fn is_dot(&self) -> bool {
        self.name == "." || self.name == ".."
    }

    pub fn first_cluster(&self) -> u32 {
        self.entry.entry_cluster()
    }

    pub fn size(&self) -> u32 {
        self.entry.size
    }
}

/// Converts a user-supplied name into the padded 11-byte form used on disk.
/// Like the original lookup helper, over-long parts are truncated.
pub fn format_short_name(input: &str) -> [u8; 11] {
    let mut out = [b' '; 11];
    if input == "." || input == ".." {
        out[..input.len()].copy_from_slice(input.as_bytes());
        return out;
    }
    let (base, ext) = match input.rfind('.') {
        Some(dot) => (&input[..dot], &input[dot + 1..]),
        None => (input, ""),
    };
    for (i, b) in base.bytes().take(8).enumerate() {
        out[i] = b.to_ascii_uppercase();
    }
    for (i, b) in ext.bytes().take(3).enumerate() {
        out[8 + i] = b.to_ascii_uppercase();
    }
    if out[0] == DELETED_MARK {
        out[0] = KANJI_E5;
    }
    out
}

/// Turns an 11-byte on-disk name into "BASE" or "BASE.EXT".
pub fn display_name(raw: &[u8; 11]) -> String {
    let mut base: Vec<u8> = raw[0..8].to_vec();
    if base[0] == KANJI_E5 {
        base[0] = DELETED_MARK;
    }
    let base = String::from_utf8_lossy(&base).trim_end().to_string();
    let ext = String::from_utf8_lossy(&raw[8..11]).trim_end().to_string();
    if ext.is_empty() {
        base
    } else {
        format!("{}.{}", base, ext)
    }
}

/// Validates a name for a new file or directory and returns its short form.
/// Unlike lookups, creation rejects names that would need truncating.
pub fn make_short_name(name: &str) -> FsResult<[u8; 11]> {
    if name == "." || name == ".." {
        return Err(format!("'{}' is a reserved name", name));
    }
    let upper = name.to_ascii_uppercase();
    let (base, ext) = match upper.split_once('.') {
        Some((b, e)) => (b, e),
        None => (upper.as_str(), ""),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 {
        return Err(format!("'{}' is not a valid name (max 8 characters)", name));
    }
    let valid_char = |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit()
        || SPECIAL_NAME_CHARS.contains(&c);
    if !base.bytes().chain(ext.bytes()).all(valid_char) {
        return Err(format!("'{}' contains characters not allowed in a FAT32 name", name));
    }
    Ok(format_short_name(&upper))
}

/// Lists all live short entries of the directory starting at `dir_cluster`.
/// Deleted entries, long-name entries, and the volume label are skipped.
pub fn read_dir(fs: &Fat32, dir_cluster: u32) -> FsResult<Vec<FoundEntry>> {
    let mut entries = Vec::new();
    let mut pending_lfn = Vec::new();
    for cluster in fs.cluster_chain(dir_cluster)? {
        let data = fs.read_cluster(cluster)?;
        let base = fs.cluster_offset(cluster);
        for (i, raw) in data.chunks_exact(ENTRY_SIZE).enumerate() {
            let offset = base + (i * ENTRY_SIZE) as u64;
            match raw[0] {
                END_MARK => return Ok(entries),
                DELETED_MARK => pending_lfn.clear(),
                _ if raw[11] & 0x3F == ATTR_LONG_NAME => pending_lfn.push(offset),
                _ if raw[11] & ATTR_VOLUME_ID != 0 => pending_lfn.clear(),
                _ => {
                    let entry = DirEntry::from_bytes(raw);
                    entries.push(FoundEntry {
                        entry,
                        name: display_name(&entry.name),
                        offset,
                        lfn_offsets: std::mem::take(&mut pending_lfn),
                    });
                }
            }
        }
    }
    Ok(entries)
}

/// Finds the entry called `name` in a directory by comparing the padded
/// 11-byte short names.
pub fn find_entry(fs: &Fat32, dir_cluster: u32, name: &str) -> FsResult<Option<FoundEntry>> {
    let target = format_short_name(name);
    Ok(read_dir(fs, dir_cluster)?.into_iter().find(|e| e.entry.name == target))
}

/// Resolves a directory path ("DIR", "..", "/A/B", ...) starting from the
/// current directory. Returns the directory's first cluster and its
/// canonical path such as "/" or "/A/B".
pub fn resolve_directory(
    fs: &Fat32,
    current_cluster: u32,
    cwd: &str,
    path: &str,
) -> FsResult<(u32, String)> {
    let root = fs.boot.root_cluster;
    let (mut cluster, mut built) = if path.starts_with('/') {
        (root, String::from("/"))
    } else {
        (current_cluster, cwd.to_string())
    };

    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part == "." {
            continue;
        }
        if part == ".." {
            // The root has no ".." entry; going up from it stays at the root.
            if let Some(parent) = find_entry(fs, cluster, "..")? {
                let parent_cluster = parent.first_cluster();
                cluster = if parent_cluster == 0 { root } else { parent_cluster };
            }
            match built.rfind('/') {
                Some(slash) if slash > 0 => built.truncate(slash),
                _ => built = String::from("/"),
            }
            continue;
        }
        let entry = find_entry(fs, cluster, part)?
            .ok_or_else(|| format!("'{}' does not exist", part))?;
        if !entry.is_dir() {
            return Err(format!("'{}' is not a directory", part));
        }
        cluster = entry.first_cluster();
        if built != "/" {
            built.push('/');
        }
        built.push_str(&entry.name);
    }
    Ok((cluster, built))
}

/// Stores `entry` in the first free slot of the directory, growing the
/// directory by one cluster if it is full. Returns the entry's offset.
pub fn add_entry(fs: &mut Fat32, dir_cluster: u32, entry: &DirEntry) -> FsResult<u64> {
    let chain = fs.cluster_chain(dir_cluster)?;
    for &cluster in &chain {
        let data = fs.read_cluster(cluster)?;
        let slot = data
            .chunks_exact(ENTRY_SIZE)
            .position(|raw| raw[0] == END_MARK || raw[0] == DELETED_MARK);
        if let Some(index) = slot {
            let offset = fs.cluster_offset(cluster) + (index * ENTRY_SIZE) as u64;
            save_entry(fs, offset, entry)?;
            return Ok(offset);
        }
    }
    // Directory is full: the new cluster comes back zeroed, which also
    // provides the end-of-directory marker after our entry.
    let added = fs.allocate_free_cluster()?;
    if let Err(msg) = fs.fat_set(chain[chain.len() - 1], added) {
        let _ = fs.free_cluster_chain(added);
        return Err(msg);
    }
    let offset = fs.cluster_offset(added);
    save_entry(fs, offset, entry)?;
    Ok(offset)
}

/// Reads the entry stored at `offset`.
pub fn read_entry(fs: &Fat32, offset: u64) -> FsResult<DirEntry> {
    let mut raw = [0u8; ENTRY_SIZE];
    fs.read_bytes(offset, &mut raw)?;
    Ok(DirEntry::from_bytes(&raw))
}

/// Writes `entry` back to `offset`.
pub fn save_entry(fs: &Fat32, offset: u64, entry: &DirEntry) -> FsResult<()> {
    fs.write_bytes(offset, &entry.to_bytes())
}

/// Marks an entry (and its long-name entries) as deleted.
pub fn remove_entry(fs: &Fat32, found: &FoundEntry) -> FsResult<()> {
    fs.write_bytes(found.offset, &[DELETED_MARK])?;
    remove_lfn_entries(fs, found)
}

/// Gives an entry a new short name in place.
pub fn rename_entry(fs: &Fat32, found: &FoundEntry, name: &[u8; 11]) -> FsResult<()> {
    fs.write_bytes(found.offset, name)?;
    // The old long name would no longer match, so drop it.
    remove_lfn_entries(fs, found)
}

fn remove_lfn_entries(fs: &Fat32, found: &FoundEntry) -> FsResult<()> {
    for &offset in &found.lfn_offsets {
        fs.write_bytes(offset, &[DELETED_MARK])?;
    }
    Ok(())
}

/// Current UTC time encoded as FAT (date, time) words.
fn fat_timestamp() -> (u16, u16) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    let date = (((year - 1980).clamp(0, 127) as u16) << 9) | ((month as u16) << 5) | day as u16;
    let time = (((rem / 3600) as u16) << 11) | ((((rem % 3600) / 60) as u16) << 5)
        | ((rem % 60) / 2) as u16;
    (date, time)
}

/// Converts days since 1970-01-01 to a (year, month, day) civil date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}
