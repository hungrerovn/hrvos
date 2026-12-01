use crate::mm::addrspace::AddressSpace;
use ::x86_64::structures::paging::PageTableFlags as F;
use xmas_elf::{header, program::Type, ElfFile};

const USER_END: u64 = 0x0000_8000_0000_0000;

/// Load ELF tĩnh vào `asp`, trả về entry point.
pub fn load(asp: &mut AddressSpace, bytes: &[u8]) -> Result<u64, &'static str> {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let elf = ElfFile::new(bytes)?;
    if elf.header.pt2.machine().as_machine() != header::Machine::X86_64 {
        return Err("khong phai x86_64");
    }
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;

    for ph in elf.program_iter() {
        if !matches!(ph.get_type(), Ok(Type::Load)) {
            continue;
        }
        let (vaddr, memsz, filesz, foff) =
            (ph.virtual_addr(), ph.mem_size(), ph.file_size(), ph.offset());
        let end = vaddr.checked_add(memsz).ok_or("segment tran so")?;
        if end > USER_END || filesz > memsz {
            return Err("segment sai dia chi");
        }
        let fend = foff.checked_add(filesz).ok_or("segment tran so")?;
        if fend as usize > bytes.len() {
            return Err("segment vuot file");
        }
        let data = &bytes[foff as usize..fend as usize];

        let mut page = vaddr & !0xfff;
        while page < end {
            let frame = asp.frame_for(page, flags);
            // phần file nằm trong trang này; phần còn lại (bss) đã là 0
            let lo = vaddr.max(page);
            let hi = (vaddr + filesz).min(page + 4096);
            if lo < hi {
                unsafe {
                    let dst = (off + frame.start_address().as_u64() + (lo - page)) as *mut u8;
                    let src = data.as_ptr().add((lo - vaddr) as usize);
                    core::ptr::copy_nonoverlapping(src, dst, (hi - lo) as usize);
                }
            }
            page += 4096;
        }
    }
    Ok(elf.header.pt2.entry_point())
}
