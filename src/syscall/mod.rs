use crate::kernel::sched::{current_id, with_current_asp, with_current_fds};
use crate::mm::addrspace::user_range_ok;
use crate::println;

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
    match nr {
        0 => sys_read(a1, a2, a3),
        1 => sys_write(a1, a2, a3),
        2 => sys_open(a1, a2),
        3 => with_current_fds(|f| f.close(a1)),
        5 => sys_fstat(a1, a2),
        8 => with_current_fds(|f| f.lseek(a1, a2 as i64, a3)),
        19 => sys_readv(a1, a2, a3),
        72 => 0, // fcntl (F_SETFD cloexec của musl fopen): chưa có exec nên bỏ qua
        257 => sys_open(a2, a3), // openat: bỏ qua dirfd, chỉ hỗ trợ đường dẫn tuyệt đối/tương đối từ gốc initrd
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
        _ => {
            println!("[syscall {} chua ho tro]", nr);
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
    if !with_current_fds(|f| f.is_console(fd)) {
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
    println!("[process exit, code={}]", code);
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
        Ok(p) => with_current_fds(|f| f.open(&p, flags)),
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
        Ok((entry, sp)) => unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, sp) },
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
