#define _FILE_OFFSET_BITS 64
#include "filesys.h"

#include <ctype.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static int read_entry(uint32_t off, DirEntry *e) {
    return fseek(fs.image, (long)off, SEEK_SET) == 0 && fread(e, sizeof(*e), 1, fs.image) == 1;
}

static int save_entry(uint32_t off, const DirEntry *e) {
    return fseek(fs.image, (long)off, SEEK_SET) == 0 && fwrite(e, sizeof(*e), 1, fs.image) == 1 && fflush(fs.image) == 0;
}

static void short_name(const char *name, uint8_t out[11]) {
    memset(out, ' ', 11);
    const char *dot = strrchr(name, '.');
    size_t base = dot ? (size_t)(dot - name) : strlen(name), ext = dot ? strlen(dot + 1) : 0;
    if (base > 8 || ext > 3 || base == 0) return;
    for (size_t i = 0; i < base; ++i) out[i] = (uint8_t)toupper((unsigned char)name[i]);
    for (size_t i = 0; i < ext; ++i) out[8 + i] = (uint8_t)toupper((unsigned char)dot[i + 1]);
}

static int parent_for(const char *path, uint32_t *parent, char *leaf) {
    char tmp[1024], canonical[1024]; uint32_t c;
    if (strlen(path) >= sizeof(tmp)) return 0;
    strcpy(tmp, path);
    char *slash = strrchr(tmp, '/');
    if (!slash) { strcpy(leaf, tmp); return resolve_directory(".", parent, canonical, sizeof(canonical)); }
    strcpy(leaf, slash + 1); if (!leaf[0]) return 0;
    if (slash == tmp) return resolve_directory("/", parent, canonical, sizeof(canonical));
    *slash = 0;
    return resolve_directory(tmp, &c, canonical, sizeof(canonical)) ? (*parent = c, 1) : 0;
}

static int find_slot(uint32_t dir, uint32_t *slot) {
    uint32_t max = fs.sectors_per_fat * (uint32_t)fs.bytes_per_sector / 4;
    for (uint32_t guard = 0; dir >= 2 && dir < max && guard < max; ++guard) {
        uint32_t bytes = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
        uint64_t start = cluster_offset(dir);
        for (uint32_t off = 0; off + sizeof(DirEntry) <= bytes; off += sizeof(DirEntry)) {
            uint8_t first;
            if (fseek(fs.image, (long)(start + off), SEEK_SET) || fread(&first, 1, 1, fs.image) != 1) return 0;
            if (!first || first == 0xe5) { *slot = (uint32_t)(start + off); return 1; }
        }
        uint32_t next = fat_get(dir);
        if (next >= 0x0ffffff8U) {
            uint32_t added = allocate_free_cluster();
            if (!added || !fat_set(dir, added)) return 0;
            *slot = (uint32_t)cluster_offset(added); return 1;
        }
        dir = next;
    }
    return 0;
}

static int add_entry(uint32_t dir, const char *name, uint8_t attr, uint32_t cluster,
                     uint32_t size, uint32_t *offset) {
    DirEntry e; memset(&e, 0, sizeof(e)); short_name(name, e.name);
    if (e.name[0] == ' ' || !name[0]) return 0;
    e.attr = attr; set_entry_cluster(&e, cluster); e.size = size;
    uint32_t slot;
    if (!find_slot(dir, &slot) || !save_entry(slot, &e)) return 0;
    if (offset) *offset = slot;
    return 1;
}

static void current_file_path(const char *name, char *path, size_t path_size) {
    size_t directory_length = strlen(fs.cwd);
    size_t name_length = strlen(name);
    size_t separator_length = strcmp(fs.cwd, "/") ? 1 : 0;
    size_t required = directory_length + separator_length + name_length + 1;
    if (required > path_size) {
        path[0] = '\0';
        return;
    }
    memcpy(path, fs.cwd, directory_length);
    size_t position = directory_length;
    if (separator_length) path[position++] = '/';
    memcpy(path + position, name, name_length + 1);
}

static int open_file_index(const char *name) {
    char path[1024];
    current_file_path(name, path, sizeof(path));
    for (int i = 0; i < MAX_OPEN_FILES; ++i) {
        if (open_files[i].used && !strcmp(open_files[i].path, path)) return i;
    }
    return -1;
}

static int can_read(const OpenFile *file) {
    return strchr(file->mode, 'r') != NULL;
}

static int can_write(const OpenFile *file) {
    return strchr(file->mode, 'w') != NULL;
}

