#define _FILE_OFFSET_BITS 64
#include "filesys.h"

#include <ctype.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

FileSystem fs;
OpenFile open_files[MAX_OPEN_FILES];

static int seek_to(uint64_t offset) {
    return fs.image && offset <= LONG_MAX && fseek(fs.image, (long)offset, SEEK_SET) == 0;
}

static uint64_t fat_offset(void) {
    return (uint64_t)fs.reserved_sectors * fs.bytes_per_sector;
}

uint64_t cluster_offset(uint32_t cluster) {
    uint64_t data_sector = fs.reserved_sectors +
        (uint64_t)fs.fat_count * fs.sectors_per_fat +
        (uint64_t)(cluster - 2) * fs.sectors_per_cluster;
    return data_sector * fs.bytes_per_sector;
}

int mount_image(const char *path) {
    uint8_t boot[512];
    memset(&fs, 0, sizeof(fs));
    fs.image = fopen(path, "r+b");
    if (!fs.image) {
        fprintf(stderr, "filesys: cannot open image '%s'\n", path);
        return 0;
    }
    if (fseek(fs.image, 0, SEEK_END) != 0 || ftell(fs.image) < 512 ||
        fseek(fs.image, 0, SEEK_SET) != 0 || fread(boot, 1, sizeof(boot), fs.image) != sizeof(boot)) {
        fprintf(stderr, "filesys: image is too small or unreadable\n");
        unmount_image();
        return 0;
    }
    fs.image_size = (uint64_t)ftell(fs.image);
    /* ftell is at 512 after the read; obtain the actual length. */
    if (fseek(fs.image, 0, SEEK_END) != 0) { unmount_image(); return 0; }
    fs.image_size = (uint64_t)ftell(fs.image);
    fs.bytes_per_sector = (uint16_t)(boot[11] | boot[12] << 8);
    fs.sectors_per_cluster = boot[13];
    fs.reserved_sectors = (uint16_t)(boot[14] | boot[15] << 8);
    fs.fat_count = boot[16];
    fs.total_sectors = (uint32_t)boot[32] | (uint32_t)boot[33] << 8 |
        (uint32_t)boot[34] << 16 | (uint32_t)boot[35] << 24;
    fs.sectors_per_fat = (uint32_t)boot[36] | (uint32_t)boot[37] << 8 |
        (uint32_t)boot[38] << 16 | (uint32_t)boot[39] << 24;
    fs.root_cluster = (uint32_t)boot[44] | (uint32_t)boot[45] << 8 |
        (uint32_t)boot[46] << 16 | (uint32_t)boot[47] << 24;
    if (boot[510] != 0x55 || boot[511] != 0xaa || fs.bytes_per_sector < 512 ||
        fs.sectors_per_cluster == 0 || (fs.sectors_per_cluster & (fs.sectors_per_cluster - 1)) ||
        !fs.reserved_sectors || !fs.fat_count || !fs.sectors_per_fat || fs.root_cluster < 2 ||
        (uint64_t)fs.total_sectors * fs.bytes_per_sector > fs.image_size ||
        fat_offset() + (uint64_t)fs.fat_count * fs.sectors_per_fat * fs.bytes_per_sector > fs.image_size) {
        fprintf(stderr, "filesys: invalid or unsupported FAT32 boot sector\n");
        unmount_image();
        return 0;
    }
    fs.current_cluster = fs.root_cluster;
    strcpy(fs.cwd, "/");
    const char *base_name = strrchr(path, '/');
    const char *windows_base = strrchr(path, '\\');
    if (!base_name || (windows_base && windows_base > base_name)) base_name = windows_base;
    base_name = base_name ? base_name + 1 : path;
    snprintf(fs.image_name, sizeof(fs.image_name), "%s", base_name);
    memset(open_files, 0, sizeof(open_files));
    return 1;
}

void unmount_image(void) {
    if (fs.image) fclose(fs.image);
    memset(&fs, 0, sizeof(fs));
    memset(open_files, 0, sizeof(open_files));
}

uint32_t fat_get(uint32_t cluster) {
    uint32_t value;
    uint64_t off = fat_offset() + (uint64_t)cluster * 4;
    if (!seek_to(off) || fread(&value, sizeof(value), 1, fs.image) != 1) return 0x0ffffff7;
    return value & FAT32_MASK;
}

