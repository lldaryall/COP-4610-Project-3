# FAT32 file system utility

Group 1's COP4610 project implements a small command shell over a FAT32 disk
image, written in Rust using only the standard library. The image is opened
read/write, so commands that change directory entries, FAT chains, or file
contents modify that image directly. Keep a backup when experimenting.

## Group members

- Darya Pylypenko (`dp24s`)
- Cole Dunlop (`cjd21d`)
- Ermithe Tilusca (`et24f`)

## Division of labor

### Part 1: Mounting the image

- Ermithe: packed directory entry and boot-sector parsing, mount validation,
  missing-image error, directory lookup helper.
- Darya: command loop and prompt, `info`, `exit`, and cleanup.

### Part 2: Navigation

- Ermithe: `cd` and working-directory state.
- Cole: `ls` (`commands/navigate.rs`), including "." and ".." (printed in the root,
  where FAT32 stores none) and skipping long-name and volume-label entries.
- Shared: directory-entry lookup and FAT cluster traversal.

### Part 3: Create

- Darya: `mkdir`, `creat`, `allocate_free_cluster`, and directory-entry creation.
- Cole: review and tests; reuses the allocator in deletion.

### Part 4: Read

- Darya: `open`, `close`, and the ten-entry open-file table.
- Ermithe: `lsof` and `lseek`.
- Cole: `read` (`commands/read.rs`): reads from the stored offset, stops at end of
  file, and errors on missing files, directories, unopened or write-only files.

### Part 5: Update

- Ermithe: `write` and `mv`.
- Darya: pairs on write cluster extension using the shared allocator; tests
  `mv` requirements (source file closed and destination is a directory).

### Part 6: Delete

- Cole: `rm`, `rmdir` (`commands/delete.rs`), and `free_cluster_chain` (`fat32.rs`),
  which checks the whole chain before freeing any cluster.
- Ermithe: reviews deletion and verifies cluster reclamation and image integrity.

### Documentation and structure

- Darya: Makefile and `src/` / `include/` project structure.
- Ermithe: this README, file listing, and build/run instructions.
- Cole: code cleanup (comments, line length under 100 columns, no stray prints),
  testing his commands with `fsck_msdos` on a FAT32 test image, and final
  division-of-labor update.
- All: test against the supplied image; mount with loopback and inspect changes
  with a hex editor.

## Project files

```text
COP-4610-Project-3/
├── src/
│   ├── main.rs             # argument check, mounts the image, starts the shell
│   ├── shell.rs            # command loop, prompt, dispatch, working-directory state
│   ├── lexer.rs            # splits input into tokens; handles "quoted strings"
│   ├── fat32.rs            # mount_image (boot sector), fat_get/fat_set,
│   │                       # allocate_free_cluster, free_cluster_chain
│   ├── dir.rs              # DirEntry (on-disk entry), find_entry, resolve_directory,
│   │                       # add_entry, save_entry, remove/rename entries
│   ├── open_files.rs       # ten-slot open-file table and access modes
│   └── commands/
│       ├── mod.rs
│       ├── info.rs         # Part 1: info, exit
│       ├── navigate.rs     # Part 2: cd, ls
│       ├── create.rs       # Part 3: mkdir, creat
│       ├── read.rs         # Part 4: open, close, lsof, lseek, read
│       ├── update.rs       # Part 5: write (extend_file, cluster_for_position), mv
│       └── delete.rs       # Part 6: rm, rmdir
├── Cargo.toml              # Cargo package; builds the `filesys` binary
├── Makefile                # wraps cargo and copies the binary to bin/filesys
├── .gitignore              # keeps target/, bin/ and *.img out of the repository
└── README.md
```

Rust projects use the standard Cargo layout, so there is no `include/`
directory; shared types live in their own modules under `src/`.

## Build and run

Requires a Rust toolchain (`cargo` and `rustc`, Rust 1.61 or newer) and `make`.

```sh
make
./bin/filesys /path/to/fat32.img
```

`make` runs `cargo build --release` and copies the executable to
`bin/filesys`. `make clean` removes `target/` and `bin/`. The optional run
target accepts the image through `IMAGE`:

```sh
make run IMAGE=/path/to/fat32.img
```

The program exits with an error if the image cannot be opened or does not
hold a valid FAT32 boot sector. The prompt has the form
`IMAGE_NAME/PATH_IN_IMAGE/>`, for example `fat32.img/>` or `fat32.img/GREEN/>`.

### Command forms

```text
info                      # root cluster, bytes/sector, sectors/cluster,
                          # data clusters, entries per FAT, image size
exit
cd DIRNAME                # also accepts . and ..
ls                        # one entry per line, including . and ..
mkdir DIRNAME
creat FILENAME
open FILENAME FLAGS       # FLAGS: -r, -w, -rw or -wr; offset starts at 0
close FILENAME
lsof                      # FD index, name, mode, size, offset and path
lseek FILENAME OFFSET     # OFFSET may not exceed the file size
read FILENAME SIZE        # stops at end of file
write FILENAME "STRING"   # STRING must be in quotation marks
mv SOURCE DESTINATION     # move into a directory, or rename if it doesn't exist
rm FILENAME
rmdir DIRNAME             # directory must be empty
```

Names use FAT 8.3 format and are converted to upper case; new names may be at
most 8 characters. Errors are printed as `Error: ...` and leave the image
unchanged. `write` overwrites from the file's current offset and extends the
file when needed; if the image fills up part way, the clusters it added are
released again. `mv` requires the source to be closed, rejects a same-name
entry in the destination, and updates the `..` entry of a moved directory.
`rm` and `rmdir` refuse open files. Every FAT copy is updated, and the FSInfo
free-cluster count is kept accurate.

## Validation notes

The included sample image is a 64 MiB FAT32 image with 512-byte sectors, one
sector per cluster, two FAT copies, and root cluster 2. Check image size and
FAT32 metadata with `info`. Before and after write operations, inspect a copy of
the image in a hex editor, run `fsck.fat -n` (Linux) or `fsck_msdos -n` (macOS)
on it, or mount it on a system that supports FAT32 loopback mounts. Never mount
the same writable image simultaneously in this utility and another program.
