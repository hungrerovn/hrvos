use crate::mm::addrspace::AddressSpace;
use ::x86_64::structures::paging::PageTableFlags as F;

pub fn run_user(prog: &[u8]) -> ! {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let code_va = 0x0000_5555_0000_0000u64;
    let stack_va = 0x0000_5555_0001_0000u64;
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;

    let mut asp = AddressSpace::new();
    let code = asp.map_page(code_va, flags);
    asp.map_page(stack_va, flags);
    unsafe {
        let dst = (off + code.start_address().as_u64()) as *mut u8;
        core::ptr::copy_nonoverlapping(prog.as_ptr(), dst, prog.len());
        asp.activate();
    }
    crate::println!("Vao ring 3 (page table rieng)...");
    unsafe { crate::arch::x86_64::usermode::enter_usermode(code_va, stack_va + 4096) }
}
