use crate::kernel::sched::{current_id, with_current_asp};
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
    let mut saved = [0u64; FRAME_WORDS];
    unsafe { core::ptr::copy_nonoverlapping(frame, saved.as_mut_ptr(), FRAME_WORDS) };
    let pid = crate::kernel::sched::spawn(move || {
        crate::kernel::sched::attach_address_space(child_asp);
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
        1 => sys_write(a1, a2, a3),
        9 => sys_mmap(a2, a4, a5),
        10 | 28 => 0, // mprotect, madvise: chưa có NX nên bỏ qua
        11 => sys_munmap(a1, a2),
        12 => with_current_asp(|a| a.brk(a1)).unwrap_or(0) as i64,
        14 => sys_sigprocmask(a3, a4),
        16 => ENOTTY,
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
    if fd != 1 && fd != 2 {
        return EBADF;
    }
    let len = len.min(4096);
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
    if fd != 1 && fd != 2 {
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
    ::x86_64::registers::model_specific::FsBase::write(::x86_64::VirtAddr::new(addr));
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
