//! Part 4: `open`, `close`, `lsof`, `lseek`, and `read`.

use crate::dir::{self, FoundEntry};
use crate::fat32::{Fat32, FsResult};
use crate::lexer::Token;
use crate::open_files::{Mode, OpenFile};
use crate::shell::{expect_args, Shell};
use std::io::{self, Write};

/// Opens a file in the cwd with mode -r, -w, -rw or -wr at position 0.
pub fn open(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 2, "open FILENAME FLAGS")?;
    let (name, flag) = (&args[0].text, &args[1].text);
    let mode = Mode::from_flag(flag)
        .ok_or_else(|| format!("invalid mode '{}' (use -r, -w, -rw or -wr)", flag))?;
    let found = shell.lookup_file(name)?;
    if shell.open_files.is_open(found.offset) {
        return Err(format!("'{}' is already open", name));
    }
    let file = OpenFile {
        name: found.name.clone(),
        path: shell.cwd.clone(),
        flag: flag.clone(),
        mode,
        position: 0,
        entry_offset: found.offset,
        dir_cluster: shell.current_cluster,
    };
    shell.open_files.add(file)?;
    Ok(())
}

/// Closes a file in the cwd.
pub fn close(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "close FILENAME")?;
    let name = &args[0].text;
    let found = shell.lookup(name)?;
    if !shell.open_files.remove(found.offset) {
        return Err(format!("'{}' is not open", name));
    }
    Ok(())
}

/// Lists every open file: index, name, mode, size, offset and path.
pub fn lsof(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 0, "lsof")?;
    if shell.open_files.is_empty() {
        println!("No files are currently open.");
        return Ok(());
    }
    println!("{:<3} {:<12} {:<5} {:>8}  {:<8}  PATH", "FD", "NAME", "MODE", "SIZE", "OFFSET");
    for (index, file) in shell.open_files.iter() {
        let size = dir::read_entry(&shell.fs, file.entry_offset)?.size;
        println!(
            "{:<3} {:<12} {:<5} {:>8}  {:<8}  {}",
            index, file.name, file.flag, size, file.position, file.path
        );
    }
    Ok(())
}

/// Sets the position of an open file. The new offset may not be larger
/// than the file, since seeking past the end is not supported.
pub fn lseek(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 2, "lseek FILENAME OFFSET")?;
    let name = &args[0].text;
    let offset = parse_number(&args[1].text, "OFFSET")?;
    let found = shell.lookup_file(name)?;
    let file = shell
        .open_files
        .get_mut(found.offset)
        .ok_or_else(|| format!("'{}' is not open", name))?;
    if offset > found.size() {
        return Err(format!(
            "offset {} is larger than the size of '{}' ({} bytes)",
            offset, name, found.size()
        ));
    }
    file.position = offset;
    Ok(())
}

/// Prints up to SIZE bytes from the file's offset, stopping at end of file,
/// and moves the offset past the bytes read.
pub fn read(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 2, "read FILENAME SIZE")?;
    let name = &args[0].text;
    let found = shell.lookup_file(name)?;
    let file = shell
        .open_files
        .get_mut(found.offset)
        .ok_or_else(|| format!("'{}' is not open", name))?;
    if !file.mode.can_read() {
        return Err(format!("'{}' is not open for reading", name));
    }
    let size = parse_number(&args[1].text, "SIZE")?;

    let start = file.position.min(found.size());
    let len = size.min(found.size() - start);
    let data = read_file_data(&shell.fs, &found, start, len)?;
    file.position = start + len;

    let mut out = io::stdout().lock();
    out.write_all(&data).and_then(|_| writeln!(out)).map_err(|e| e.to_string())
}

/// Reads `len` bytes of the file starting at byte `offset`, one cluster at a time.
fn read_file_data(fs: &Fat32, found: &FoundEntry, offset: u32, len: u32) -> FsResult<Vec<u8>> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let cluster_size = fs.boot.cluster_size();
    let chain = fs.cluster_chain(found.first_cluster())?;
    let mut data = vec![0u8; len as usize];
    let mut done = 0u32;
    while done < len {
        let pos = offset + done;
        let cluster = *chain
            .get((pos / cluster_size) as usize)
            .ok_or_else(|| "file is shorter on disk than its recorded size".to_string())?;
        let within = pos % cluster_size;
        let take = (cluster_size - within).min(len - done);
        let buf = &mut data[done as usize..(done + take) as usize];
        fs.read_bytes(fs.cluster_offset(cluster) + within as u64, buf)?;
        done += take;
    }
    Ok(data)
}

/// Parses a non-negative 32-bit number argument.
fn parse_number(text: &str, what: &str) -> FsResult<u32> {
    text.parse::<u32>()
        .map_err(|_| format!("{} must be a non-negative integer, got '{}'", what, text))
}
