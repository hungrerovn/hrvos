use crate::kernel::sched::{current_id, with_current_asp, with_current_fds};
use crate::mm::addrspace::user_range_ok;
use crate::println;

/// Công tắc log debug của kernel (false = im lặng).
const LOG_EXIT: bool = false; // "[process exit, code=N]" (xem mã thoát trong shell: `echo $?`)
const LOG_UNKNOWN: bool = true; // "[syscall N chua ho tro]"
const TRACE: bool = false; // in MỌI syscall (số + 3 tham số đầu), rất ồn
use crate::fs::ENOENT;

const ENOMEM: i64 = -12;
const ENOSYS: i64 = -38;
const EBADF: i64 = -9;
const EFAULT: i64 = -14;
const EINVAL: i64 = -22;
const ENOTTY: i64 = -25;
const USER_END: u64 = 0x0000_8000_0000_0000;
const MAP_ANONYMOUS: u64 = 0x20;
/// Số từ trong frame syscall: r15 r14 r13 r12 rbp rbx r10 r9 r8 rdx rsi rdi r11 rcx rsp.
const FRAME_WORDS: usize = 15;

/// Giữ bản 3 tham số cho test.
pub fn syscall_dispatch(nr: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    syscall_dispatch5(nr, a1, a2, a3, 0, 0)
}

#[no_mangle]
pub extern "C" fn syscall_dispatch7(
    nr: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, frame: *mut u64,
) -> i64 {
    match nr {
        57 => return sys_fork(frame),
        59 => return sys_execve(a1, a2, a3),
        56 if a1 == 17 && a2 == 0 => return sys_fork(frame), // clone(SIGCHLD, 0)
        _ => {}
    }
    syscall_dispatch5(nr, a1, a2, a3, a4, a5)
}

fn sys_fork(frame: *mut u64) -> i64 {
    let child_asp = match with_current_asp(|a| a.fork()) {
        Some(a) => a,
        None => return EINVAL,
    };
    let child_fds = with_current_fds(|f| f.clone());
    let parent_fs = ::x86_64::registers::model_specific::FsBase::read().as_u64();
    let mut saved = [0u64; FRAME_WORDS];
    unsafe { core::ptr::copy_nonoverlapping(frame, saved.as_mut_ptr(), FRAME_WORDS) };
    let pid = crate::kernel::sched::spawn(move || {
        crate::kernel::sched::attach_address_space(child_asp);
        crate::kernel::sched::set_current_fds(child_fds);
        crate::kernel::sched::set_current_fs_base(parent_fs); // con thừa hưởng TLS của cha
        unsafe { crate::arch::x86_64::syscall::return_to_user(saved.as_ptr()) }
    });
    pid as i64
}

fn sys_wait4(pid: u64, status: u64) -> i64 {
    match crate::kernel::sched::wait4(pid as i64) {
        Ok((p, code)) => {
            if status != 0 {
                if !user_range_ok(status, 4) {
                    return EFAULT;
                }
                unsafe { (status as *mut i32).write_unaligned(((code & 0xff) << 8) as i32) };
            }
            p as i64
        }
        Err(e) => e,
    }
}

