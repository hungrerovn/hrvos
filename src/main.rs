#![no_std]
#![no_main]

#[macro_use]
mod lib;
mod arch;
mod drivers;

use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    drivers::serial::init();
    println!("Hello HrvOS!");
    arch::x86_64::hlt_loop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}
