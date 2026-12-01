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
mod exec;
mod fs;
mod kernel;
mod mm;
mod syscall;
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
    mm::addrspace::init();
    kernel::sched::init();
    arch::x86_64::enable_interrupts();

    #[cfg(test)]
    test_main();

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
    let before = mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    kernel::process::spawn_elf(kernel::process::FORK_ELF);
    kernel::sched::set_preempt(true);
    while kernel::sched::task_count() > 1 {
        kernel::sched::yield_now();
    }
    kernel::sched::set_preempt(false);
    let after = mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    println!("Process da thoat. Free frames: truoc={} sau={}", before, after);
}

#[cfg(not(test))]
#[allow(dead_code)]
fn user_demo() {
    use ::x86_64::structures::paging::{FrameAllocator, Mapper, Page, PageTableFlags as F};
    let off = BOOT_INFO.get().unwrap().physical_memory_offset;
    let mut mapper = unsafe { mm::paging::init(VirtAddr::new(off)) };
    let code_va = 0x0000_5555_0000_0000u64;
    let stack_va = 0x0000_5555_0001_0000u64;
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    let mut g = mm::bitmap::FRAMES.lock();
    let fa = g.as_mut().unwrap();

    let code_frame = fa.allocate_frame().unwrap();
    let stack_frame = fa.allocate_frame().unwrap();
    unsafe {
        mapper.map_to(Page::containing_address(VirtAddr::new(code_va)), code_frame, flags, fa).unwrap().flush();
        mapper.map_to(Page::containing_address(VirtAddr::new(stack_va)), stack_frame, flags, fa).unwrap().flush();
        // code máy: `jmp $` = EB FE
        let dst = (off + code_frame.start_address().as_u64()) as *mut u8;
        core::ptr::copy_nonoverlapping(USER_PROG.as_ptr(), dst, USER_PROG.len());
    }
    drop(g);
    println!("Vao ring 3...");
    unsafe { arch::x86_64::usermode::enter_usermode(code_va, stack_va + 4096) };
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
const USER_PROG: &[u8] = &[
    0xB8, 1, 0, 0, 0,             // mov eax, 1      (write)
    0xBF, 1, 0, 0, 0,             // mov edi, 1      (stdout)
    0x48, 0x8D, 0x35, 18, 0, 0, 0, // lea rsi, [rip+18] -> msg
    0xBA, 19, 0, 0, 0,            // mov edx, 19
    0x0F, 0x05,                   // syscall
    0xB8, 60, 0, 0, 0,            // mov eax, 60     (exit)
    0x31, 0xFF,                   // xor edi, edi
    0x0F, 0x05,                   // syscall
    0xEB, 0xFE,                   // jmp $
    b'H', b'e', b'l', b'l', b'o', b' ', b'f', b'r', b'o', b'm', b' ',
    b'r', b'i', b'n', b'g', b' ', b'3', b'!', b'\n',
];