int fat_set(uint32_t cluster, uint32_t value) {
    for (uint8_t i = 0; i < fs.fat_count; ++i) {
        uint64_t off = fat_offset() + (uint64_t)i * fs.sectors_per_fat * fs.bytes_per_sector +
            (uint64_t)cluster * 4;
        uint32_t old;
        if (!seek_to(off) || fread(&old, sizeof(old), 1, fs.image) != 1) return 0;
        old = (old & 0xf0000000U) | (value & FAT32_MASK);
        if (!seek_to(off) || fwrite(&old, sizeof(old), 1, fs.image) != 1) return 0;
    }
    return fflush(fs.image) == 0;
}

uint32_t allocate_free_cluster(void) {
    uint32_t max = (uint32_t)(((uint64_t)fs.sectors_per_fat * fs.bytes_per_sector) / 4);
    for (uint32_t c = 2; c < max; ++c) {
        if (fat_get(c) == 0) {
            if (fat_set(c, 0x0fffffffU)) return c;
            return 0;
        }
    }
    return 0;
}

int free_cluster_chain(uint32_t cluster) {
    uint32_t max = (uint32_t)(((uint64_t)fs.sectors_per_fat * fs.bytes_per_sector) / 4);
    while (cluster >= 2 && cluster < max) {
        uint32_t next = fat_get(cluster);
        if (!fat_set(cluster, 0)) return 0;
        if (next >= 0x0ffffff8U || next == 0x0ffffff7U) return 1;
        if (next < 2 || next >= max || next == cluster) return 0;
        cluster = next;
    }
    return cluster == 0 || cluster == 1;
}

uint32_t entry_cluster(const DirEntry *e) {
    return ((uint32_t)e->cluster_high << 16 | e->cluster_low) & FAT32_MASK;
}

void set_entry_cluster(DirEntry *e, uint32_t c) {
    e->cluster_high = (uint16_t)(c >> 16);
    e->cluster_low = (uint16_t)c;
}

static void format_short_name(const char *input, uint8_t output[11]) {
    memset(output, ' ', 11);
    if (!strcmp(input, ".")) {
        output[0] = '.';
        return;
    }
    if (!strcmp(input, "..")) {
        output[0] = '.';
        output[1] = '.';
        return;
    }
    const char *dot = strrchr(input, '.');
    size_t base = dot ? (size_t)(dot - input) : strlen(input);
    size_t ext = dot ? strlen(dot + 1) : 0;
    if (base > 8) base = 8;
    if (ext > 3) ext = 3;
    for (size_t i = 0; i < base; ++i) output[i] = (uint8_t)toupper((unsigned char)input[i]);
    for (size_t i = 0; i < ext; ++i) output[8 + i] = (uint8_t)toupper((unsigned char)dot[1 + i]);
}

static void display_name(const uint8_t raw[11], char out[13]) {
    size_t n = 0;
    for (int i = 0; i < 8 && raw[i] != ' '; ++i) out[n++] = (char)raw[i];
    if (raw[8] != ' ') {
        out[n++] = '.';
        for (int i = 8; i < 11 && raw[i] != ' '; ++i) out[n++] = (char)raw[i];
    }
    out[n] = 0;
}

int find_entry(uint32_t dir_cluster, const char *name, DirEntry *entry, uint32_t *entry_off) {
    uint8_t target[11];
    format_short_name(name, target);
    uint32_t max = (uint32_t)(((uint64_t)fs.sectors_per_fat * fs.bytes_per_sector) / 4);
    for (uint32_t guard = 0; dir_cluster >= 2 && dir_cluster < max && guard < max; ++guard) {
        uint64_t start = cluster_offset(dir_cluster);
        uint32_t bytes = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
        for (uint32_t off = 0; off + sizeof(DirEntry) <= bytes; off += sizeof(DirEntry)) {
            DirEntry e;
            if (!seek_to(start + off) || fread(&e, sizeof(e), 1, fs.image) != 1) return 0;
            if (e.name[0] == 0) return 0;
            if (e.name[0] != 0xe5 && e.attr != 0x0f && memcmp(e.name, target, 11) == 0) {
                if (entry) *entry = e;
                if (entry_off) *entry_off = (uint32_t)(start + off);
                return 1;
            }
        }
        uint32_t next = fat_get(dir_cluster);
        if (next >= 0x0ffffff8U || next < 2 || next >= max) break;
        dir_cluster = next;
    }
    return 0;
}

