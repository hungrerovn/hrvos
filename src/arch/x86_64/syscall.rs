use super::gdt;
use ::x86_64::registers::model_specific::{Efer, EferFlags, LStar, SFMask, Star};
use ::x86_64::registers::rflags::RFlags;
use ::x86_64::VirtAddr;

const STACK_SIZE: usize = 4096 * 5;
static mut SYSCALL_STACK: [u8; STACK_SIZE] = [0; STACK_SIZE];

#[no_mangle]
static mut KERNEL_RSP: usize = 0;
#[no_mangle]
static mut USER_RSP: usize = 0;

core::arch::global_asm!(
    r#"
    .global syscall_entry
syscall_entry:
    mov [rip + USER_RSP], rsp
    mov rsp, [rip + KERNEL_RSP]
    push [rip + USER_RSP]
    push rcx            # user RIP
    push r11            # user RFLAGS
    sub rsp, 8          # căn stack 16 byte
    mov rcx, rdx        # arg3
    mov rdx, rsi        # arg2
    mov rsi, rdi        # arg1
    mov rdi, rax        # số syscall
    call syscall_dispatch
    add rsp, 8
    pop r11
    pop rcx
    pop rsp
    sysretq
"#
);

extern "C" {
    fn syscall_entry();
}

pub fn init() {
    let s = gdt::selectors();
    unsafe {
        KERNEL_RSP = core::ptr::addr_of!(SYSCALL_STACK) as usize + STACK_SIZE;
        Efer::update(|f| *f |= EferFlags::SYSTEM_CALL_EXTENSIONS);
        Star::write(s.ucode, s.udata, s.kcode, s.kdata).expect("STAR sai thu tu GDT");
        LStar::write(VirtAddr::new(syscall_entry as *const () as u64));
        SFMask::write(RFlags::INTERRUPT_FLAG | RFlags::DIRECTION_FLAG);
    }
}
