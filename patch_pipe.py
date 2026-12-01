import re, sys, os
root = sys.argv[1]

def rd(rel):
    return open(os.path.join(root, rel)).read()
def wr(rel, s):
    open(os.path.join(root, rel), "w").write(s)
def rep(s, old, new, what):
    assert old in s, "khong thay: " + what
    return s.replace(old, new, 1)

# =============== src/fs/mod.rs ===============
s = rd("src/fs/mod.rs")
if "pub mod pipe" not in s:
    assert "pub fn dup_min" in s, "can ap patch_dup.py truoc"

    s = rep(s, "    Dir { path: String, pos: usize }, // pos = chỉ số entry kế tiếp của getdents64\n",
            "    Dir { path: String, pos: usize }, // pos = chỉ số entry kế tiếp của getdents64\n"
            "    Pipe(pipe::PipeEnd), // đầu đọc hoặc đầu ghi của một pipe\n", "FdEntry::Dir")

    s = rep(s, "    cwd: String, // thư mục làm việc (trạng thái fs của process; fork clone theo, execve giữ nguyên)\n",
            "    cwd: String, // thư mục làm việc (trạng thái fs của process; fork clone theo, execve giữ nguyên)\n"
            "    cloexec: u64, // bit i = fd i đóng khi execve (O_CLOEXEC / FD_CLOEXEC); MAX_FDS = 64 nên vừa 1 u64\n", "struct FdTable")

    s = rep(s, '            cwd: String::from("/"),\n', '            cwd: String::from("/"),\n            cloexec: 0,\n', "new_std")

    s = rep(s, "            Some(FdEntry::Dir { .. }) => Err(EISDIR),\n",
            "            Some(FdEntry::Dir { .. }) => Err(EISDIR),\n"
            "            Some(FdEntry::Pipe(_)) => Err(EBADF), // pipe đọc qua đường riêng (sys_read)\n", "read_slice")
    s = rep(s, "            Some(FdEntry::Console) => ESPIPE,\n",
            "            Some(FdEntry::Console) | Some(FdEntry::Pipe(_)) => ESPIPE,\n", "lseek")
    s = rep(s, "            Some(Some(FdEntry::Dir { .. })) => Ok((S_IFDIR_RO, 0)),\n",
            "            Some(Some(FdEntry::Dir { .. })) => Ok((S_IFDIR_RO, 0)),\n"
            "            Some(Some(FdEntry::Pipe(_))) => Ok((0o010600, 0)), // S_IFIFO\n", "stat_info")

    s = rep(s, "            Some(s) if s.is_some() => {\n                *s = None;\n                0\n",
            "            Some(s) if s.is_some() => {\n                *s = None;\n                self.cloexec &= !(1u64 << fd);\n                0\n", "close")

    methods = '''    pub fn set_cloexec(&mut self, fd: u64, on: bool) {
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

'''
    s = rep(s, "    pub fn close(&mut self, fd: u64) -> i64 {", methods + "    pub fn close(&mut self, fd: u64) -> i64 {", "FdTable::close")

    s += '''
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
'''
    wr("src/fs/mod.rs", s)

