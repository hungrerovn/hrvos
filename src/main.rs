#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

#[macro_use]
mod lib;
mod arch;
mod drivers;
mod mm;

use alloc::{boxed::Box, string::String, vec::Vec};
use bootloader::{entry_point, BootInfo};
use core::panic::PanicInfo;
use ::x86_64::VirtAddr;

entry_point!(kernel_main);

fn kernel_main(boot_info: &'static BootInfo) -> ! {
    drivers::serial::init();
    println!("Hello HrvOS!");
    arch::x86_64::init();

    let mut fa = unsafe { mm::frame::BumpFrameAllocator::init(&boot_info.memory_map) };
    let mut mapper = unsafe { mm::paging::init(VirtAddr::new(boot_info.physical_memory_offset)) };
    mm::heap::init(&mut mapper, &mut fa).expect("heap init failed");
    println!("Heap OK: {:#x}, {} KiB", mm::heap::HEAP_START, mm::heap::HEAP_SIZE / 1024);

    // test heap
    let b = Box::new(41);
    println!("Box: {}", *b + 1);

    let mut v = Vec::new();
    for i in 0..1000 {
        v.push(i);
    }
    println!("Vec: len={} sum={}", v.len(), v.iter().sum::<i32>());

    let mut s = String::from("Hello");
    s.push_str(" HrvOS heap!");
    println!("String: {}", s);

    arch::x86_64::enable_interrupts();
    arch::x86_64::hlt_loop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}
