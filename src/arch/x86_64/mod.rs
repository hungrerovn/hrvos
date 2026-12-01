pub mod gdt;
pub mod idt;

pub fn init() {
    gdt::init();
    idt::init();
}

pub fn hlt_loop() -> ! {
    loop {
        unsafe { core::arch::asm!("hlt") }
    }
}
