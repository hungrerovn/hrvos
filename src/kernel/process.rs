use crate::kernel::sched;
use crate::mm::addrspace::AddressSpace;
use alloc::vec::Vec;
use ::x86_64::structures::paging::PageTableFlags as F;

#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

static HELLO_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/hello.elf"));
pub static HELLO_ELF: &[u8] = &HELLO_ALIGNED.0;

static PRINTF_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/printf.elf"));
pub static PRINTF_ELF: &[u8] = &PRINTF_ALIGNED.0;

static MEM_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/mem.elf"));
pub static MEM_ELF: &[u8] = &MEM_ALIGNED.0;

static FORK_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/fork.elf"));
pub static FORK_ELF: &[u8] = &FORK_ALIGNED.0;

static CAT_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/cat.elf"));
pub static CAT_ELF: &[u8] = &CAT_ALIGNED.0;

const STACK_VA: u64 = 0x0000_7000_0000_0000;
const STACK_PAGES: u64 = 4;

/// Tạo process mới (1 task kernel riêng, sẽ nhảy vào ring 3).
pub fn spawn_elf(elf: &'static [u8]) -> u64 {
    sched::spawn(move || run_elf(elf))
}

fn run_elf(elf: &'static [u8]) -> ! {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let mut asp = AddressSpace::new();
    let info = match crate::exec::load_ex(&mut asp, elf) {
        Ok(i) => i,
        Err(e) => {
            crate::println!("load ELF loi: {}", e);
            drop(asp);
            sched::exit()
        }
    };
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    asp.set_brk(info.brk);
    let mut top_frame = None;
    for i in 0..STACK_PAGES {
        top_frame = Some(asp.map_page(STACK_VA + i * 4096, flags));
    }

    // dựng stack argc/argv/envp/auxv; mọi biến cục bộ phải hết sống trước enter_usermode
    let sp = {
        let top = STACK_VA + STACK_PAGES * 4096;
        let page_base = top - 4096;
        let frame = top_frame.unwrap();
        let phys = |va: u64| (off + frame.start_address().as_u64() + (va - page_base)) as *mut u8;
        let rnd = top - 16;
        let arg0 = top - 64;
        unsafe {
            for i in 0..16u8 {
                phys(rnd + i as u64).write(0xA5 ^ i);
            }
            for (i, b) in b"hello\0".iter().enumerate() {
                phys(arg0 + i as u64).write(*b);
            }
        }
        let mut v: Vec<u64> = alloc::vec![1, arg0, 0, 0];
        for (k, x) in [
            (3, info.phdr),
            (4, info.phent),
            (5, info.phnum),
            (6, 4096),
            (9, info.entry),
            (25, rnd),
        ] {
            v.push(k);
            v.push(x);
        }
        v.push(0);
        v.push(0);
        let sp = (top - 128 - v.len() as u64 * 8) & !15;
        for (i, x) in v.iter().enumerate() {
            unsafe { (phys(sp + i as u64 * 8) as *mut u64).write(*x) };
        }
        sp
    };

    sched::attach_address_space(asp); // từ đây task sở hữu asp, thoát là bị dọn
    crate::println!("Chay ELF, entry={:#x}", info.entry);
    unsafe { crate::arch::x86_64::usermode::enter_usermode(info.entry, sp) }
}
