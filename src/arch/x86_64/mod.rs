pub mod context;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod syscall;
pub mod usermode;

pub fn init() {
    enable_sse();
    gdt::init();
    idt::init();
    pic::init();
    syscall::init();
}

pub fn enable_interrupts() {
    ::x86_64::instructions::interrupts::enable();
}

pub fn hlt_loop() -> ! {
    loop {
        unsafe { core::arch::asm!("hlt") }
    }
}

fn enable_sse() {
    use ::x86_64::registers::control::{Cr0, Cr0Flags, Cr4, Cr4Flags};
    unsafe {
        Cr0::update(|f| {
            f.remove(Cr0Flags::EMULATE_COPROCESSOR);
            f.insert(Cr0Flags::MONITOR_COPROCESSOR);
        });
        Cr4::update(|f| f.insert(Cr4Flags::OSFXSR | Cr4Flags::OSXMMEXCPT_ENABLE));
    }
}