# =============== src/syscall/mod.rs ===============
s = rd("src/syscall/mod.rs")
if "fn sys_pipe2" not in s:
    assert "fn sys_fcntl" in s, "can ap patch_dup.py truoc"

    s = rep(s, "        32 => with_current_fds(|f| f.dup_min(a1, 0)),\n",
            "        32 => with_current_fds(|f| f.dup_min_x(a1, 0, false)),\n", "arm 32")
    s = rep(s, "        33 => with_current_fds(|f| f.dup2(a1, a2)),\n",
            "        33 => with_current_fds(|f| f.dup2_x(a1, a2, false)),\n", "arm 33")
    s = rep(s, "        292 => with_current_fds(|f| f.dup2(a1, a2)), // dup3: bỏ qua O_CLOEXEC\n",
            "        292 => {\n"
            "            // dup3: old == new là EINVAL; O_CLOEXEC = 0o2000000\n"
            "            if a1 == a2 { EINVAL } else { with_current_fds(|f| f.dup2_x(a1, a2, a3 & 0o2000000 != 0)) }\n"
            "        }\n"
            "        22 => sys_pipe2(a1, 0),\n"
            "        293 => sys_pipe2(a1, a2),\n", "arm 292")

    s, n = re.subn(r"fn sys_fcntl\(.*?\n}\n", '''fn sys_fcntl(fd: u64, cmd: u64, arg: u64) -> i64 {
    match cmd {
        0 => with_current_fds(|f| f.dup_min_x(fd, arg, false)),   // F_DUPFD
        1030 => with_current_fds(|f| f.dup_min_x(fd, arg, true)), // F_DUPFD_CLOEXEC
        1 => {
            // F_GETFD
            with_current_fds(|f| if f.exists(fd) { f.get_cloexec(fd) as i64 } else { EBADF })
        }
        2 => {
            // F_SETFD
            with_current_fds(|f| {
                if f.exists(fd) {
                    f.set_cloexec(fd, arg & 1 != 0);
                    0
                } else {
                    EBADF
                }
            })
        }
        3 | 4 => {
            // F_GETFL/F_SETFL: chưa có O_NONBLOCK
            if with_current_fds(|f| f.exists(fd)) { 0 } else { EBADF }
        }
        _ => EINVAL,
    }
}
''', s, count=1, flags=re.S)
    assert n == 1, "khong thay sys_fcntl"

    s = rep(s, "        Ok(p) => with_current_fds(|f| f.open(&p, flags)),\n",
            "        Ok(p) => with_current_fds(|f| {\n"
            "            let fd = f.open(&p, flags);\n"
            "            if fd >= 0 && flags & 0o2000000 != 0 {\n"
            "                f.set_cloexec(fd as u64, true);\n"
            "            }\n"
            "            fd\n"
            "        }),\n", "sys_open")

    s = rep(s, "fn sys_write(fd: u64, buf: u64, len: u64) -> i64 {\n",
            "fn sys_write(fd: u64, buf: u64, len: u64) -> i64 {\n"
            "    if let Some((p, is_write)) = with_current_fds(|f| f.pipe_of(fd)) {\n"
            "        return if is_write { pipe_write(&p, buf, len) } else { EBADF };\n"
            "    }\n", "sys_write")
    s = rep(s, "fn sys_writev(fd: u64, iov: u64, cnt: u64) -> i64 {\n    if !with_current_fds(|f| f.is_console(fd)) {",
            "fn sys_writev(fd: u64, iov: u64, cnt: u64) -> i64 {\n    if !with_current_fds(|f| f.is_console(fd) || f.pipe_of(fd).is_some()) {", "sys_writev")
    s = rep(s, "    if with_current_fds(|f| f.is_console(fd)) {\n        // stdin: đọc chặn từ TTY",
            "    if let Some((p, is_write)) = with_current_fds(|f| f.pipe_of(fd)) {\n"
            "        return if is_write { EBADF } else { pipe_read(&p, buf, len) };\n"
            "    }\n"
            "    if with_current_fds(|f| f.is_console(fd)) {\n        // stdin: đọc chặn từ TTY", "sys_read")

    s = rep(s, "        Ok((entry, sp)) => unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, sp) },\n",
            "        Ok((entry, sp)) => {\n"
            "            let closed = with_current_fds(|f| f.close_cloexec());\n"
            "            drop(closed); // nhả các đầu pipe O_CLOEXEC ngoài lock\n"
            "            unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, sp) }\n"
            "        }\n", "sys_execve")

    s += '''
const EPIPE: i64 = -32;

/// Đọc pipe: có dữ liệu thì trả ngay; rỗng mà còn đầu ghi thì nhường CPU rồi thử lại; hết đầu ghi thì EOF (0).
fn pipe_read(p: &alloc::sync::Arc<crate::fs::pipe::Pipe>, buf: u64, len: u64) -> i64 {
    let len = len as usize;
    loop {
        // đọc số đầu ghi TRƯỚC khi xét buffer, để không bỏ sót dữ liệu ghi vào phút chót
        let no_writers = p.writers.load(core::sync::atomic::Ordering::SeqCst) == 0;
        let chunk: alloc::vec::Vec<u8> = {
            let mut b = p.buf.lock();
            let n = len.min(b.len());
            let v: alloc::vec::Vec<u8> = b.drain(..n).collect();
            v
        };
        if !chunk.is_empty() {
            unsafe { core::ptr::copy_nonoverlapping(chunk.as_ptr(), buf as *mut u8, chunk.len()) };
            return chunk.len() as i64;
        }
        if no_writers {
            return 0;
        }
        crate::kernel::sched::yield_now();
    }
}

/// Ghi pipe: ghi hết `len` byte (chờ khi đầy); không còn đầu đọc thì EPIPE (chưa có SIGPIPE).
fn pipe_write(p: &alloc::sync::Arc<crate::fs::pipe::Pipe>, buf: u64, len: u64) -> i64 {
    let len = len.min(65536);
    if len == 0 {
        return 0;
    }
    if !user_range_ok(buf, len) {
        return EFAULT;
    }
    let data = unsafe { core::slice::from_raw_parts(buf as *const u8, len as usize) }.to_vec();
    let mut off = 0usize;
    loop {
        if p.readers.load(core::sync::atomic::Ordering::SeqCst) == 0 {
            return if off > 0 { off as i64 } else { EPIPE };
        }
        {
            let mut b = p.buf.lock();
            let room = crate::fs::pipe::PIPE_CAP - b.len();
            let n = room.min(data.len() - off);
            b.extend(data[off..off + n].iter().copied());
            off += n;
        }
        if off == data.len() {
            return off as i64;
        }
        crate::kernel::sched::yield_now();
    }
}

fn sys_pipe2(out: u64, flags: u64) -> i64 {
    if !user_range_ok(out, 8) {
        return EFAULT;
    }
    match with_current_fds(|f| f.pipe(flags & 0o2000000 != 0)) {
        Ok((r, w)) => {
            unsafe {
                (out as *mut i32).write_unaligned(r as i32);
                ((out + 4) as *mut i32).write_unaligned(w as i32);
            }
            0
        }
        Err(e) => e,
    }
}
'''
    wr("src/syscall/mod.rs", s)