pub fn syscall_dispatch5(nr: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> i64 {
    if TRACE {
        println!("[sys {} {:#x} {:#x} {:#x}]", nr, a1, a2, a3);
    }
    match nr {
        0 => sys_read(a1, a2, a3),
        1 => sys_write(a1, a2, a3),
        2 => sys_open(a1, a2),
        3 => with_current_fds(|f| f.close(a1)),
        32 => with_current_fds(|f| f.dup_min_x(a1, 0, false)),
        33 => with_current_fds(|f| f.dup2_x(a1, a2, false)),
        292 => {
            // dup3: old == new là EINVAL; O_CLOEXEC = 0o2000000
            if a1 == a2 { EINVAL } else { with_current_fds(|f| f.dup2_x(a1, a2, a3 & 0o2000000 != 0)) }
        }
        22 => sys_pipe2(a1, 0),
        293 => sys_pipe2(a1, a2),
        109 | 112 => current_id() as i64, // setpgid/setsid
        111 | 121 => current_id() as i64, // getpgrp/getpgid
        5 => sys_fstat(a1, a2),
        8 => with_current_fds(|f| f.lseek(a1, a2 as i64, a3)),
        19 => sys_readv(a1, a2, a3),
        72 => sys_fcntl(a1, a2, a3),
        4 | 6 => sys_stat(a1, a2),
        13 | 131 => 0, // rt_sigaction, sigaltstack: chưa có signal nên chỉ nhận cho qua
        21 => sys_access(a1),
        24 => {
            crate::kernel::sched::yield_now();
            0
        }
        63 => sys_uname(a1),
        79 => sys_getcwd(a1, a2),
        80 => sys_chdir(a1),
        89 => EINVAL, // readlink: initrd không có symlink
        95 => 0o22,   // umask
        96 => sys_gettimeofday(a1),
        102 | 104 | 107 | 108 => 0, // getuid/getgid/geteuid/getegid: root
        110 => 1,     // getppid (chưa theo dõi thật)
        157 => 0, // prctl: bỏ qua
        201 => sys_time(a1),
        217 => sys_getdents64(a1, a2, a3),
        228 => sys_clock_gettime(a1, a2),
        257 => sys_open(a2, a3),
        262 => sys_newfstatat(a1, a2, a3, a4),
        269 => sys_access(a2), // faccessat: bỏ qua dirfd/mode // openat: bỏ qua dirfd, chỉ hỗ trợ đường dẫn tuyệt đối/tương đối từ gốc initrd
        9 => sys_mmap(a2, a4, a5),
        10 | 28 => 0, // mprotect, madvise: chưa có NX nên bỏ qua
        11 => sys_munmap(a1, a2),
        12 => with_current_asp(|a| a.brk(a1)).unwrap_or(0) as i64,
        14 => sys_sigprocmask(a3, a4),
        16 => sys_ioctl(a1, a2, a3),
        20 => sys_writev(a1, a2, a3),
        39 | 186 => current_id() as i64,
        61 => sys_wait4(a1, a2),
        60 | 231 => sys_exit(a1),
        158 => sys_arch_prctl(a1, a2),
        218 => 1,
        40 => ENOSYS, // sendfile: busybox cat tự rơi về read/write, không cần log
        _ => {
            if LOG_UNKNOWN {
                println!("[syscall {} chua ho tro]", nr);
            }
            ENOSYS
        }
    }
}

fn sys_mmap(len: u64, flags: u64, _fd: u64) -> i64 {
    if len == 0 || flags & MAP_ANONYMOUS == 0 {
        return EINVAL;
    }
    match with_current_asp(|a| a.mmap_anon(len)) {
        Some(Some(addr)) => addr as i64,
        _ => ENOMEM,
    }
}

fn sys_munmap(addr: u64, len: u64) -> i64 {
    if addr & 0xfff != 0 || len == 0 || addr >= USER_END {
        return EINVAL;
    }
    with_current_asp(|a| a.munmap(addr, len));
    0
}

fn sys_write(fd: u64, buf: u64, len: u64) -> i64 {
    if let Some((p, is_write)) = with_current_fds(|f| f.pipe_of(fd)) {
        return if is_write { pipe_write(&p, buf, len) } else { EBADF };
    }
    if !with_current_fds(|f| f.is_console(fd)) {
        return EBADF; // ghi vào file initrd: chưa hỗ trợ
    }
    let len = len.min(4096);
    if len == 0 {
        return 0; // musl flush buffer rỗng: base=NULL, len=0; from_raw_parts(NULL) là UB
    }
    if !user_range_ok(buf, len) {
        return EFAULT;
    }
    let bytes = unsafe { core::slice::from_raw_parts(buf as *const u8, len as usize) };
    for &b in bytes {
        crate::print!("{}", b as char);
    }
    len as i64
}

fn sys_writev(fd: u64, iov: u64, cnt: u64) -> i64 {
    if !with_current_fds(|f| f.is_console(fd) || f.pipe_of(fd).is_some()) {
        return EBADF;
    }
    if cnt > 16 {
        return EINVAL;
    }
    if !user_range_ok(iov, cnt * 16) {
        return EFAULT;
    }
    let mut total = 0i64;
    for i in 0..cnt {
        let p = iov + i * 16;
        let (base, len) = unsafe { (*(p as *const u64), *((p + 8) as *const u64)) };
        let r = sys_write(fd, base, len);
        if r < 0 {
            return r;
        }
        total += r;
    }
    total
}

fn sys_arch_prctl(code: u64, addr: u64) -> i64 {
    const ARCH_SET_FS: u64 = 0x1002;
    if code != ARCH_SET_FS || addr >= USER_END {
        return EINVAL;
    }
    crate::kernel::sched::set_current_fs_base(addr);
    0
}

fn sys_exit(code: u64) -> i64 {
    if LOG_EXIT {
        println!("[process exit, code={}]", code);
    }
    crate::kernel::sched::exit_code(code as i64)
}

fn sys_sigprocmask(oldset: u64, size: u64) -> i64 {
    if oldset != 0 && size == 8 {
        if !user_range_ok(oldset, 8) {
            return EFAULT;
        }
        unsafe { (oldset as *mut u64).write_unaligned(0) };
    }
    0
}

/// Đọc chuỗi C từ user (tối đa 255 byte, kiểm tra từng trang).
fn user_cstr(ptr: u64) -> Result<alloc::string::String, i64> {
    let mut bytes = alloc::vec::Vec::new();
    for i in 0..256u64 {
        let p = ptr.checked_add(i).ok_or(EFAULT)?;
        if !user_range_ok(p, 1) {
            return Err(EFAULT);
        }
        let b = unsafe { *(p as *const u8) };
        if b == 0 {
            return alloc::string::String::from_utf8(bytes).map_err(|_| EINVAL);
        }
        bytes.push(b);
    }
    Err(-36) // ENAMETOOLONG
}

fn sys_open(path: u64, flags: u64) -> i64 {
    match user_cstr(path) {
        Ok(p) => with_current_fds(|f| {
            let fd = f.open(&p, flags);
            if fd >= 0 && flags & 0o2000000 != 0 {
                f.set_cloexec(fd as u64, true);
            }
            fd
        }),
        Err(e) => e,
    }
}

fn sys_read(fd: u64, buf: u64, len: u64) -> i64 {
    let len = len.min(65536);
    if len == 0 {
        return 0;
    }
    if !user_range_ok(buf, len) {
        return EFAULT;
    }
    if let Some((p, is_write)) = with_current_fds(|f| f.pipe_of(fd)) {
        return if is_write { EBADF } else { pipe_read(&p, buf, len) };
    }
    if with_current_fds(|f| f.is_console(fd)) {
        // stdin: đọc chặn từ TTY (có thể ngủ; user_range_ok đã kiểm tra, trang user vẫn còn map)
        let data = crate::drivers::tty::read(len as usize);
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), buf as *mut u8, data.len()) };
        return data.len() as i64;
    }
    match with_current_fds(|f| f.read_slice(fd, len as usize)) {
        Ok(chunk) => {
            unsafe { core::ptr::copy_nonoverlapping(chunk.as_ptr(), buf as *mut u8, chunk.len()) };
            chunk.len() as i64
        }
        Err(e) => e,
    }
}

