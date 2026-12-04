//! Low-level access to a FAT32 image: mounting and validating the boot
//! sector, FAT table reads/writes, and cluster allocation and I/O.
//! Higher layers (directories, files) are built on these primitives.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;

/// Every fallible operation returns a descriptive error message.
pub type FsResult<T> = Result<T, String>;

/// Only the low 28 bits of a FAT32 entry are meaningful.
pub const FAT32_MASK: u32 = 0x0FFF_FFFF;
/// Value written to mark the last cluster of a chain.
pub const END_OF_CHAIN: u32 = 0x0FFF_FFFF;
/// Any entry at or above this value marks the end of a chain.
pub const END_OF_CHAIN_MIN: u32 = 0x0FFF_FFF8;
/// A FAT entry of zero means the cluster is free.
const FREE_CLUSTER: u32 = 0;

/// FSInfo sector signatures (used to validate before touching it).
const FSINFO_LEAD_SIG: u32 = 0x4161_5252;
const FSINFO_STRUCT_SIG: u32 = 0x6141_7272;
/// "Unknown" value for the FSInfo free-cluster count.
const FSINFO_UNKNOWN: u32 = 0xFFFF_FFFF;
/// Offset of the free-cluster count inside the FSInfo sector.
const FSINFO_FREE_COUNT: u64 = 488;

/// The fields of the BIOS Parameter Block that this program relies on.
pub struct BootSector {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub reserved_sectors: u32,
    pub fat_count: u32,
    pub sectors_per_fat: u32,
    pub root_cluster: u32,
    pub total_sectors: u32,
    pub fs_info_sector: u32,
}

impl BootSector {
    /// Reads the BPB fields out of the first sector of the image.
    fn parse(boot: &[u8]) -> BootSector {
        BootSector {
            bytes_per_sector: le_u16(boot, 11) as u32,
            sectors_per_cluster: boot[13] as u32,
            reserved_sectors: le_u16(boot, 14) as u32,
            fat_count: boot[16] as u32,
            total_sectors: le_u32(boot, 32),
            sectors_per_fat: le_u32(boot, 36),
            root_cluster: le_u32(boot, 44),
            fs_info_sector: le_u16(boot, 48) as u32,
        }
    }

    /// Size of one cluster in bytes.
    pub fn cluster_size(&self) -> u32 {
        self.bytes_per_sector * self.sectors_per_cluster
    }

    /// Byte offset of the first FAT.
    fn fat_offset(&self) -> u64 {
        self.reserved_sectors as u64 * self.bytes_per_sector as u64
    }

    /// First sector of the data region (cluster 2 starts here).
    pub fn first_data_sector(&self) -> u32 {
        self.reserved_sectors + self.fat_count * self.sectors_per_fat
    }

    /// Number of clusters in the data region.
    pub fn total_clusters(&self) -> u32 {
        let data_sectors = self.total_sectors.saturating_sub(self.first_data_sector());
        data_sectors / self.sectors_per_cluster
    }

    /// Number of 32-bit entries that fit in one FAT.
    pub fn fat_entries(&self) -> u32 {
        self.sectors_per_fat * self.bytes_per_sector / 4
    }
}

/// A mounted FAT32 image.
pub struct Fat32 {
    image: File,
    pub boot: BootSector,
    pub image_size: u64,
    /// Byte offset of a valid FSInfo sector, if the image has one.
    fsinfo_offset: Option<u64>,
}

impl Fat32 {
    /// Opens the image read/write, then reads and validates its boot sector.
    pub fn mount_image(path: &str) -> FsResult<Fat32> {
        let image = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| format!("cannot open image '{}'", path))?;
        let image_size = image
            .metadata()
            .map_err(|_| "image is too small or unreadable".to_string())?
            .len();
        let mut boot = [0u8; 512];
        if image_size < 512 || image.read_exact_at(&mut boot, 0).is_err() {
            return Err("image is too small or unreadable".to_string());
        }

