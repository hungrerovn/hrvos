#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]
#![feature(custom_test_frameworks)]
#![test_runner(crate::testing::test_runner)]
#![reexport_test_harness_main = "test_main"]

extern crate alloc;

#[macro_use]
mod lib;
mod arch;
mod drivers;
mod mm;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

use alloc::{boxed::Box, vec::Vec};
use bootloader::{entry_point, BootInfo};
use core::panic::PanicInfo;
use ::x86_64::VirtAddr;

pub static BOOT_INFO: spin::Once<&'static BootInfo> = spin::Once::new();

entry_point!(kernel_main);

fn kernel_main(boot_info: &'static BootInfo) -> ! {
    BOOT_INFO.call_once(|| boot_info);
    drivers::serial::init();
    println!("Hello HrvOS!");
    arch::x86_64::init();

    let mut fa = unsafe { mm::frame::BumpFrameAllocator::init(&boot_info.memory_map) };
    let mut mapper = unsafe { mm::paging::init(VirtAddr::new(boot_info.physical_memory_offset)) };
    mm::heap::init(&mut mapper, &mut fa).expect("heap init failed");
    arch::x86_64::enable_interrupts();

    #[cfg(test)]
    {
        test_main();
        arch::x86_64::hlt_loop();
    }

    println!("Heap OK: {:#x}, {} KiB", mm::heap::HEAP_START, mm::heap::HEAP_SIZE / 1024);
    let b = Box::new(41);
    let mut v = Vec::new();
    v.push(*b + 1);
    println!("Box/Vec: {:?}", v);

    arch::x86_64::hlt_loop()
}

#[cfg(not(test))]
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}

#[cfg(test)]
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    testing::test_panic_handler(info)
}