static int next_component(const char **cursor, char component[256]) {
    while (**cursor == '/') ++*cursor;
    if (!**cursor) return 0;
    size_t n = 0;
    while (**cursor && **cursor != '/') {
        if (n == 255) return -1;
        component[n++] = *(*cursor)++;
    }
    component[n] = 0;
    return 1;
}

int resolve_directory(const char *path, uint32_t *cluster, char *canonical, size_t cap) {
    char part[256], built[1024] = "/";
    const char *p = path;
    uint32_t cur = path[0] == '/' ? fs.root_cluster : fs.current_cluster;
    if (path[0] != '/') strcpy(built, fs.cwd);
    int rc;
    while ((rc = next_component(&p, part)) > 0) {
        if (!strcmp(part, ".")) continue;
        if (!strcmp(part, "..")) {
            DirEntry parent;
            if (find_entry(cur, "..", &parent, NULL)) cur = entry_cluster(&parent);
            char *slash = strrchr(built, '/');
            if (slash && slash != built) *slash = 0; else strcpy(built, "/");
            continue;
        }
        DirEntry e;
        if (!find_entry(cur, part, &e, NULL) || !(e.attr & 0x10)) return 0;
        cur = entry_cluster(&e);
        if (strcmp(built, "/")) strncat(built, "/", sizeof(built) - strlen(built) - 1);
        strncat(built, part, sizeof(built) - strlen(built) - 1);
    }
    if (rc < 0 || strlen(built) + 1 > cap) return 0;
    *cluster = cur;
    strcpy(canonical, built);
    return 1;
}

void command_info(void) {
    uint32_t data_sectors = fs.total_sectors - fs.reserved_sectors -
        fs.fat_count * fs.sectors_per_fat;
    uint32_t data_clusters = data_sectors / fs.sectors_per_cluster;
    uint64_t entries_per_fat = (uint64_t)fs.sectors_per_fat *
        fs.bytes_per_sector / sizeof(uint32_t);
    printf("Root cluster: %u\n", fs.root_cluster);
    printf("Bytes per sector: %u\n", fs.bytes_per_sector);
    printf("Sectors per cluster: %u\n", fs.sectors_per_cluster);
    printf("Total clusters in data region: %u\n", data_clusters);
    printf("Entries in one FAT: %llu\n", (unsigned long long)entries_per_fat);
    printf("Image size (bytes): %llu\n", (unsigned long long)fs.image_size);
}

void command_cd(int argc, char **argv) {
    uint32_t c;
    char path[1024];
    if (argc > 2) { puts("usage: cd [directory]"); return; }
    if (!resolve_directory(argc == 1 ? "/" : argv[1], &c, path, sizeof(path))) {
        puts("cd: directory not found"); return;
    }
    fs.current_cluster = c;
    strcpy(fs.cwd, path);
}

void command_ls(int argc, char **argv) {
    uint32_t c; char path[1024];
    if (!resolve_directory(argc > 1 ? argv[1] : ".", &c, path, sizeof(path))) {
        puts("ls: directory not found"); return;
    }
    uint32_t max = (uint32_t)(((uint64_t)fs.sectors_per_fat * fs.bytes_per_sector) / 4);
    for (uint32_t guard = 0; c >= 2 && c < max && guard < max; ++guard) {
        uint64_t start = cluster_offset(c);
        uint32_t bytes = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
        for (uint32_t off = 0; off + sizeof(DirEntry) <= bytes; off += sizeof(DirEntry)) {
            DirEntry e; char n[13];
            if (!seek_to(start + off) || fread(&e, sizeof(e), 1, fs.image) != 1) return;
            if (!e.name[0]) return;
            if (e.name[0] == 0xe5 || e.attr == 0x0f) continue;
            display_name(e.name, n);
            printf("%c %s%s\n", (e.attr & 0x10) ? 'd' : '-', n,
                   (e.attr & 0x10) && !strcmp(n, ".") ? "" : "");
        }
        uint32_t next = fat_get(c);
        if (next >= 0x0ffffff8U || next < 2 || next >= max) break;
        c = next;
    }
}