void command_open(int argc, char **argv) {
    if (argc != 3) { puts("usage: open FILENAME -r|-w|-rw|-wr"); return; }
    if (strcmp(argv[2], "-r") && strcmp(argv[2], "-w") &&
        strcmp(argv[2], "-rw") && strcmp(argv[2], "-wr")) {
        puts("open: invalid mode");
        return;
    }
    DirEntry e; uint32_t off;
    if (!find_entry(fs.current_cluster, argv[1], &e, &off) || (e.attr & 0x10)) {
        puts("open: file not found or is a directory");
        return;
    }
    if (open_file_index(argv[1]) >= 0) { puts("open: file is already open"); return; }
    int index;
    for (index = 0; index < MAX_OPEN_FILES && open_files[index].used; ++index) {}
    if (index == MAX_OPEN_FILES) { puts("open: table full (maximum 10 files)"); return; }
    OpenFile *file = &open_files[index];
    memset(file, 0, sizeof(*file));
    file->used = 1;
    file->entry_offset = off;
    file->first_cluster = entry_cluster(&e);
    file->size = e.size;
    snprintf(file->mode, sizeof(file->mode), "%s", argv[2]);
    snprintf(file->name, sizeof(file->name), "%s", argv[1]);
    current_file_path(argv[1], file->path, sizeof(file->path));
}

void command_close(int argc, char **argv) {
    if (argc != 2) { puts("usage: close FILENAME"); return; }
    int index = open_file_index(argv[1]);
    if (index < 0) { puts("close: file is not open in this directory"); return; }
    memset(&open_files[index], 0, sizeof(open_files[index]));
}

void command_lsof(void) {
    int found = 0;
    puts("INDEX  FILENAME       MODE  OFFSET  PATH");
    for (int i = 0; i < MAX_OPEN_FILES; ++i) {
        if (!open_files[i].used) continue;
        printf("%-6d %-14s %-4s  %-6u %s\n", i, open_files[i].name,
               open_files[i].mode, open_files[i].position, open_files[i].path);
        found = 1;
    }
    if (!found) puts("No files are open.");
}

void command_lseek(int argc, char **argv) {
    if (argc != 3) { puts("usage: lseek FILENAME OFFSET"); return; }
    int index = open_file_index(argv[1]);
    if (index < 0) { puts("lseek: file is not open in this directory"); return; }
    char *end;
    errno = 0;
    unsigned long long offset = strtoull(argv[2], &end, 10);
    if (*argv[2] == '-' || *end || errno == ERANGE || offset > open_files[index].size) {
        puts("lseek: offset must be between 0 and the file size");
        return;
    }
    open_files[index].position = (uint32_t)offset;
}

static int cluster_for_position(uint32_t first, uint32_t index, uint32_t *result) {
    uint32_t c = first;
    if (!c) return 0;
    for (uint32_t i = 0; i < index; ++i) {
        uint32_t next = fat_get(c);
        if (next >= 0x0ffffff8U || next < 2) return 0;
        c = next;
    }
    *result = c; return 1;
}

