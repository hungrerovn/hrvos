use ::x86_64::structures::paging::{FrameAllocator, FrameDeallocator, PhysFrame, Size4KiB};
use ::x86_64::PhysAddr;
use bootloader::bootinfo::{MemoryMap, MemoryRegionType};
use spin::Mutex;

const FRAME: u64 = 4096;

pub static FRAMES: Mutex<Option<BitmapFrameAllocator>> = Mutex::new(None);

pub struct BitmapFrameAllocator {
    bits: &'static mut [u64], // bit 1 = đã dùng, 0 = trống
    free: usize,
    hint: usize, // frame trống thấp nhất (ước lượng)
}

impl BitmapFrameAllocator {
    /// Gọi 1 lần. phys_offset phải đúng từ bootloader.
    pub unsafe fn init(map: &MemoryMap, phys_offset: u64) -> Self {
        let usable = |r: &&bootloader::bootinfo::MemoryRegion| {
            r.region_type == MemoryRegionType::Usable
        };
        let max_addr = map.iter().filter(usable).map(|r| r.range.end_addr()).max().unwrap();
        let words = ((max_addr / FRAME) as usize + 63) / 64;
        let need = (words as u64 * 8 + FRAME - 1) / FRAME; // số frame chứa bitmap

        let region = map
            .iter()
            .find(|r| {
                r.region_type == MemoryRegionType::Usable
                    && r.range.end_addr() - r.range.start_addr() >= need * FRAME
            })
            .expect("khong co vung nho chua bitmap");
        let storage = region.range.start_addr();

        let bits = core::slice::from_raw_parts_mut((phys_offset + storage) as *mut u64, words);
        bits.fill(!0); // mặc định: tất cả đã dùng

        let mut a = Self { bits, free: 0, hint: 0 };
        for r in map.iter().filter(usable) {
            let mut addr = r.range.start_addr();
            while addr < r.range.end_addr() {
                a.clear((addr / FRAME) as usize);
                addr += FRAME;
            }
        }
        for i in 0..need {
            a.set((storage / FRAME + i) as usize); // giữ lại chỗ chứa bitmap
        }
        a
    }

    fn set(&mut self, i: usize) {
        let (w, b) = (i / 64, i % 64);
        if self.bits[w] & (1 << b) == 0 {
            self.bits[w] |= 1 << b;
            self.free -= 1;
        }
    }

    fn clear(&mut self, i: usize) {
        let (w, b) = (i / 64, i % 64);
        if self.bits[w] & (1 << b) != 0 {
            self.bits[w] &= !(1 << b);
            self.free += 1;
        }
    }

    pub fn free_frames(&self) -> usize {
        self.free
    }
}

unsafe impl FrameAllocator<Size4KiB> for BitmapFrameAllocator {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        if self.free == 0 {
            return None;
        }
        let n = self.bits.len();
        for k in 0..n {
            let w = (self.hint / 64 + k) % n;
            if self.bits[w] != !0 {
                let idx = w * 64 + (!self.bits[w]).trailing_zeros() as usize;
                self.set(idx);
                self.hint = idx;
                return Some(PhysFrame::containing_address(PhysAddr::new(idx as u64 * FRAME)));
            }
        }
        None
    }
}

impl FrameDeallocator<Size4KiB> for BitmapFrameAllocator {
    unsafe fn deallocate_frame(&mut self, frame: PhysFrame) {
        let i = (frame.start_address().as_u64() / FRAME) as usize;
        assert!(self.bits[i / 64] & (1 << (i % 64)) != 0, "double free frame {}", i);
        self.clear(i);
        if i < self.hint {
            self.hint = i;
        }
    }
}
