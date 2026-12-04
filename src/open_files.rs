//! Table of files opened with the `open` command: ten fixed slots, so a
//! file keeps the same index for as long as it stays open.

/// At most this many files may be open at once.
pub const MAX_OPEN_FILES: usize = 10;

/// Access mode requested by the `open` flags.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Read,
    Write,
    ReadWrite,
}

impl Mode {
    /// Parses `-r`, `-w`, `-rw`, or `-wr`.
    pub fn from_flag(flag: &str) -> Option<Mode> {
        match flag {
            "-r" => Some(Mode::Read),
            "-w" => Some(Mode::Write),
            "-rw" | "-wr" => Some(Mode::ReadWrite),
            _ => None,
        }
    }

    pub fn can_read(self) -> bool {
        self != Mode::Write
    }

    pub fn can_write(self) -> bool {
        self != Mode::Read
    }
}

/// One open file. Files are identified by the location of their directory
/// entry in the image, so equal names in different directories never clash.
pub struct OpenFile {
    pub name: String,
    /// Directory path in the image where the file was opened.
    pub path: String,
    /// The flag exactly as typed, e.g. "-rw".
    pub flag: String,
    pub mode: Mode,
    /// Current read/write position in bytes.
    pub position: u32,
    pub entry_offset: u64,
    /// First cluster of the directory holding the file.
    pub dir_cluster: u32,
}

#[derive(Default)]
pub struct OpenFileTable {
    slots: [Option<OpenFile>; MAX_OPEN_FILES],
}

impl OpenFileTable {
    /// Puts the file in the first free slot and returns that slot's index.
    pub fn add(&mut self, file: OpenFile) -> Result<usize, String> {
        let index = self
            .slots
            .iter()
            .position(|slot| slot.is_none())
            .ok_or_else(|| format!("open file table is full (maximum {})", MAX_OPEN_FILES))?;
        self.slots[index] = Some(file);
        Ok(index)
    }

    pub fn get_mut(&mut self, entry_offset: u64) -> Option<&mut OpenFile> {
        self.slots.iter_mut().flatten().find(|f| f.entry_offset == entry_offset)
    }

    pub fn is_open(&self, entry_offset: u64) -> bool {
        self.slots.iter().flatten().any(|f| f.entry_offset == entry_offset)
    }

    /// Frees the file's slot; returns false if it was not open.
    pub fn remove(&mut self, entry_offset: u64) -> bool {
        for slot in self.slots.iter_mut() {
            if slot.as_ref().map_or(false, |f| f.entry_offset == entry_offset) {
                *slot = None;
                return true;
            }
        }
        false
    }

    /// True if any open file lives directly inside the given directory.
    pub fn any_in_dir(&self, dir_cluster: u32) -> bool {
        self.slots.iter().flatten().any(|f| f.dir_cluster == dir_cluster)
    }

    /// Iterates over (index, file) for every used slot.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &OpenFile)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|f| (i, f)))
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|slot| slot.is_none())
    }
}
