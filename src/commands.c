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

static int open_index(int fd) { return fd >= 0 && fd < MAX_OPEN_FILES && open_files[fd].used; }

void command_open(int argc, char **argv) {
    if (argc != 2) { puts("usage: open FILE"); return; }
    DirEntry e; uint32_t off;
    if (!find_entry(fs.current_cluster, argv[1], &e, &off) || (e.attr & 0x10)) { puts("open: file not found"); return; }
    int fd; for (fd = 0; fd < MAX_OPEN_FILES && open_files[fd].used; ++fd) {}
    if (fd == MAX_OPEN_FILES) { puts("open: table full (maximum 10 files)"); return; }
    open_files[fd].used = 1; open_files[fd].entry_offset = off;
    open_files[fd].first_cluster = entry_cluster(&e); open_files[fd].size = e.size;
    open_files[fd].position = 0; strncpy(open_files[fd].name, argv[1], sizeof(open_files[fd].name)-1);
    printf("%d\n", fd);
}

void command_close(int argc, char **argv) {
    if (argc != 2) { puts("usage: close FD"); return; }
    int fd = atoi(argv[1]); if (!open_index(fd)) { puts("close: invalid descriptor"); return; }
    memset(&open_files[fd], 0, sizeof(open_files[fd]));
}

void command_lsof(void) {
    puts("FD  NAME                 SIZE  POSITION");
    for (int i = 0; i < MAX_OPEN_FILES; ++i) if (open_files[i].used)
        printf("%-3d %-20s %5u  %u\n", i, open_files[i].name, open_files[i].size, open_files[i].position);
}

void command_lseek(int argc, char **argv) {
    if (argc != 4) { puts("usage: lseek FD OFFSET SET|CUR|END"); return; }
    int fd = atoi(argv[1]); if (!open_index(fd)) { puts("lseek: invalid descriptor"); return; }
    char *end;
    errno = 0;
    int64_t delta = strtoll(argv[2], &end, 10);
    if (*end || errno == ERANGE) { puts("lseek: invalid offset"); return; }
    int64_t base;
    if (!strcmp(argv[3], "SET")) {
        base = 0;
    } else if (!strcmp(argv[3], "CUR")) {
        base = (int64_t)open_files[fd].position;
    } else if (!strcmp(argv[3], "END")) {
        base = (int64_t)open_files[fd].size;
    } else {
        base = -1;
    }
    if (base < 0 || delta < -base || delta > (int64_t)UINT32_MAX - base) {
        puts("lseek: invalid whence or offset");
        return;
    }
    open_files[fd].position = (uint32_t)(base + delta);
    printf("%u\n", open_files[fd].position);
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
    if (argc < 3) { puts("usage: write FD TEXT..."); return; }
    int fd = atoi(argv[1]); if (!open_index(fd)) { puts("write: invalid descriptor"); return; }
    char data[4096] = "";
    for (int i = 2; i < argc; ++i) { if (i > 2) strcat(data, " "); if (strlen(data)+strlen(argv[i])+2 >= sizeof(data)) { puts("write: text too long"); return; } strcat(data, argv[i]); }
    OpenFile *f = &open_files[fd]; uint32_t len = (uint32_t)strlen(data), bpc = (uint32_t)fs.bytes_per_sector * fs.sectors_per_cluster;
    if (f->position > f->size) { puts("write: cannot seek beyond end of file"); return; }
    if (!extend_file(f, f->position + len > f->size ? f->position + len - f->size : 0)) { puts("write: disk full"); return; }
    uint32_t remaining = len, pos = f->position, consumed = 0;
    while (remaining) {
        uint32_t c; if (!cluster_for_position(f->first_cluster, pos / bpc, &c)) { puts("write: invalid cluster chain"); return; }
        uint32_t within = pos % bpc, n = bpc - within; if (n > remaining) n = remaining;
        if (fseek(fs.image, (long)(cluster_offset(c) + within), SEEK_SET) || fwrite(data + consumed, 1, n, fs.image) != n) { puts("write: image write failed"); return; }
        pos += n; consumed += n; remaining -= n;
    }
    f->position += len; if (f->position > f->size) f->size = f->position;
    DirEntry e; if (!read_entry(f->entry_offset, &e)) { puts("write: directory update failed"); return; }
    set_entry_cluster(&e, f->first_cluster); e.size = f->size;
    save_entry(f->entry_offset, &e); fflush(fs.image);
}