fn sys_readv(fd: u64, iov: u64, cnt: u64) -> i64 {
    if cnt > 16 {
        return EINVAL;
    }
    if !user_range_ok(iov, cnt * 16) {
        return EFAULT;
    }
    let mut total = 0i64;
    for i in 0..cnt {
        let p = iov + i * 16;
        let (base, len) = unsafe { (*(p as *const u64), *((p + 8) as *const u64)) };
        let r = sys_read(fd, base, len);
        if r < 0 {
            return if total > 0 { total } else { r };
        }
        total += r;
        if (r as u64) < len {
            break; // đọc ngắn: hết file
        }
    }
    total
}

fn sys_fstat(fd: u64, out: u64) -> i64 {
    if !user_range_ok(out, 144) {
        return EFAULT;
    }
    match with_current_fds(|f| f.stat_info(fd)) {
        Ok((mode, size)) => {
            let mut st = [0u8; 144];
            crate::fs::fill_stat(&mut st, mode, size);
            unsafe { core::ptr::copy_nonoverlapping(st.as_ptr(), out as *mut u8, 144) };
            0
        }
        Err(e) => e,
    }
}

fn user_str_array(ptr: u64) -> Result<alloc::vec::Vec<alloc::string::String>, i64> {
    let mut v = alloc::vec::Vec::new();
    if ptr == 0 {
        return Ok(v);
    }
    for i in 0..32u64 {
        let p = ptr.checked_add(i * 8).ok_or(EFAULT)?;
        if !user_range_ok(p, 8) {
            return Err(EFAULT);
        }
        let s = unsafe { (p as *const u64).read_unaligned() };
        if s == 0 {
            return Ok(v);
        }
        v.push(user_cstr(s)?);
    }
    Err(-7) // E2BIG
}

