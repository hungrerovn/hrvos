#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]
#![feature(custom_test_frameworks)]
#![test_runner(crate::testing::test_runner)]
#![reexport_test_harness_main = "test_main"]

extern crate alloc;

#[macro_use]
mod util;
mod arch;
mod drivers;
mod kernel;
mod mm;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

#[cfg(not(test))]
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

    *mm::bitmap::FRAMES.lock() = Some(unsafe {
        mm::bitmap::BitmapFrameAllocator::init(&boot_info.memory_map, boot_info.physical_memory_offset)
    });
    {
        let mut mapper =
            unsafe { mm::paging::init(VirtAddr::new(boot_info.physical_memory_offset)) };
        let mut guard = mm::bitmap::FRAMES.lock();
        let fa = guard.as_mut().unwrap();
        mm::heap::init(&mut mapper, fa).expect("heap init failed");
    }
    kernel::sched::init();
    arch::x86_64::enable_interrupts();

    #[cfg(test)]
    {
        test_main();
        arch::x86_64::hlt_loop();
    }

    #[cfg(not(test))]
    kernel_demo();
    arch::x86_64::hlt_loop()
}

#[cfg(not(test))]
fn kernel_demo() {
    let free = mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    println!("Free frames: {} ({} KiB)", free, free * 4);
    let b = Box::new(41);
    let mut v = Vec::new();
    v.push(*b + 1);
    println!("Box/Vec: {:?}", v);
    demo();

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

#[cfg(not(test))]
fn busy(c: char) {
    loop {
        print!("{}", c);
        for _ in 0..5_000_000 {
            core::hint::spin_loop();
        }
    }
}

#[cfg(not(test))]
fn demo() {
    kernel::sched::spawn(|| busy('A'));
    kernel::sched::spawn(|| busy('B'));
    kernel::sched::set_preempt(true);
}
