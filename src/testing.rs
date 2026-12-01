use crate::{print, println};
use core::panic::PanicInfo;

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum QemuExitCode {
    Success = 0x10,
    Failed = 0x11,
}

pub fn exit_qemu(code: QemuExitCode) {
    let mut port = ::x86_64::instructions::port::Port::<u32>::new(0xf4);
    unsafe { port.write(code as u32) };
}

pub trait Testable {
    fn run(&self);
}

impl<T: Fn()> Testable for T {
    fn run(&self) {
        print!("{} ... ", core::any::type_name::<T>());
        self();
        println!("[ok]");
    }
}

pub fn test_runner(tests: &[&dyn Testable]) {
    println!("\n=== Running {} tests ===", tests.len());
    for t in tests {
        t.run();
    }
    println!("=== ALL PASSED ===");
    exit_qemu(QemuExitCode::Success);
}

pub fn test_panic_handler(info: &PanicInfo) -> ! {
    println!("[FAILED]\n{}", info);
    exit_qemu(QemuExitCode::Failed);
    crate::arch::x86_64::hlt_loop()
}
