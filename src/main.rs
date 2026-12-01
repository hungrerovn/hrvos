#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

#[macro_use]
mod lib;
mod arch;
mod drivers;
mod mm;

use bootloader::{entry_point, BootInfo};
use core::panic::PanicInfo;
use ::x86_64::structures::paging::FrameAllocator;

entry_point!(kernel_main);

fn kernel_main(boot_info: &'static BootInfo) -> ! {
    drivers::serial::init();
    println!("Hello HrvOS!");
    arch::x86_64::init();

    println!("Physical memory offset: {:#x}", boot_info.physical_memory_offset);
    let mut usable: u64 = 0;
    for r in boot_info.memory_map.iter() {
        println!(
            "  {:#012x} - {:#012x}  {:?}",
            r.range.start_addr(),
            r.range.end_addr(),
            r.region_type
        );
        if r.region_type == bootloader::bootinfo::MemoryRegionType::Usable {
            usable += r.range.end_addr() - r.range.start_addr();
        }
    }
    println!("Usable RAM: {} KiB", usable / 1024);

    let mut fa = unsafe { mm::frame::BumpFrameAllocator::init(&boot_info.memory_map) };
    for i in 0..3 {
        println!("frame {}: {:?}", i, fa.allocate_frame());
    }

    arch::x86_64::enable_interrupts();
    arch::x86_64::hlt_loop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}
