use super::bitmap::FRAMES;
use ::x86_64::registers::control::{Cr3, Cr3Flags};
use ::x86_64::structures::paging::{
    FrameAllocator, Mapper, OffsetPageTable, Translate, Page, PageTable, PageTableFlags as F, PhysFrame,
    Size4KiB,
};
use ::x86_64::VirtAddr;

static KERNEL_P4: spin::Once<PhysFrame> = spin::Once::new();

fn phys_off() -> u64 {
    crate::BOOT_INFO.get().unwrap().physical_memory_offset
}

/// Gọi 1 lần lúc boot, TRƯỚC khi có process: nhớ P4 của kernel.
pub fn init() {
    KERNEL_P4.call_once(|| Cr3::read().0);
}

pub fn activate_kernel() {
    unsafe { Cr3::write(*KERNEL_P4.get().unwrap(), Cr3Flags::empty()) };
}

pub struct AddressSpace {
    p4: PhysFrame,
}

impl AddressSpace {
    pub fn new() -> Self {
        let off = phys_off();
        let frame = alloc_zeroed_frame();
        unsafe {
            let new = (off + frame.start_address().as_u64()) as *mut PageTable;
            let kp4 = KERNEL_P4.get().unwrap();
            let old = (off + kp4.start_address().as_u64()) as *const PageTable;
            core::ptr::copy_nonoverlapping(old, new, 1);
            // entry 0 (vung thap, chua kernel): deep-copy P3/P2/P1 de process
            // sua 0x400000 khong lam hong bang cua kernel
            let e = &mut (&mut *new)[0];
            if e.flags().contains(F::PRESENT) {
                let c = clone_table(e.addr().as_u64(), 3);
                e.set_addr(::x86_64::PhysAddr::new(c), e.flags() | F::USER_ACCESSIBLE);
            }
        }
        Self { p4: frame }
    }

    fn mapper(&self) -> OffsetPageTable<'static> {
        let off = phys_off();
        unsafe {
            let t = &mut *((off + self.p4.start_address().as_u64()) as *mut PageTable);
            OffsetPageTable::new(t, VirtAddr::new(off))
        }
    }

    /// Cấp 1 frame (đã xoá về 0) và map vào `va` của không gian này.
    pub fn map_page(&mut self, va: u64, flags: F) -> PhysFrame {
        let mut g = FRAMES.lock();
        let fa = g.as_mut().unwrap();
        let frame = fa.allocate_frame().expect("het frame");
        unsafe {
            let p = (phys_off() + frame.start_address().as_u64()) as *mut u8;
            core::ptr::write_bytes(p, 0, 4096);
            self.mapper()
                .map_to(Page::<Size4KiB>::containing_address(VirtAddr::new(va)), frame, flags, fa)
                .expect("map_to loi")
                .flush();
        }
        frame
    }

    /// Frame của trang chứa `va`; chưa map thì map mới (đã xoá về 0).
    pub fn frame_for(&mut self, va: u64, flags: F) -> PhysFrame {
        let page = va & !0xfff;
        if let Some(pa) = self.mapper().translate_addr(VirtAddr::new(page)) {
            return PhysFrame::containing_address(pa);
        }
        self.map_page(page, flags)
    }

    pub unsafe fn activate(&self) {
        Cr3::write(self.p4, Cr3Flags::empty());
    }
}

fn alloc_zeroed_frame() -> PhysFrame {
    let f = FRAMES.lock().as_mut().unwrap().allocate_frame().expect("het frame");
    unsafe {
        core::ptr::write_bytes((phys_off() + f.start_address().as_u64()) as *mut u8, 0, 4096);
    }
    f
}

/// Copy bang `level` (3=P3, 2=P2, 1=P1) cung cac bang con (de quy).
/// Huge page (2MiB/1GiB) giu nguyen entry; frame du lieu van dung chung.
fn clone_table(src_phys: u64, level: u8) -> u64 {
    let off = phys_off();
    let dst = alloc_zeroed_frame();
    unsafe {
        let src = (off + src_phys) as *const PageTable;
        let d = (off + dst.start_address().as_u64()) as *mut PageTable;
        core::ptr::copy_nonoverlapping(src, d, 1);
        if level > 1 {
            for e in (&mut *d).iter_mut() {
                if e.flags().contains(F::PRESENT) && !e.flags().contains(F::HUGE_PAGE) {
                    let c = clone_table(e.addr().as_u64(), level - 1);
                    e.set_addr(::x86_64::PhysAddr::new(c), e.flags() | F::USER_ACCESSIBLE);
                }
            }
        }
    }
    dst.start_address().as_u64()
}
