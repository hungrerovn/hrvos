//! initrd (tar ustar nhúng trong kernel, chỉ đọc) + bảng file descriptor mỗi process.

use alloc::collections::BTreeMap;
use alloc::{string::String, vec, vec::Vec};

pub const ENOENT: i64 = -2;
pub const EBADF: i64 = -9;
pub const EACCES: i64 = -13;
pub const ENOTDIR: i64 = -20;
pub const EISDIR: i64 = -21;
pub const EINVAL: i64 = -22;
pub const EMFILE: i64 = -24;
pub const ESPIPE: i64 = -29;
pub const EROFS: i64 = -30;

const MAX_FDS: usize = 64;
const S_IFREG_RO: u32 = 0o100444;
const S_IFCHR: u32 = 0o020620;
pub const S_IFDIR_RO: u32 = 0o040555;
const O_DIRECTORY: u64 = 0o200000;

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

/// Duyệt mọi entry của tar: (đường dẫn đã chuẩn hoá, bỏ '/' cuối; typeflag; dữ liệu).
fn walk(tar: &'static [u8], mut f: impl FnMut(&str, u8, &'static [u8])) {
    let mut off = 0usize;
    while off + 512 <= tar.len() {
        let h = &tar[off..off + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let size = parse_octal(&h[124..136]);
        let typ = h[156];
        let ds = off + 512;
        let de = match ds.checked_add(size) {
            Some(e) if e <= tar.len() => e,
            _ => break, // archive hỏng
        };
        let next = ds + ((size + 511) & !511);
        let mut full = String::new();
        let prefix = cstr(&h[345..500]);
        if !prefix.is_empty() {
            if let Ok(p) = core::str::from_utf8(prefix) {
                full.push_str(p);
                full.push('/');
            }
        }
        match core::str::from_utf8(cstr(&h[0..100])) {
            Ok(n) => full.push_str(n),
            Err(_) => {
                off = next;
                continue;
            }
        }
        let norm = normalize(&full).trim_end_matches('/');
        f(norm, typ, &tar[ds..de]);
        off = next;
    }
}

/// (st_mode, st_size) của `path` (đường dẫn tuyệt đối đã resolve). Thư mục có thể chỉ tồn tại
/// ngầm (có file nằm dưới nó) dù tar không có entry riêng.
pub fn stat_in(tar: &'static [u8], path: &str) -> Option<(u32, u64)> {
    let p = normalize(path).trim_end_matches('/');
    if p.is_empty() {
        return Some((S_IFDIR_RO, 0)); // gốc
    }
    let mut res: Option<(u32, u64)> = None;
    walk(tar, |norm, typ, data| {
        if norm == p {
            if typ == b'5' {
                res = Some((S_IFDIR_RO, 0));
            } else if (typ == b'0' || typ == 0) && res.is_none() {
                res = Some((S_IFREG_RO, data.len() as u64));
            }
        } else if norm.len() > p.len() && norm.starts_with(p) && norm.as_bytes()[p.len()] == b'/' {
            res = Some((S_IFDIR_RO, 0)); // có thứ nằm dưới => là thư mục
        }
    });
    res
}

/// Liệt kê thư mục: (tên, là_thư_mục), bắt đầu bằng "." và "..", còn lại theo thứ tự tên.
pub fn list_dir_in(tar: &'static [u8], path: &str) -> Option<Vec<(String, bool)>> {
    match stat_in(tar, path) {
        Some((m, _)) if m == S_IFDIR_RO => {}
        _ => return None,
    }
    let p = normalize(path).trim_end_matches('/');
    let mut map: BTreeMap<String, bool> = BTreeMap::new();
    walk(tar, |norm, typ, _| {
        let rest = if p.is_empty() {
            norm
        } else if norm.len() > p.len() && norm.starts_with(p) && norm.as_bytes()[p.len()] == b'/' {
            &norm[p.len() + 1..]
        } else {
            return;
        };
        if rest.is_empty() {
            return;
        }
        let comp = rest.split('/').next().unwrap();
        let is_dir = rest.contains('/') || typ == b'5';
        let e = map.entry(String::from(comp)).or_insert(false);
        *e = *e || is_dir;
    });
    let mut out = vec![(String::from("."), true), (String::from(".."), true)];
    out.extend(map);
    Some(out)
}

pub fn stat_path_abs(path: &str) -> Option<(u32, u64)> {
    stat_in(INITRD, path)
}

pub fn list_dir(path: &str) -> Option<Vec<(String, bool)>> {
    list_dir_in(INITRD, path)
}

/// Ghép `path` với `cwd` rồi chuẩn hoá "." và ".." (".." ở gốc thì đứng yên). Luôn trả đường tuyệt đối.
pub fn resolve(cwd: &str, path: &str) -> String {
    let base = if path.starts_with('/') { "" } else { cwd };
    let mut parts: Vec<&str> = Vec::new();
    for comp in base.split('/').chain(path.split('/')) {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let mut out = String::new();
    for c in &parts {
        out.push('/');
        out.push_str(c);
    }
    if out.is_empty() {
        out.push('/');
    }
    out
}

// ---- bảng fd ----

#[derive(Clone)]
pub enum FdEntry {
    Console,
    File { data: &'static [u8], pos: usize },
    Dir { path: String, pos: usize }, // pos = chỉ số entry kế tiếp của getdents64
    Pipe(pipe::PipeEnd), // đầu đọc hoặc đầu ghi của một pipe
}

/// Mỗi process một bảng. `fork` clone bảng (offset của file bị tách riêng, khác Linux; chưa quan trọng).
#[derive(Clone)]
pub struct FdTable {
    fds: Vec<Option<FdEntry>>,
    cwd: String, // thư mục làm việc (trạng thái fs của process; fork clone theo, execve giữ nguyên)
    cloexec: u64, // bit i = fd i đóng khi execve (O_CLOEXEC / FD_CLOEXEC); MAX_FDS = 64 nên vừa 1 u64
}

impl FdTable {
    pub fn new_std() -> Self {
        FdTable {
            fds: vec![Some(FdEntry::Console), Some(FdEntry::Console), Some(FdEntry::Console)],
            cwd: String::from("/"),
            cloexec: 0,
        }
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
    /// Đường dẫn tương đối tính từ cwd. Mở thư mục cho ra fd kiểu Dir (dùng với getdents64).
    pub fn open(&mut self, path: &str, flags: u64) -> i64 {
        let full = resolve(&self.cwd, path);
        if let Some((m, _)) = stat_path_abs(&full) {
            if m == S_IFDIR_RO {
                if flags & 3 != 0 {
                    return EISDIR;
                }
                return self.alloc(FdEntry::Dir { path: full, pos: 0 });
            }
        }
        if flags & O_DIRECTORY != 0 {
            return if lookup(&full).is_some() { ENOTDIR } else { ENOENT };
        }
        if flags & 3 != 0 || flags & 0o100 != 0 {
            // O_WRONLY / O_RDWR / O_CREAT
            return if lookup(&full).is_some() { EROFS } else { EACCES };
        }
        match lookup(&full) {
            Some(data) => self.alloc(FdEntry::File { data, pos: 0 }),
            None => ENOENT,
        }
    }

    pub fn stat_path(&self, path: &str) -> Option<(u32, u64)> {
        stat_path_abs(&resolve(&self.cwd, path))
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    pub fn chdir(&mut self, path: &str) -> i64 {
        let full = resolve(&self.cwd, path);
        match stat_path_abs(&full) {
            Some((m, _)) if m == S_IFDIR_RO => {
                self.cwd = full;
                0
            }
            Some(_) => ENOTDIR,
            None => ENOENT,
        }
    }

    pub fn dir_state(&self, fd: u64) -> Result<(String, usize), i64> {
        match self.fds.get(fd as usize) {
            Some(Some(FdEntry::Dir { path, pos })) => Ok((path.clone(), *pos)),
            Some(Some(_)) => Err(ENOTDIR),
            _ => Err(EBADF),
        }
    }

    pub fn dir_set_pos(&mut self, fd: u64, new_pos: usize) {
        if let Some(FdEntry::Dir { pos, .. }) = self.slot(fd) {
            *pos = new_pos;
        }
    }

    /// dup/F_DUPFD: nhân bản fd `old` vào fd trống nhỏ nhất >= `min`.
    pub fn dup_min(&mut self, old: u64, min: u64) -> i64 {
        let e = match self.fds.get(old as usize) {
            Some(Some(e)) => e.clone(),
            _ => return EBADF,
        };
        let min = min as usize;
        if min >= MAX_FDS {
            return -22; // EINVAL
        }
        while self.fds.len() < min {
            self.fds.push(None);
        }
        let mut i = min;
        loop {
            if i >= self.fds.len() {
                if self.fds.len() >= MAX_FDS {
                    return EMFILE;
                }
                self.fds.push(Some(e));
                return i as i64;
            }
            if self.fds[i].is_none() {
                self.fds[i] = Some(e);
                return i as i64;
            }
            i += 1;
        }
    }

    /// dup2: nhân bản `old` vào đúng fd `new` (đóng `new` cũ nếu đang mở).
    pub fn dup2(&mut self, old: u64, new: u64) -> i64 {
        let e = match self.fds.get(old as usize) {
            Some(Some(e)) => e.clone(),
            _ => return EBADF,
        };
        if old == new {
            return new as i64;
        }
        let n = new as usize;
        if n >= MAX_FDS {
            return EBADF;
        }
        while self.fds.len() <= n {
            self.fds.push(None);
        }
        self.fds[n] = Some(e);
        new as i64
    }

    pub fn set_cloexec(&mut self, fd: u64, on: bool) {
        if fd < MAX_FDS as u64 {
            if on {
                self.cloexec |= 1u64 << fd;
            } else {
                self.cloexec &= !(1u64 << fd);
            }
        }
    }

    pub fn get_cloexec(&self, fd: u64) -> bool {
        fd < MAX_FDS as u64 && self.cloexec & (1u64 << fd) != 0
    }

    /// dup/F_DUPFD(_CLOEXEC): như `dup_min` nhưng đặt cờ cloexec cho fd mới.
    pub fn dup_min_x(&mut self, old: u64, min: u64, cloexec: bool) -> i64 {
        let r = self.dup_min(old, min);
        if r >= 0 {
            self.set_cloexec(r as u64, cloexec);
        }
        r
    }

    /// dup2/dup3: như `dup2` nhưng đặt cờ cloexec cho fd đích.
    pub fn dup2_x(&mut self, old: u64, new: u64, cloexec: bool) -> i64 {
        let r = self.dup2(old, new);
        if r >= 0 && old != new {
            self.set_cloexec(r as u64, cloexec);
        }
        r
    }

    /// execve: bỏ các fd có cờ cloexec. Trả các entry bị bỏ để caller drop NGOÀI lock.
    pub fn close_cloexec(&mut self) -> Vec<FdEntry> {
        let mut out = Vec::new();
        let n = self.fds.len().min(MAX_FDS);
        for i in 0..n {
            if self.cloexec & (1u64 << i) != 0 {
                if let Some(e) = self.fds[i].take() {
                    out.push(e);
                }
            }
        }
        self.cloexec = 0;
        out
    }

    /// pipe2: tạo cặp (fd đọc, fd ghi). Lỗi thì không rò fd.
    pub fn pipe(&mut self, cloexec: bool) -> Result<(i64, i64), i64> {
        let (r, w) = pipe::new_pair();
        let rfd = self.alloc(FdEntry::Pipe(r));
        if rfd < 0 {
            return Err(rfd);
        }
        let wfd = self.alloc(FdEntry::Pipe(w));
        if wfd < 0 {
            self.close(rfd as u64);
            return Err(wfd);
        }
        self.set_cloexec(rfd as u64, cloexec);
        self.set_cloexec(wfd as u64, cloexec);
        Ok((rfd, wfd))
    }

    /// Nếu `fd` là đầu pipe: trả (pipe, đó_là_đầu_ghi). Không đổi bộ đếm.
    pub fn pipe_of(&self, fd: u64) -> Option<(alloc::sync::Arc<pipe::Pipe>, bool)> {
        match self.fds.get(fd as usize) {
            Some(Some(FdEntry::Pipe(e))) => Some((e.pipe.clone(), e.write)),
            _ => None,
        }
    }

    pub fn close(&mut self, fd: u64) -> i64 {
        match self.fds.get_mut(fd as usize) {
            Some(s) if s.is_some() => {
                *s = None;
                self.cloexec &= !(1u64 << fd);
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
            Some(FdEntry::Dir { .. }) => Err(EISDIR),
            Some(FdEntry::Pipe(_)) => Err(EBADF), // pipe đọc qua đường riêng (sys_read)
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
            Some(FdEntry::Dir { pos, .. }) => {
                if whence == 0 && off >= 0 {
                    *pos = off as usize; // rewinddir
                    off
                } else {
                    EINVAL
                }
            }
            Some(FdEntry::Console) | Some(FdEntry::Pipe(_)) => ESPIPE,
            None => EBADF,
        }
    }

    /// (st_mode, st_size)
    pub fn stat_info(&self, fd: u64) -> Result<(u32, u64), i64> {
        match self.fds.get(fd as usize) {
            Some(Some(FdEntry::File { data, .. })) => Ok((S_IFREG_RO, data.len() as u64)),
            Some(Some(FdEntry::Console)) => Ok((S_IFCHR, 0)),
            Some(Some(FdEntry::Dir { .. })) => Ok((S_IFDIR_RO, 0)),
            Some(Some(FdEntry::Pipe(_))) => Ok((0o010600, 0)), // S_IFIFO
            _ => Err(EBADF),
        }
    }
}

/// Điền `struct stat` x86_64 (144 byte): ino@8, nlink@16, mode@24, uid@28, gid@32, size@48, blksize@56, blocks@64.
pub fn fill_stat(buf: &mut [u8; 144], mode: u32, size: u64) {
    *buf = [0; 144];
    let nlink: u64 = if mode & 0o170000 == 0o040000 { 2 } else { 1 };
    buf[8..16].copy_from_slice(&1u64.to_le_bytes());
    buf[16..24].copy_from_slice(&nlink.to_le_bytes());
    buf[24..28].copy_from_slice(&mode.to_le_bytes());
    buf[48..56].copy_from_slice(&size.to_le_bytes());
    buf[56..64].copy_from_slice(&4096u64.to_le_bytes());
    buf[64..72].copy_from_slice(&size.div_ceil(512).to_le_bytes());
}

/// Pipe: buffer dùng chung giữa các đầu. Đếm số đầu đọc/ghi còn mở để biết khi nào EOF / EPIPE.
pub mod pipe {
    use alloc::collections::VecDeque;
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use spin::Mutex;

    pub const PIPE_CAP: usize = 65536;

    pub struct Pipe {
        pub buf: Mutex<VecDeque<u8>>,
        pub readers: AtomicUsize,
        pub writers: AtomicUsize,
    }

    /// Một đầu pipe. Clone (fork/dup) tăng bộ đếm, Drop (close/thoát process) giảm bộ đếm.
    pub struct PipeEnd {
        pub pipe: Arc<Pipe>,
        pub write: bool,
    }

    impl PipeEnd {
        fn counter(&self) -> &AtomicUsize {
            if self.write { &self.pipe.writers } else { &self.pipe.readers }
        }
    }

    impl Clone for PipeEnd {
        fn clone(&self) -> Self {
            self.counter().fetch_add(1, Ordering::SeqCst);
            PipeEnd { pipe: self.pipe.clone(), write: self.write }
        }
    }

    impl Drop for PipeEnd {
        fn drop(&mut self) {
            self.counter().fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// (đầu đọc, đầu ghi), mỗi đầu đếm 1.
    pub fn new_pair() -> (PipeEnd, PipeEnd) {
        let p = Arc::new(Pipe {
            buf: Mutex::new(VecDeque::new()),
            readers: AtomicUsize::new(1),
            writers: AtomicUsize::new(1),
        });
        (PipeEnd { pipe: p.clone(), write: false }, PipeEnd { pipe: p, write: true })
    }
}
