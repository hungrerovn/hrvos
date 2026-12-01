use crate::println;

const ENOSYS: i64 = -38;
const EBADF: i64 = -9;
const EFAULT: i64 = -14;
const USER_END: u64 = 0x0000_8000_0000_0000;

#[no_mangle]
pub extern "C" fn syscall_dispatch(nr: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    match nr {
        1 => sys_write(a1, a2, a3),
        60 => sys_exit(a1),
        _ => ENOSYS,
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

fn sys_exit(code: u64) -> i64 {
    println!("[process exit, code={}]", code);
    crate::mm::addrspace::activate_kernel();
    crate::arch::x86_64::enable_interrupts();
    crate::arch::x86_64::hlt_loop()
}