        let bpb = BootSector::parse(&boot);
        let spc = bpb.sectors_per_cluster;
        let fat_region_end = bpb.fat_offset()
            + bpb.fat_count as u64 * bpb.sectors_per_fat as u64 * bpb.bytes_per_sector as u64;
        if boot[510] != 0x55
            || boot[511] != 0xAA
            || bpb.bytes_per_sector < 512
            || spc == 0
            || !spc.is_power_of_two()
            || bpb.reserved_sectors == 0
            || bpb.fat_count == 0
            || bpb.sectors_per_fat == 0
            || bpb.root_cluster < 2
            || bpb.total_sectors as u64 * bpb.bytes_per_sector as u64 > image_size
            || fat_region_end > image_size
        {
            return Err("invalid or unsupported FAT32 boot sector".to_string());
        }

        let mut fs = Fat32 { image, boot: bpb, image_size, fsinfo_offset: None };
        fs.fsinfo_offset = fs.locate_fsinfo()?;
        Ok(fs)
    }

    /// Reads `buf.len()` bytes starting at absolute byte `offset`.
    pub fn read_bytes(&self, offset: u64, buf: &mut [u8]) -> FsResult<()> {
        self.image
            .read_exact_at(buf, offset)
            .map_err(|e| format!("image read failed at byte {}: {}", offset, e))
    }

    /// Writes `data` starting at absolute byte `offset`.
    pub fn write_bytes(&self, offset: u64, data: &[u8]) -> FsResult<()> {
        self.image
            .write_all_at(data, offset)
            .map_err(|e| format!("image write failed at byte {}: {}", offset, e))
    }

    /// True if `cluster` addresses a real cluster in the data region.
    pub fn is_valid_cluster(&self, cluster: u32) -> bool {
        let last = self.boot.total_clusters() + 1;
        cluster >= 2 && cluster <= last && cluster < self.boot.fat_entries()
    }

    /// Absolute byte offset of the first byte of `cluster`.
    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        let data_sector = self.boot.first_data_sector() as u64
            + (cluster as u64 - 2) * self.boot.sectors_per_cluster as u64;
        data_sector * self.boot.bytes_per_sector as u64
    }

    /// Absolute byte offset of `cluster`'s entry inside FAT number `fat_index`.
    fn fat_entry_offset(&self, fat_index: u32, cluster: u32) -> u64 {
        let fat_bytes = self.boot.sectors_per_fat as u64 * self.boot.bytes_per_sector as u64;
        self.boot.fat_offset() + fat_index as u64 * fat_bytes + cluster as u64 * 4
    }

    /// Reads the (masked) FAT entry for `cluster` from the first FAT.
    pub fn fat_get(&self, cluster: u32) -> FsResult<u32> {
        let mut raw = [0u8; 4];
        self.read_bytes(self.fat_entry_offset(0, cluster), &mut raw)?;
        Ok(u32::from_le_bytes(raw) & FAT32_MASK)
    }

    /// Writes `value` into `cluster`'s entry in every FAT copy, keeping
    /// the reserved top four bits intact.
    pub fn fat_set(&mut self, cluster: u32, value: u32) -> FsResult<()> {
        let was_free = self.fat_get(cluster)? == FREE_CLUSTER;
        let now_free = value & FAT32_MASK == FREE_CLUSTER;
        for fat_index in 0..self.boot.fat_count {
            let offset = self.fat_entry_offset(fat_index, cluster);
            let mut raw = [0u8; 4];
            self.read_bytes(offset, &mut raw)?;
            let old = u32::from_le_bytes(raw);
            let new = (old & !FAT32_MASK) | (value & FAT32_MASK);
            self.write_bytes(offset, &new.to_le_bytes())?;
        }
        match (was_free, now_free) {
            (true, false) => self.adjust_free_count(-1),
            (false, true) => self.adjust_free_count(1),
            _ => Ok(()),
        }
    }

    /// Returns every cluster of the chain beginning at `start`, in order.
    pub fn cluster_chain(&self, start: u32) -> FsResult<Vec<u32>> {
        let mut chain = Vec::new();
        let mut cluster = start;
        loop {
            if !self.is_valid_cluster(cluster) {
                return Err(format!("corrupt cluster chain (cluster {})", cluster));
            }
            if chain.len() > self.boot.total_clusters() as usize {
                return Err("corrupt cluster chain (loop detected)".to_string());
            }
            chain.push(cluster);
            let next = self.fat_get(cluster)?;
            if next >= END_OF_CHAIN_MIN {
                return Ok(chain);
            }
            cluster = next;
        }
    }

    /// Reads one whole cluster.
    pub fn read_cluster(&self, cluster: u32) -> FsResult<Vec<u8>> {
        let mut buf = vec![0u8; self.boot.cluster_size() as usize];
        self.read_bytes(self.cluster_offset(cluster), &mut buf)?;
        Ok(buf)
    }

    /// Finds a free cluster, marks it as the end of a chain and fills it
    /// with zeros. The caller links it into a chain with `fat_set`.
    pub fn allocate_free_cluster(&mut self) -> FsResult<u32> {
        let fat_bytes = (self.boot.sectors_per_fat * self.boot.bytes_per_sector) as usize;
        let mut fat = vec![0u8; fat_bytes];
        self.read_bytes(self.fat_entry_offset(0, 0), &mut fat)?;

        let last = (self.boot.total_clusters() + 1).min(self.boot.fat_entries() - 1);
        let free = (2..=last).find(|&c| le_u32(&fat, c as usize * 4) & FAT32_MASK == FREE_CLUSTER);
        let cluster = free.ok_or_else(|| "disk full: no free clusters left".to_string())?;

        self.fat_set(cluster, END_OF_CHAIN)?;
        let zeros = vec![0u8; self.boot.cluster_size() as usize];
        self.write_bytes(self.cluster_offset(cluster), &zeros)?;
        Ok(cluster)
    }

    /// Marks every cluster in the chain starting at `first_cluster` as free.
    pub fn free_cluster_chain(&mut self, first_cluster: u32) -> FsResult<()> {
        if first_cluster == FREE_CLUSTER {
            return Ok(());
        }
        // Walk the whole chain first so a corrupt chain leaves the FAT untouched.
        let chain = self.cluster_chain(first_cluster)?;
        chain.into_iter().try_for_each(|cluster| self.fat_set(cluster, FREE_CLUSTER))
    }

    /// Returns the byte offset of the FSInfo sector if it is present and valid.
    fn locate_fsinfo(&self) -> FsResult<Option<u64>> {
        let sector = self.boot.fs_info_sector;
        if sector == 0 || sector >= self.boot.reserved_sectors {
            return Ok(None);
        }
        let base = sector as u64 * self.boot.bytes_per_sector as u64;
        let mut buf = [0u8; 512];
        self.read_bytes(base, &mut buf)?;
        if le_u32(&buf, 0) != FSINFO_LEAD_SIG || le_u32(&buf, 484) != FSINFO_STRUCT_SIG {
            return Ok(None);
        }
        Ok(Some(base))
    }

    /// Keeps the FSInfo free-cluster count in step with FAT changes.
    /// A count of 0xFFFFFFFF means "unknown" and is left alone.
    fn adjust_free_count(&mut self, delta: i64) -> FsResult<()> {
        let base = match self.fsinfo_offset {
            Some(base) => base,
            None => return Ok(()),
        };
        let mut raw = [0u8; 4];
        self.read_bytes(base + FSINFO_FREE_COUNT, &mut raw)?;
        let count = u32::from_le_bytes(raw);
        if count == FSINFO_UNKNOWN {
            return Ok(());
        }
        let updated = (count as i64 + delta).clamp(0, self.boot.total_clusters() as i64) as u32;
        self.write_bytes(base + FSINFO_FREE_COUNT, &updated.to_le_bytes())
    }
}

/// Reads a little-endian u16 at `offset` in `buf`.
pub fn le_u16(buf: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([buf[offset], buf[offset + 1]])
}

/// Reads a little-endian u32 at `offset` in `buf`.
pub fn le_u32(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([buf[offset], buf[offset + 1], buf[offset + 2], buf[offset + 3]])
}
