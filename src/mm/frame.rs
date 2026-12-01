use ::x86_64::structures::paging::{FrameAllocator, PhysFrame, Size4KiB};
use ::x86_64::PhysAddr;
use bootloader::bootinfo::{MemoryMap, MemoryRegionType};

pub struct BumpFrameAllocator {
    memory_map: &'static MemoryMap,
    next: usize,
}

impl BumpFrameAllocator {
    /// Gọi 1 lần duy nhất, memory_map phải đúng từ bootloader.
    pub unsafe fn init(memory_map: &'static MemoryMap) -> Self {
        Self { memory_map, next: 0 }
    }

    fn usable_frames(&self) -> impl Iterator<Item = PhysFrame> {
        self.memory_map
            .iter()
            .filter(|r| r.region_type == MemoryRegionType::Usable)
            .map(|r| r.range.start_addr()..r.range.end_addr())
            .flat_map(|r| r.step_by(4096))
            .map(|a| PhysFrame::containing_address(PhysAddr::new(a)))
    }
}

unsafe impl FrameAllocator<Size4KiB> for BumpFrameAllocator {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        let frame = self.usable_frames().nth(self.next);
        self.next += 1;
        frame
    }
}
