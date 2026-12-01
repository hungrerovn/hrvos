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
    
    // --- test paging: map trang ảo 0x4444_4444_0000 -> 1 frame mới ---
    use ::x86_64::structures::paging::{Mapper, Page, PageTableFlags as F};
    use ::x86_64::VirtAddr;

    let mut mapper = unsafe { mm::paging::init(VirtAddr::new(boot_info.physical_memory_offset)) };
    let page = Page::containing_address(VirtAddr::new(0x4444_4444_0000));
    let frame = fa.allocate_frame().expect("het frame");
    let flags = F::PRESENT | F::WRITABLE;
    unsafe {
        mapper.map_to(page, frame, flags, &mut fa).expect("map_to fail").flush();
    }
    let ptr = page.start_address().as_mut_ptr::<u64>();
    unsafe {
        ptr.write_volatile(0xDEAD_BEEF_CAFE_F00D);
        println!("doc lai: {:#x}", ptr.read_volatile());
    }

    arch::x86_64::enable_interrupts();
    arch::x86_64::hlt_loop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    arch::x86_64::hlt_loop()
}
