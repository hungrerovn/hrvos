pub mod context;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod syscall;
pub mod usermode;

pub fn init() {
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