/// execve(path, argv, envp). Thành công thì không bao giờ quay lại.
fn sys_execve(path: u64, argv: u64, envp: u64) -> i64 {
    // closure: mọi String/Vec bị drop khi closure trả về, TRƯỚC khi nhảy vào ring 3
    let r = (|| -> Result<(u64, u64), i64> {
        let p = user_cstr(path)?;
        let elf = crate::fs::lookup(&p).ok_or(-2i64)?; // ENOENT
        let mut av = user_str_array(argv)?;
        let ev = user_str_array(envp)?;
        if av.is_empty() {
            av.push(p.clone());
        }
        crate::kernel::process::exec_replace(elf, &av, &ev).map_err(|e| {
            println!("execve loi: {}", e);
            -8i64 // ENOEXEC
        })
    })();
    match r {
        Ok((entry, sp)) => {
            let closed = with_current_fds(|f| f.close_cloexec());
            drop(closed); // nhả các đầu pipe O_CLOEXEC ngoài lock
            unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, sp) }
        }
        Err(e) => e,
    }
}

fn put_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// ioctl cho console: TCGETS/TCSETS*, TIOCGWINSZ, TIOCGPGRP/TIOCSPGRP.
fn sys_ioctl(fd: u64, req: u64, arg: u64) -> i64 {
    if !with_current_fds(|f| f.is_console(fd)) {
        return if with_current_fds(|f| f.exists(fd)) { ENOTTY } else { EBADF };
    }
    match req {
        0x5401 => {
            // TCGETS: struct termios 36 byte (iflag oflag cflag lflag line cc[19])
            if !user_range_ok(arg, 36) {
                return EFAULT;
            }
            let (canon, echo) = crate::drivers::tty::modes();
            let mut t = [0u8; 36];
            put_u32(&mut t, 0, 0x100); // ICRNL
            put_u32(&mut t, 4, 0x5); // OPOST | ONLCR
            put_u32(&mut t, 8, 0xbf); // CS8 | CREAD | B38400
            let mut l = 0x1 | 0x8000; // ISIG | IEXTEN
            if canon {
                l |= 0x2 | 0x10 | 0x20; // ICANON | ECHOE | ECHOK
            }
            if echo {
                l |= 0x8; // ECHO
            }
            put_u32(&mut t, 12, l);
            let cc = [3u8, 0x1c, 0x7f, 0x15, 4, 0, 1]; // INTR QUIT ERASE KILL EOF TIME MIN
            t[17..17 + cc.len()].copy_from_slice(&cc);
            unsafe { core::ptr::copy_nonoverlapping(t.as_ptr(), arg as *mut u8, 36) };
            0
        }
        0x5402 | 0x5403 | 0x5404 => {
            // TCSETS / TCSETSW / TCSETSF: chỉ quan tâm ICANON và ECHO
            if !user_range_ok(arg, 36) {
                return EFAULT;
            }
            let l = unsafe { ((arg + 12) as *const u32).read_unaligned() };
            crate::drivers::tty::set_modes(l & 0x2 != 0, l & 0x8 != 0);
            0
        }
        0x5413 => {
            // TIOCGWINSZ: 24 hàng x 80 cột
            if !user_range_ok(arg, 8) {
                return EFAULT;
            }
            let ws = [24u8, 0, 80, 0, 0, 0, 0, 0];
            unsafe { core::ptr::copy_nonoverlapping(ws.as_ptr(), arg as *mut u8, 8) };
            0
        }
        0x540f => {
            // TIOCGPGRP
            if !user_range_ok(arg, 4) {
                return EFAULT;
            }
            unsafe { (arg as *mut i32).write_unaligned(current_id() as i32) };
            0
        }
        0x5410 => 0, // TIOCSPGRP
        _ => ENOTTY,
    }
}

