//! filesys: a shell-like utility for reading and modifying FAT32 images.
//!
//! Usage: `filesys <FAT32 image>`

mod commands;
mod dir;
mod fat32;
mod lexer;
mod open_files;
mod shell;

use std::path::Path;
use std::process;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        eprintln!("usage: {} IMAGE", args.first().map_or("filesys", |s| s.as_str()));
        process::exit(2);
    }

    let image_path = &args[1];
    let fs = match fat32::Fat32::mount_image(image_path) {
        Ok(fs) => fs,
        Err(msg) => {
            eprintln!("filesys: {}", msg);
            process::exit(1);
        }
    };

    let image_name = Path::new(image_path)
        .file_name()
        .map_or_else(|| image_path.clone(), |n| n.to_string_lossy().into_owned());

    // Dropping the shell at the end closes the image file.
    shell::Shell::new(fs, image_name).run();
}
