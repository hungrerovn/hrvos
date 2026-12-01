use ::x86_64::registers::control::Cr3;
use ::x86_64::structures::paging::{OffsetPageTable, PageTable};
use ::x86_64::VirtAddr;

/// Gọi 1 lần duy nhất. physical_memory_offset phải đúng từ bootloader.
pub unsafe fn init(physical_memory_offset: VirtAddr) -> OffsetPageTable<'static> {
    let (l4_frame, _) = Cr3::read();
    let virt = physical_memory_offset + l4_frame.start_address().as_u64();
    let l4_table: &'static mut PageTable = &mut *virt.as_mut_ptr();
    OffsetPageTable::new(l4_table, physical_memory_offset)
}