fn copy_to_user(dst: u64, src: &[u8]) {
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, src.len()) };
}

fn stat_out(out: u64, mode: u32, size: u64) {
    let mut st = [0u8; 144];
    crate::fs::fill_stat(&mut st, mode, size);
    copy_to_user(out, &st);
}

/// stat/lstat (initrd không có symlink nên giống nhau).
fn sys_stat(path: u64, buf: u64) -> i64 {
    let p = match user_cstr(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if !user_range_ok(buf, 144) {
        return EFAULT;
    }
    match with_current_fds(|f| f.stat_path(&p)) {
        Some((mode, size)) => {
            stat_out(buf, mode, size);
            0
        }
        None => ENOENT,
    }
}

/// newfstatat(dirfd, path, buf, flags): chỉ hỗ trợ AT_FDCWD/đường tuyệt đối; AT_EMPTY_PATH = fstat.
fn sys_newfstatat(dirfd: u64, path: u64, buf: u64, flags: u64) -> i64 {
    const AT_EMPTY_PATH: u64 = 0x1000;
    let p = match user_cstr(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if p.is_empty() {
        return if flags & AT_EMPTY_PATH != 0 { sys_fstat(dirfd, buf) } else { ENOENT };
    }
    sys_stat(path, buf)
}

fn sys_access(path: u64) -> i64 {
    let p = match user_cstr(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if with_current_fds(|f| f.stat_path(&p)).is_some() { 0 } else { ENOENT }
}

fn sys_getcwd(buf: u64, size: u64) -> i64 {
    const ERANGE: i64 = -34;
    let cwd = with_current_fds(|f| alloc::string::String::from(f.cwd()));
    let need = cwd.len() as u64 + 1;
    if size < need {
        return ERANGE;
    }
    if !user_range_ok(buf, need) {
        return EFAULT;
    }
    let mut v = alloc::vec::Vec::from(cwd.as_bytes());
    v.push(0);
    copy_to_user(buf, &v);
    need as i64
}

fn sys_chdir(path: u64) -> i64 {
    match user_cstr(path) {
        Ok(p) => with_current_fds(|f| f.chdir(&p)),
        Err(e) => e,
    }
}

/// linux_dirent64: ino u64, off i64, reclen u16, type u8, name\0, đệm tới bội 8.
fn sys_getdents64(fd: u64, buf: u64, count: u64) -> i64 {
    let count = count.min(65536) as usize;
    if !user_range_ok(buf, count as u64) {
        return EFAULT;
    }
    let (path, pos) = match with_current_fds(|f| f.dir_state(fd)) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let list = match crate::fs::list_dir(&path) {
        Some(l) => l,
        None => return ENOENT,
    };
    let mut out: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    let mut idx = pos;
    while idx < list.len() {
        let name = list[idx].0.as_bytes();
        let is_dir = list[idx].1;
        let reclen = (19 + name.len() + 1 + 7) & !7;
        if out.len() + reclen > count {
            break;
        }
        let st = out.len();
        out.resize(st + reclen, 0);
        out[st..st + 8].copy_from_slice(&(idx as u64 + 2).to_le_bytes());
        out[st + 8..st + 16].copy_from_slice(&(idx as i64 + 1).to_le_bytes());
        out[st + 16..st + 18].copy_from_slice(&(reclen as u16).to_le_bytes());
        out[st + 18] = if is_dir { 4 } else { 8 }; // DT_DIR / DT_REG
        out[st + 19..st + 19 + name.len()].copy_from_slice(name);
        idx += 1;
    }
    if out.is_empty() && idx < list.len() {
        return EINVAL; // buffer quá nhỏ cho một entry
    }
    copy_to_user(buf, &out);
    with_current_fds(|f| f.dir_set_pos(fd, idx));
    out.len() as i64
}

fn sys_uname(buf: u64) -> i64 {
    if !user_range_ok(buf, 390) {
        return EFAULT;
    }
    let mut u = [0u8; 390]; // 6 trường x 65 byte
    let fields = ["HrvOS", "hrvos", "0.6.6", "#1 stage6.6", "x86_64", "(none)"];
    for (i, f) in fields.iter().enumerate() {
        u[i * 65..i * 65 + f.len()].copy_from_slice(f.as_bytes());
    }
    copy_to_user(buf, &u);
    0
}

// PIT mặc định ~18.2065 Hz => 54_925_439 ns mỗi tick. Chưa có RTC nên "giờ thật" = mốc cố định + uptime.
const NS_PER_TICK: u64 = 54_925_439;
const BOOT_EPOCH: u64 = 1_796_083_200; // 2026-12-01 00:00:00 UTC

fn uptime_ns() -> u64 {
    crate::arch::x86_64::idt::TICKS.load(core::sync::atomic::Ordering::Relaxed) * NS_PER_TICK
}

fn sys_clock_gettime(clk: u64, ts: u64) -> i64 {
    if !user_range_ok(ts, 16) {
        return EFAULT;
    }
    // clk 0 = CLOCK_REALTIME (mốc + uptime); các đồng hồ khác coi như uptime
    let ns = uptime_ns();
    let base = if clk == 0 { BOOT_EPOCH } else { 0 };
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&(base + ns / 1_000_000_000).to_le_bytes());
    b[8..].copy_from_slice(&(ns % 1_000_000_000).to_le_bytes());
    copy_to_user(ts, &b);
    0
}

fn sys_gettimeofday(tv: u64) -> i64 {
    if tv == 0 {
        return 0;
    }
    if !user_range_ok(tv, 16) {
        return EFAULT;
    }
    let ns = uptime_ns();
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&(BOOT_EPOCH + ns / 1_000_000_000).to_le_bytes());
    b[8..].copy_from_slice(&((ns % 1_000_000_000) / 1000).to_le_bytes());
    copy_to_user(tv, &b);
    0
}

fn sys_time(t: u64) -> i64 {
    let secs = BOOT_EPOCH + uptime_ns() / 1_000_000_000;
    if t != 0 {
        if !user_range_ok(t, 8) {
            return EFAULT;
        }
        copy_to_user(t, &secs.to_le_bytes());
    }
    secs as i64
}

fn sys_fcntl(fd: u64, cmd: u64, arg: u64) -> i64 {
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
