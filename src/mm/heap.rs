use ::x86_64::structures::paging::{
    mapper::MapToError, FrameAllocator, Mapper, Page, PageTableFlags as F, Size4KiB,
};
use ::x86_64::VirtAddr;
use linked_list_allocator::LockedHeap;

pub const HEAP_START: usize = 0x_4444_0000_0000;
pub const HEAP_SIZE: usize = 1024 * 1024; // 1 MiB

#[global_allocator]
static ALLOCATOR: IrqSafeHeap = IrqSafeHeap(LockedHeap::empty());

pub fn init(
    mapper: &mut impl Mapper<Size4KiB>,
    fa: &mut impl FrameAllocator<Size4KiB>,
) -> Result<(), MapToError<Size4KiB>> {
    let mut addr = HEAP_START as u64;
    let end = (HEAP_START + HEAP_SIZE) as u64;
    while addr < end {
        let page = Page::<Size4KiB>::containing_address(VirtAddr::new(addr));
        let frame = fa.allocate_frame().ok_or(MapToError::FrameAllocationFailed)?;
        let flags = F::PRESENT | F::WRITABLE;
        unsafe { mapper.map_to(page, frame, flags, fa)?.flush() };
        addr += 4096;
    }
    unsafe { ALLOCATOR.0.lock().init(HEAP_START as *mut u8, HEAP_SIZE) };
    Ok(())
}

pub struct IrqSafeHeap(LockedHeap);

unsafe impl core::alloc::GlobalAlloc for IrqSafeHeap {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        ::x86_64::instructions::interrupts::without_interrupts(|| self.0.alloc(l))
    }
    unsafe fn dealloc(&self, p: *mut u8, l: core::alloc::Layout) {
        ::x86_64::instructions::interrupts::without_interrupts(|| self.0.dealloc(p, l))
    }
}
