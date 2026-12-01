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
    push rcx
    push r11
    push rdi
    push rsi
    push rdx
    push r8
    push r9
    push r10
    push rbx                # callee-saved: con sau fork phải thấy đúng giá trị của cha
    push rbp
    push r12
    push r13
    push r14
    push r15
    mov r11, rsp            # r11 = con trỏ frame (15 từ, r15 ở thấp nhất)
    push r11                # tham số thứ 7 (stack vẫn căn 16 byte)
    mov r9, r8
    mov r8, r10
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, rax
    call syscall_dispatch7
    add rsp, 8
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rsi
    pop rdi
    pop r11
    pop rcx
    pop rsp
    sysretq

    # return_to_user(frame: *const u64) -> !   (rdi = frame, 15 từ như trên)
    .global return_to_user
return_to_user:
    cli                     # đổi sang stack user khi còn ring 0: không được để ngắt chen vào
    mov rsp, rdi
    xor eax, eax            # fork trả 0 cho con
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rsi
    pop rdi
    pop r11
    pop rcx
    pop rsp
    sysretq
"#
);

extern "C" {
    fn syscall_entry();
    pub fn return_to_user(frame: *const u64) -> !;
}

pub fn init() {
    let s = gdt::selectors();
    unsafe {
        KERNEL_RSP = (core::ptr::addr_of!(SYSCALL_STACK) as usize + STACK_SIZE) & !15;
        Efer::update(|f| *f |= EferFlags::SYSTEM_CALL_EXTENSIONS);
        Star::write(s.ucode, s.udata, s.kcode, s.kdata).expect("STAR sai thu tu GDT");
        LStar::write(VirtAddr::new(syscall_entry as *const () as u64));
        SFMask::write(RFlags::INTERRUPT_FLAG | RFlags::DIRECTION_FLAG);
    }
}

/// Stack kernel dùng khi vào syscall (mỗi task một cái, scheduler đặt lúc chuyển task).
pub fn set_kernel_stack(top: usize) {
    unsafe { KERNEL_RSP = top };
}