void command_mv(int argc, char **argv) {
    if (argc != 3) { puts("usage: mv SOURCE DESTINATION_DIRECTORY"); return; }
    DirEntry src; uint32_t src_off, src_parent, dst; char leaf[256], path[1024];
    if (!parent_for(argv[1], &src_parent, leaf) || !find_entry(src_parent, leaf, &src, &src_off)) { puts("mv: source not found"); return; }
    if (!(src.attr & 0x10)) for (int i=0;i<MAX_OPEN_FILES;++i) if(open_files[i].used && open_files[i].entry_offset==src_off) { puts("mv: close file before moving it"); return; }
    if (!resolve_directory(argv[2], &dst, path, sizeof(path))) { puts("mv: destination must be a directory"); return; }
    if (find_entry(dst, leaf, NULL, NULL)) { puts("mv: destination already contains that name"); return; }
    uint32_t new_off; if (!add_entry(dst, leaf, src.attr, entry_cluster(&src), src.size, &new_off)) { puts("mv: cannot create destination entry"); return; }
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
    if(argc<3){puts("usage: read FD COUNT");return;} int fd=atoi(argv[1]); char *end; long amount=strtol(argv[2],&end,10);
    if(!open_index(fd)||*end||amount<0){puts("read: invalid descriptor or count");return;}
    OpenFile *f=&open_files[fd]; if(f->position>=f->size)return; uint32_t rem=(uint32_t)amount;
    if(rem>f->size-f->position)rem=f->size-f->position;
    uint32_t bpc=(uint32_t)fs.bytes_per_sector*fs.sectors_per_cluster,pos=f->position;
    while(rem){uint32_t c;if(!cluster_for_position(f->first_cluster,pos/bpc,&c))break;uint32_t n=bpc-pos%bpc;if(n>rem)n=rem;char *buf=malloc(n);if(!buf)return;fseek(fs.image,(long)(cluster_offset(c)+pos%bpc),SEEK_SET);size_t got=fread(buf,1,n,fs.image);fwrite(buf,1,got,stdout);free(buf);pos+=(uint32_t)got;rem-=(uint32_t)got;if(got<n)break;}
    f->position=pos;putchar('\n');
}

static void remove_entry(uint32_t parent, const char *name, int directory) {
    DirEntry e; uint32_t off; if(!find_entry(parent,name,&e,&off)||!!(e.attr&0x10)!=directory){puts("remove: entry not found or wrong type");return;}
    if(directory){uint32_t c=entry_cluster(&e);DirEntry child;char nm[13];uint32_t max=fs.sectors_per_fat*(uint32_t)fs.bytes_per_sector/4;
        for(uint32_t guard=0;c>=2&&c<max&&guard<max;++guard){uint32_t bytes=(uint32_t)fs.bytes_per_sector*fs.sectors_per_cluster;for(uint32_t p=0;p+sizeof(child)<=bytes;p+=sizeof(child)){fseek(fs.image,(long)(cluster_offset(c)+p),SEEK_SET);fread(&child,sizeof(child),1,fs.image);if(!child.name[0])break;if(child.name[0]==0xe5||child.attr==0x0f)continue;nm[0]=child.name[0];nm[1]=child.name[1];if(!(nm[0]=='.'&&(nm[1]==' '||nm[1]=='.'))){puts("rmdir: directory not empty");return;}}uint32_t next=fat_get(c);if(next>=0x0ffffff8U)break;c=next;}}
    e.name[0]=0xe5;if(!save_entry(off,&e)){puts("remove: image write failed");return;}if(entry_cluster(&e))free_cluster_chain(entry_cluster(&e));
}
void command_rm(int argc,char **argv){uint32_t p;char leaf[256];if(argc!=2||!parent_for(argv[1],&p,leaf)){puts("usage: rm NAME");return;}remove_entry(p,leaf,0);}
void command_rmdir(int argc,char **argv){uint32_t p;char leaf[256];if(argc!=2||!parent_for(argv[1],&p,leaf)){puts("usage: rmdir NAME");return;}remove_entry(p,leaf,1);}
