use crate::mm::addrspace::AddressSpace;
use ::x86_64::structures::paging::PageTableFlags as F;

#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

static HELLO_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/hello.elf"));
pub static HELLO_ELF: &[u8] = &HELLO_ALIGNED.0;

const STACK_VA: u64 = 0x0000_7000_0000_0000;
const STACK_PAGES: u64 = 4;

pub fn run_elf(elf: &[u8]) -> ! {
    let mut asp = AddressSpace::new();
    let entry = match crate::exec::load(&mut asp, elf) {
        Ok(e) => e,
        Err(e) => panic!("load ELF loi: {}", e),
    };
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    for i in 0..STACK_PAGES {
        asp.map_page(STACK_VA + i * 4096, flags);
    }
    let top = STACK_VA + STACK_PAGES * 4096 - 8; // -8: như vừa bị `call`, đúng ABI
    unsafe { asp.activate() };
    crate::println!("Chay ELF, entry={:#x}", entry);
    unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, top) }
}
