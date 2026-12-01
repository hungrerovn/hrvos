import re, sys, os
root = sys.argv[1]

p = os.path.join(root, "src/fs/mod.rs")
s = open(p).read()
if "pub fn dup_min" not in s:
    new = '''    /// dup/F_DUPFD: nhân bản fd `old` vào fd trống nhỏ nhất >= `min`.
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

'''
    marker = "    pub fn close(&mut self, fd: u64) -> i64 {"
    assert marker in s, "khong thay FdTable::close"
    s = s.replace(marker, new + marker, 1)
    open(p, "w").write(s)

p = os.path.join(root, "src/syscall/mod.rs")
s = open(p).read()
if "fn sys_fcntl" not in s:
    s, n = re.subn(r"^(\s*)72 => 0,.*$", r"\g<1>72 => sys_fcntl(a1, a2, a3),", s, count=1, flags=re.M)
    assert n == 1, "khong thay dong '72 => 0'"
    anchor = "        3 => with_current_fds(|f| f.close(a1)),\n"
    assert anchor in s, "khong thay arm close"
    s = s.replace(anchor, anchor + '''        32 => with_current_fds(|f| f.dup_min(a1, 0)),
        33 => with_current_fds(|f| f.dup2(a1, a2)),
        292 => with_current_fds(|f| f.dup2(a1, a2)), // dup3: bỏ qua O_CLOEXEC
        109 | 112 => current_id() as i64, // setpgid/setsid
        111 | 121 => current_id() as i64, // getpgrp/getpgid
''', 1)
    s += '''
fn sys_fcntl(fd: u64, cmd: u64, arg: u64) -> i64 {
    match cmd {
        0 | 1030 => with_current_fds(|f| f.dup_min(fd, arg)), // F_DUPFD, F_DUPFD_CLOEXEC
        1 | 2 | 3 | 4 => {
            if with_current_fds(|f| f.exists(fd)) { 0 } else { EBADF }
        }
        _ => EINVAL,
    }
}
'''
    open(p, "w").write(s)
print("OK")
