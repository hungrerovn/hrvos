#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

#[macro_use]
mod lib;
mod arch;
mod drivers;
mod mm;

use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    drivers::serial::init();
    println!("Hello HrvOS!");
    arch::x86_64::init();

    // test 1: breakpoint, phải in "EXCEPTION: BREAKPOINT" rồi chạy tiếp
    ::x86_64::instructions::interrupts::int3();
    println!("Sau int3 van song!");
    arch::x86_64::enable_interrupts();

    // test 2 (bỏ comment để thử double fault):
    // unsafe { *(0xdeadbeef as *mut u8) = 42; }

    arch::x86_64::hlt_loop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}
