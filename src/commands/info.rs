//! Part 1: `info` and `exit`.

use crate::fat32::FsResult;
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Prints the key boot sector fields, one per line.
pub fn info(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 0, "info")?;
    let boot = &shell.fs.boot;
    println!("Root cluster: {}", boot.root_cluster);
    println!("Bytes per sector: {}", boot.bytes_per_sector);
    println!("Sectors per cluster: {}", boot.sectors_per_cluster);
    println!("Total clusters in data region: {}", boot.total_clusters());
    println!("Entries per FAT: {}", boot.fat_entries());
    println!("Image size (bytes): {}", shell.fs.image_size);
    Ok(())
}

/// Returns true if the shell should exit. All writes go straight to the
/// image, and the file handle is closed when the shell is dropped.
pub fn exit(args: &[Token]) -> bool {
    if let Err(msg) = expect_args(args, 0, "exit") {
        println!("Error: {}", msg);
        return false;
    }
    true
}
