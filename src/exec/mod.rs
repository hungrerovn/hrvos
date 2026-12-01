use crate::mm::addrspace::AddressSpace;
use ::x86_64::structures::paging::PageTableFlags as F;
use xmas_elf::{header, program::Type, ElfFile};

const USER_END: u64 = 0x0000_8000_0000_0000;
const PIE_BASE: u64 = 0x0000_5555_0000_0000;

pub struct LoadInfo {
    pub entry: u64,
    pub phdr: u64,
    pub phent: u64,
    pub phnum: u64,
    pub brk: u64,
}

pub fn load(asp: &mut AddressSpace, bytes: &[u8]) -> Result<u64, &'static str> {
    load_ex(asp, bytes).map(|i| i.entry)
}

/// Load ELF tĩnh (ET_EXEC hoặc static-pie ET_DYN) vào `asp`.
pub fn load_ex(asp: &mut AddressSpace, bytes: &[u8]) -> Result<LoadInfo, &'static str> {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let elf = ElfFile::new(bytes)?;
    if elf.header.pt2.machine().as_machine() != header::Machine::X86_64 {
        return Err("khong phai x86_64");
    }
    let bias = if elf.header.pt2.type_().as_type() == header::Type::SharedObject {
        PIE_BASE
    } else {
        0
    };
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    let mut phdr_va = None;
    let mut max_end = 0u64;

    for ph in elf.program_iter() {
        if !matches!(ph.get_type(), Ok(Type::Load)) {
            continue;
        }
        let vaddr = ph.virtual_addr().checked_add(bias).ok_or("segment tran so")?;
        let (memsz, filesz, foff) = (ph.mem_size(), ph.file_size(), ph.offset());
        let end = vaddr.checked_add(memsz).ok_or("segment tran so")?;
        if end > USER_END || filesz > memsz {
            return Err("segment sai dia chi");
        }
        let fend = foff.checked_add(filesz).ok_or("segment tran so")?;
        if fend as usize > bytes.len() {
            return Err("segment vuot file");
        }
        max_end = max_end.max(end);
        if phdr_va.is_none() {
            phdr_va = Some(vaddr.wrapping_add(elf.header.pt2.ph_offset()).wrapping_sub(foff));
        }
        let data = &bytes[foff as usize..fend as usize];

        let mut page = vaddr & !0xfff;
        while page < end {
            let frame = asp.frame_for(page, flags);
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
    Ok(LoadInfo {
        brk: max_end,
        entry: elf.header.pt2.entry_point() + bias,
        phdr: phdr_va.ok_or("khong co PT_LOAD")?,
        phent: elf.header.pt2.ph_entry_size() as u64,
        phnum: elf.header.pt2.ph_count() as u64,
    })
}
