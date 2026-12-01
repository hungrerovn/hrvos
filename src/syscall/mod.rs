use crate::println;

const ENOSYS: i64 = -38;
const EBADF: i64 = -9;
const EFAULT: i64 = -14;
const EINVAL: i64 = -22;
const ENOTTY: i64 = -25;
const USER_END: u64 = 0x0000_8000_0000_0000;

#[no_mangle]
pub extern "C" fn syscall_dispatch(nr: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    match nr {
        1 => sys_write(a1, a2, a3),
        14 => 0, // rt_sigprocmask: chưa có signal
        16 => ENOTTY, // ioctl: không phải tty
        20 => sys_writev(a1, a2, a3),
        60 | 231 => sys_exit(a1), // exit, exit_group
        158 => sys_arch_prctl(a1, a2),
        218 => 1, // set_tid_address: trả tid giả
        _ => {
            println!("[syscall {} chua ho tro]", nr);
            ENOSYS
        }
    }
}

fn sys_write(fd: u64, buf: u64, len: u64) -> i64 {
    if fd != 1 && fd != 2 {
        return EBADF;
    }
    let len = len.min(4096);
    match buf.checked_add(len) {
        Some(end) if end <= USER_END => {}
        _ => return EFAULT,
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
    let mut total = 0i64;
    for i in 0..cnt {
        let p = iov + i * 16;
        if p.checked_add(16).map_or(true, |e| e > USER_END) {
            return EFAULT;
        }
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
    crate::mm::addrspace::activate_kernel();
    crate::arch::x86_64::enable_interrupts();
    crate::arch::x86_64::hlt_loop()
}
