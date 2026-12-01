use crate::mm::addrspace::AddressSpace;
use alloc::vec::Vec;
use ::x86_64::structures::paging::PageTableFlags as F;

#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

static HELLO_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/hello.elf"));
pub static HELLO_ELF: &[u8] = &HELLO_ALIGNED.0;

static PRINTF_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/printf.elf"));
pub static PRINTF_ELF: &[u8] = &PRINTF_ALIGNED.0;

const STACK_VA: u64 = 0x0000_7000_0000_0000;
const STACK_PAGES: u64 = 4;

pub fn run_elf(elf: &[u8]) -> ! {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let mut asp = AddressSpace::new();
    let info = match crate::exec::load_ex(&mut asp, elf) {
        Ok(i) => i,
        Err(e) => panic!("load ELF loi: {}", e),
    };
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    let mut top_frame = None;
    for i in 0..STACK_PAGES {
        top_frame = Some(asp.map_page(STACK_VA + i * 4096, flags));
    }
    let top = STACK_VA + STACK_PAGES * 4096;
    let page_base = top - 4096;
    let frame = top_frame.unwrap();
    let phys = |va: u64| (off + frame.start_address().as_u64() + (va - page_base)) as *mut u8;

    // dữ liệu nằm cuối trang stack trên cùng
    let rnd = top - 16; // AT_RANDOM: 16 byte
    let arg0 = top - 64; // "hello\0"
    unsafe {
        for i in 0..16u8 {
            phys(rnd + i as u64).write(0xA5 ^ i);
        }
        for (i, b) in b"hello\0".iter().enumerate() {
            phys(arg0 + i as u64).write(*b);
        }
    }

    // argc, argv[0], NULL, envp NULL, auxv..., AT_NULL
    let mut v: Vec<u64> = alloc::vec![1, arg0, 0, 0];
    for (k, x) in [
        (3, info.phdr),   // AT_PHDR
        (4, info.phent),  // AT_PHENT
        (5, info.phnum),  // AT_PHNUM
        (6, 4096),        // AT_PAGESZ
        (9, info.entry),  // AT_ENTRY
        (25, rnd),        // AT_RANDOM
    ] {
        v.push(k);
        v.push(x);
    }
    v.push(0);
    v.push(0); // AT_NULL
    let sp = (top - 128 - v.len() as u64 * 8) & !15;
    for (i, x) in v.iter().enumerate() {
        unsafe { (phys(sp + i as u64 * 8) as *mut u64).write(*x) };
    }

    unsafe { asp.activate() };
    crate::println!("Chay ELF, entry={:#x}", info.entry);
    unsafe { crate::arch::x86_64::usermode::enter_usermode(info.entry, sp) }
}