# =============== src/tests.rs ===============
s = rd("src/tests.rs")
if "fn pipe_basic_counts_and_eof" not in s:
    s += '''
#[test_case]
fn pipe_basic_counts_and_eof() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    let (r, w) = t.pipe(false).unwrap();
    assert!(r >= 3 && w == r + 1);
    let (p, is_w) = t.pipe_of(w as u64).unwrap();
    assert!(is_w);
    p.buf.lock().extend(b"abc".iter().copied());
    // nhân đôi đầu ghi rồi đóng bản gốc: vẫn còn 1 writer
    let w2 = t.dup_min(w as u64, 10);
    assert!(w2 >= 10);
    assert_eq!(t.close(w as u64), 0);
    assert_eq!(p.writers.load(Ordering::SeqCst), 1);
    assert_eq!(t.close(w2 as u64), 0);
    assert_eq!(p.writers.load(Ordering::SeqCst), 0); // hết writer: reader sẽ thấy EOF sau khi đọc hết "abc"
    assert_eq!(t.stat_info(r as u64), Ok((0o010600, 0)));
    assert_eq!(t.lseek(r as u64, 0, 0), -29); // ESPIPE
    // fork (clone bảng) tăng bộ đếm, drop bảng giảm
    let t2 = t.clone();
    assert_eq!(p.readers.load(Ordering::SeqCst), 2);
    drop(t2);
    assert_eq!(p.readers.load(Ordering::SeqCst), 1);
    assert_eq!(t.close(r as u64), 0);
    assert_eq!(p.readers.load(Ordering::SeqCst), 0); // writer sau đó nhận EPIPE
}

#[test_case]
fn fdtable_cloexec_closes_on_exec() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    let (r, w) = t.pipe(true).unwrap();
    let keep = t.dup_min_x(0, 20, false);
    let ce = t.dup_min_x(0, 30, true);
    assert!(keep >= 20 && ce >= 30);
    assert!(t.get_cloexec(r as u64) && t.get_cloexec(ce as u64) && !t.get_cloexec(keep as u64));
    let closed = t.close_cloexec();
    assert_eq!(closed.len(), 3);
    assert!(!t.exists(r as u64) && !t.exists(w as u64) && !t.exists(ce as u64));
    assert!(t.exists(keep as u64));
    // đóng rồi mở lại fd cũ thì cờ cloexec không còn dính
    assert_eq!(t.dup2_x(0, r as u64, false), r);
    assert!(!t.get_cloexec(r as u64));
}
'''
    wr("src/tests.rs", s)
print("OK")
