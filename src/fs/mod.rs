//! initrd (tar ustar nhúng trong kernel, chỉ đọc) + bảng file descriptor mỗi process.

use alloc::{string::String, vec, vec::Vec};

pub const ENOENT: i64 = -2;
pub const EBADF: i64 = -9;
pub const EACCES: i64 = -13;
pub const EINVAL: i64 = -22;
pub const EMFILE: i64 = -24;
pub const ESPIPE: i64 = -29;
pub const EROFS: i64 = -30;

const MAX_FDS: usize = 64;
const S_IFREG_RO: u32 = 0o100444;
const S_IFCHR: u32 = 0o020620;

#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

// Căn 16 byte: dữ liệu file nằm ở offset bội 512 nên ELF trong initrd cũng căn 16 (xmas_elf cần).
static INITRD_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/initrd.tar"));
pub static INITRD: &[u8] = &INITRD_ALIGNED.0;

// ---- đọc tar ----

fn cstr(b: &[u8]) -> &[u8] {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    &b[..n]
}

fn parse_octal(b: &[u8]) -> usize {
    let mut n = 0usize;
    let mut started = false;
    for &c in b {
        if (b'0'..=b'7').contains(&c) {
            n = n * 8 + (c - b'0') as usize;
            started = true;
        } else if started || c == 0 {
            break; // gặp NUL/space sau chữ số thì hết
        }
        // space đứng đầu: bỏ qua
    }
    n
}

fn normalize(p: &str) -> &str {
    let mut s = p;
    loop {
        if let Some(r) = s.strip_prefix("./") {
            s = r;
        } else if let Some(r) = s.strip_prefix('/') {
            s = r;
        } else {
            return s;
        }
    }
}

/// Tìm file thường `path` trong một khối tar. Trả về nội dung (nằm ngay trong khối tar).
pub fn lookup_in(tar: &'static [u8], path: &str) -> Option<&'static [u8]> {
    let want = normalize(path);
    let mut off = 0usize;
    while off + 512 <= tar.len() {
        let h = &tar[off..off + 512];
        if h.iter().all(|&b| b == 0) {
            break; // block 0 = hết archive
        }
        let size = parse_octal(&h[124..136]);
        let typ = h[156];
        let name = cstr(&h[0..100]);
        let prefix = cstr(&h[345..500]);
        let data_start = off + 512;
        let data_end = data_start.checked_add(size)?;
        if data_end > tar.len() {
            return None; // archive hỏng
        }
        if typ == b'0' || typ == 0 {
            let mut full = String::new();
            if !prefix.is_empty() {
                full.push_str(core::str::from_utf8(prefix).ok()?);
                full.push('/');
            }
            full.push_str(core::str::from_utf8(name).ok()?);
            if normalize(&full) == want {
                return Some(&tar[data_start..data_end]);
            }
        }
        off = data_start + ((size + 511) & !511);
    }
    None
}

pub fn lookup(path: &str) -> Option<&'static [u8]> {
    lookup_in(INITRD, path)
}

// ---- bảng fd ----

#[derive(Clone)]
pub enum FdEntry {
    Console,
    File { data: &'static [u8], pos: usize },
}

/// Mỗi process một bảng. `fork` clone bảng (offset của file bị tách riêng, khác Linux; chưa quan trọng).
#[derive(Clone)]
pub struct FdTable {
    fds: Vec<Option<FdEntry>>,
}

impl FdTable {
    pub fn new_std() -> Self {
        FdTable { fds: vec![Some(FdEntry::Console), Some(FdEntry::Console), Some(FdEntry::Console)] }
    }

    fn slot(&mut self, fd: u64) -> Option<&mut FdEntry> {
        self.fds.get_mut(fd as usize).and_then(|e| e.as_mut())
    }

    pub fn is_console(&self, fd: u64) -> bool {
        matches!(self.fds.get(fd as usize), Some(Some(FdEntry::Console)))
    }

    pub fn exists(&self, fd: u64) -> bool {
        matches!(self.fds.get(fd as usize), Some(Some(_)))
    }

    fn alloc(&mut self, e: FdEntry) -> i64 {
        if let Some(i) = self.fds.iter().position(|s| s.is_none()) {
            self.fds[i] = Some(e);
            return i as i64;
        }
        if self.fds.len() >= MAX_FDS {
            return EMFILE;
        }
        self.fds.push(Some(e));
        (self.fds.len() - 1) as i64
    }

    /// `flags` kiểu Linux: initrd chỉ đọc nên chỉ nhận O_RDONLY (bit 0-1 = 0).
    pub fn open(&mut self, path: &str, flags: u64) -> i64 {
        if flags & 3 != 0 || flags & 0o100 != 0 {
            // O_WRONLY / O_RDWR / O_CREAT
            return if lookup(path).is_some() { EROFS } else { EACCES };
        }
        match lookup(path) {
            Some(data) => self.alloc(FdEntry::File { data, pos: 0 }),
            None => ENOENT,
        }
    }

    pub fn close(&mut self, fd: u64) -> i64 {
        match self.fds.get_mut(fd as usize) {
            Some(s) if s.is_some() => {
                *s = None;
                0
            }
            _ => EBADF,
        }
    }

    /// Tiến offset và trả đoạn dữ liệu (tối đa `max` byte) để caller chép sang user SAU khi nhả lock.
    /// Console: chưa có stdin nên đọc ra EOF (rỗng).
    pub fn read_slice(&mut self, fd: u64, max: usize) -> Result<&'static [u8], i64> {
        match self.slot(fd) {
            Some(FdEntry::File { data, pos }) => {
                let data: &'static [u8] = *data;
                let n = max.min(data.len().saturating_sub(*pos));
                let out = &data[*pos..*pos + n];
                *pos += n;
                Ok(out)
            }
            Some(FdEntry::Console) => Ok(&[]),
            None => Err(EBADF),
        }
    }

    pub fn lseek(&mut self, fd: u64, off: i64, whence: u64) -> i64 {
        match self.slot(fd) {
            Some(FdEntry::File { data, pos }) => {
                let base: i64 = match whence {
                    0 => 0,
                    1 => *pos as i64,
                    2 => data.len() as i64,
                    _ => return EINVAL,
                };
                match base.checked_add(off) {
                    Some(n) if n >= 0 => {
                        *pos = n as usize; // seek quá cuối file được phép, read sẽ trả 0
                        n
                    }
                    _ => EINVAL,
                }
            }
            Some(FdEntry::Console) => ESPIPE,
            None => EBADF,
        }
    }

    /// (st_mode, st_size)
    pub fn stat_info(&self, fd: u64) -> Result<(u32, u64), i64> {
        match self.fds.get(fd as usize) {
            Some(Some(FdEntry::File { data, .. })) => Ok((S_IFREG_RO, data.len() as u64)),
            Some(Some(FdEntry::Console)) => Ok((S_IFCHR, 0)),
            _ => Err(EBADF),
        }
    }
}

/// Điền `struct stat` x86_64 (144 byte): nlink@16, mode@24, size@48, blksize@56.
pub fn fill_stat(buf: &mut [u8; 144], mode: u32, size: u64) {
    *buf = [0; 144];
    buf[16..24].copy_from_slice(&1u64.to_le_bytes());
    buf[24..28].copy_from_slice(&mode.to_le_bytes());
    buf[48..56].copy_from_slice(&size.to_le_bytes());
    buf[56..64].copy_from_slice(&4096u64.to_le_bytes());
}