static int extend_file(OpenFile *f, uint32_t needed) {
    uint32_t count = (f->size + needed + (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster - 1) /
        ((uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster);
    uint32_t have = f->first_cluster ? 1 : 0, last = f->first_cluster;
    if (last) while (1) {
        uint32_t next = fat_get(last);
        if (next >= 0x0ffffff8U) break;
        if (next < 2) return 0;
        last = next; ++have;
    }
    while (have < count) {
        uint32_t c = allocate_free_cluster(); if (!c) return 0;
        if (!f->first_cluster) { f->first_cluster = c; last = c; }
        else { if (!fat_set(last, c)) return 0; last = c; }
        ++have;
    }
    return 1;
}

void command_write(int argc, char **argv) {
    if (argc != 3) { puts("usage: write FILENAME \"STRING\""); return; }
    int index = open_file_index(argv[1]);
    if (index < 0) { puts("write: file is not open in this directory"); return; }
    OpenFile *f = &open_files[index];
    if (!can_write(f)) { puts("write: file is not open for writing"); return; }
    DirEntry entry;
    if (!find_entry(fs.current_cluster, argv[1], &entry, NULL) || (entry.attr & 0x10)) {
        puts("write: file not found or is a directory");
        return;
    }
    size_t text_length = strlen(argv[2]);
    if (text_length > UINT32_MAX - f->position) { puts("write: text is too large"); return; }
    uint32_t len = (uint32_t)text_length;
    uint32_t end_position = f->position + len;
    uint32_t bpc = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
    uint32_t new_size = end_position > f->size ? end_position : f->size;
    if (!extend_file(f, new_size - f->size)) { puts("write: disk full"); return; }
    uint32_t remaining = len, pos = f->position, consumed = 0;
    while (remaining) {
        uint32_t c; if (!cluster_for_position(f->first_cluster, pos / bpc, &c)) { puts("write: invalid cluster chain"); return; }
        uint32_t within = pos % bpc, n = bpc - within; if (n > remaining) n = remaining;
        if (fseek(fs.image, (long)(cluster_offset(c) + within), SEEK_SET) || fwrite(argv[2] + consumed, 1, n, fs.image) != n) { puts("write: image write failed"); return; }
        pos += n; consumed += n; remaining -= n;
    }
    f->position = end_position;
    f->size = new_size;
    DirEntry e; if (!read_entry(f->entry_offset, &e)) { puts("write: directory update failed"); return; }
    set_entry_cluster(&e, f->first_cluster); e.size = f->size;
    save_entry(f->entry_offset, &e); fflush(fs.image);
}

void command_mv(int argc, char **argv) {
    if (argc != 3) { puts("usage: mv SOURCE DESTINATION_DIRECTORY"); return; }
    DirEntry src; uint32_t src_off, src_parent, dst; char leaf[256], path[1024];
    if (!parent_for(argv[1], &src_parent, leaf) || !find_entry(src_parent, leaf, &src, &src_off)) { puts("mv: source not found"); return; }
    if (!(src.attr & 0x10)) for (int i=0;i<MAX_OPEN_FILES;++i) if(open_files[i].used && open_files[i].entry_offset==src_off) { puts("mv: close file before moving it"); return; }
    if (src.attr & 0x10) {
        char old_path[1024];
        current_file_path(leaf, old_path, sizeof(old_path));
        size_t old_length = strlen(old_path);
        for (int i = 0; i < MAX_OPEN_FILES; ++i) {
            if (open_files[i].used && !strncmp(open_files[i].path, old_path, old_length) &&
                open_files[i].path[old_length] == '/') {
                puts("mv: close files in the directory before moving it");
                return;
            }
        }
    }
    if (!resolve_directory(argv[2], &dst, path, sizeof(path))) { puts("mv: destination must be a directory"); return; }
    if (find_entry(dst, leaf, NULL, NULL)) { puts("mv: destination already contains that name"); return; }
    uint32_t new_off; if (!add_entry(dst, leaf, src.attr, entry_cluster(&src), src.size, &new_off)) { puts("mv: cannot create destination entry"); return; }
    if (src.attr & 0x10) {
        DirEntry parent_entry;
        uint32_t parent_off = (uint32_t)(cluster_offset(entry_cluster(&src)) + sizeof(DirEntry));
        if (!read_entry(parent_off, &parent_entry)) {
            puts("mv: cannot update the directory parent entry");
            return;
        }
        set_entry_cluster(&parent_entry, dst);
        if (!save_entry(parent_off, &parent_entry)) {
            puts("mv: cannot update the directory parent entry");
            return;
        }
    }
    src.name[0] = 0xe5; if (!save_entry(src_off, &src)) { puts("mv: failed to remove old entry"); return; }
}

void command_mkdir(int argc, char **argv) {
    uint32_t parent, c, off; char leaf[256];
    if (argc != 2 || !parent_for(argv[1], &parent, leaf)) { puts("usage: mkdir NAME"); return; }
    if (find_entry(parent, leaf, NULL, NULL)) { puts("mkdir: already exists"); return; }
    c=allocate_free_cluster(); if(!c) { puts("mkdir: disk full"); return; }
    uint32_t bpc=(uint32_t)fs.bytes_per_sector*fs.sectors_per_cluster;
    uint8_t *zero=calloc(1,bpc); if(!zero || fseek(fs.image,(long)cluster_offset(c),SEEK_SET)||fwrite(zero,1,bpc,fs.image)!=bpc) {free(zero);free_cluster_chain(c);puts("mkdir: image write failed");return;} free(zero);
    if(!add_entry(parent,leaf,0x10,c,0,&off)){free_cluster_chain(c);puts("mkdir: cannot create entry");return;}
    DirEntry dot,dotdot; memset(&dot,0,sizeof(dot)); memset(&dotdot,0,sizeof(dotdot)); memset(dot.name,' ',11); memset(dotdot.name,' ',11);
    dot.name[0]='.';dot.attr=0x10;set_entry_cluster(&dot,c); dotdot.name[0]='.';dotdot.name[1]='.';dotdot.attr=0x10;set_entry_cluster(&dotdot,parent);
    fseek(fs.image,(long)cluster_offset(c),SEEK_SET); fwrite(&dot,sizeof(dot),1,fs.image); fwrite(&dotdot,sizeof(dotdot),1,fs.image); fflush(fs.image);
}

void command_creat(int argc, char **argv) {
    uint32_t parent; char leaf[256];
    if(argc!=2||!parent_for(argv[1],&parent,leaf)){puts("usage: creat NAME");return;}
    if(find_entry(parent,leaf,NULL,NULL)){puts("creat: already exists");return;}
    if(!add_entry(parent,leaf,0x20,0,0,NULL))puts("creat: cannot create entry");
}

void command_read(int argc, char **argv) {
    if (argc != 3) { puts("usage: read FILENAME SIZE"); return; }
    int index = open_file_index(argv[1]);
    if (index < 0) { puts("read: file is not open in this directory"); return; }
    OpenFile *file = &open_files[index];
    if (!can_read(file)) { puts("read: file is not open for reading"); return; }
    DirEntry entry;
    if (!find_entry(fs.current_cluster, argv[1], &entry, NULL) || (entry.attr & 0x10)) {
        puts("read: file not found or is a directory");
        return;
    }
    errno = 0;
    char *end;
    unsigned long long requested = strtoull(argv[2], &end, 10);
    if (*argv[2] == '-' || *end || errno == ERANGE || requested > UINT32_MAX) {
        puts("read: invalid size");
        return;
    }
    uint32_t remaining = (uint32_t)requested;
    if (file->position >= file->size) { putchar('\n'); return; }
    if (remaining > file->size - file->position) remaining = file->size - file->position;
    uint32_t bpc = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
    uint32_t pos = file->position;
    while (remaining) {
        uint32_t cluster;
        if (!cluster_for_position(file->first_cluster, pos / bpc, &cluster)) break;
        uint32_t count = bpc - pos % bpc;
        if (count > remaining) count = remaining;
        char *buffer = malloc(count);
        if (!buffer) { puts("read: out of memory"); return; }
        if (fseek(fs.image, (long)(cluster_offset(cluster) + pos % bpc), SEEK_SET)) {
            free(buffer); puts("read: image seek failed"); return;
        }
        size_t got = fread(buffer, 1, count, fs.image);
        fwrite(buffer, 1, got, stdout);
        free(buffer);
        pos += (uint32_t)got;
        remaining -= (uint32_t)got;
        if (got < count) break;
    }
    file->position = pos;
    putchar('\n');
}

static void remove_entry(uint32_t parent, const char *name, int directory) {
    DirEntry e; uint32_t off; if(!find_entry(parent,name,&e,&off)||!!(e.attr&0x10)!=directory){puts("remove: entry not found or wrong type");return;}
    for (int i = 0; i < MAX_OPEN_FILES; ++i) {
        if (open_files[i].used && open_files[i].entry_offset == off) {
            puts("remove: close the file before deleting it");
            return;
        }
    }
    if (directory) {
        uint32_t cluster = entry_cluster(&e);
        uint32_t max = fs.sectors_per_fat * (uint32_t)fs.bytes_per_sector / 4;
        for (uint32_t guard = 0; cluster >= 2 && cluster < max && guard < max; ++guard) {
            uint32_t bytes = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
            for (uint32_t pos = 0; pos + sizeof(DirEntry) <= bytes; pos += sizeof(DirEntry)) {
                DirEntry child;
                if (fseek(fs.image, (long)(cluster_offset(cluster) + pos), SEEK_SET) ||
                    fread(&child, sizeof(child), 1, fs.image) != 1) {
                    puts("rmdir: failed to read directory");
                    return;
                }
                if (!child.name[0]) break;
                if (child.name[0] == 0xe5 || child.attr == 0x0f) continue;
                int is_dot_entry = child.name[0] == '.' &&
                    (child.name[1] == ' ' || child.name[1] == '.');
                if (!is_dot_entry) {
                    puts("rmdir: directory not empty");
                    return;
                }
            }
            uint32_t next = fat_get(cluster);
            if (next >= 0x0ffffff8U) break;
            cluster = next;
        }
    }
    if (directory) {
        char dir_path[1024];
        current_file_path(name, dir_path, sizeof(dir_path));
        size_t dir_length = strlen(dir_path);
        for (int i = 0; i < MAX_OPEN_FILES; ++i) {
            if (open_files[i].used && !strncmp(open_files[i].path, dir_path, dir_length) &&
                open_files[i].path[dir_length] == '/') {
                puts("rmdir: close files in the directory first");
                return;
            }
        }
    }
    e.name[0]=0xe5;if(!save_entry(off,&e)){puts("remove: image write failed");return;}if(entry_cluster(&e))free_cluster_chain(entry_cluster(&e));
}
void command_rm(int argc,char **argv){uint32_t p;char leaf[256];if(argc!=2||!parent_for(argv[1],&p,leaf)){puts("usage: rm NAME");return;}remove_entry(p,leaf,0);}
void command_rmdir(int argc, char **argv) {
    uint32_t parent;
    char leaf[256];
    if (argc != 2 || !strcmp(argv[1], ".") || !strcmp(argv[1], "..") ||
        !parent_for(argv[1], &parent, leaf)) {
        puts("usage: rmdir DIRECTORY");
        return;
    }
    if (!strcmp(leaf, ".") || !strcmp(leaf, "..")) {
        puts("rmdir: cannot remove . or ..");
        return;
    }
    remove_entry(parent, leaf, 1);
}
