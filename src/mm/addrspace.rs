use super::bitmap::{BitmapFrameAllocator, FRAMES};
use alloc::vec::Vec;
use ::x86_64::instructions::interrupts;
use ::x86_64::registers::control::{Cr3, Cr3Flags};
use ::x86_64::structures::paging::mapper::TranslateResult;
use ::x86_64::structures::paging::{
    FrameAllocator, FrameDeallocator, Mapper, OffsetPageTable, Page, PageTable,
    PageTableFlags as F, PhysFrame, Size4KiB, Translate,
};
use ::x86_64::{PhysAddr, VirtAddr};

const USER_END: u64 = 0x0000_8000_0000_0000;
const MMAP_BASE: u64 = 0x0000_6000_0000_0000;
const MMAP_MAX: u64 = 32 << 20;
const BRK_MAX: u64 = 64 << 20;
static KERNEL_P4: spin::Once<PhysFrame> = spin::Once::new();

fn phys_off() -> u64 {
    crate::BOOT_INFO.get().unwrap().physical_memory_offset
}

/// Tắt ngắt khi giữ lock FRAMES: nếu task bị cắt giữa chừng, task khác xin frame sẽ treo cứng.
fn with_frames<R>(f: impl FnOnce(&mut BitmapFrameAllocator) -> R) -> R {
    interrupts::without_interrupts(|| {
        let mut g = FRAMES.lock();
        f(g.as_mut().unwrap())
    })
}

pub fn init() {
    KERNEL_P4.call_once(|| Cr3::read().0);
}

pub fn activate_kernel() {
    unsafe { Cr3::write(*KERNEL_P4.get().unwrap(), Cr3Flags::empty()) };
}

pub fn activate_p4(p4: PhysFrame) {
    unsafe { Cr3::write(p4, Cr3Flags::empty()) };
}

/// Allocator bọc ngoài: ghi lại mọi frame (kể cả bảng trung gian do map_to xin).
struct Tracking<'a> {
    fa: &'a mut BitmapFrameAllocator,
    log: &'a mut Vec<PhysFrame>,
}

unsafe impl FrameAllocator<Size4KiB> for Tracking<'_> {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        let f = self.fa.allocate_frame()?;
        self.log.push(f);
        Some(f)
    }
}

fn alloc_zeroed(owned: &mut Vec<PhysFrame>) -> PhysFrame {
    let f = with_frames(|fa| fa.allocate_frame().expect("het frame"));
    owned.push(f);
    unsafe { core::ptr::write_bytes((phys_off() + f.start_address().as_u64()) as *mut u8, 0, 4096) };
    f
}

/// Copy bảng `level` (3=P3, 2=P2, 1=P1) cùng các bảng con. Huge page giữ nguyên entry.
fn clone_table(src_phys: u64, level: u8, owned: &mut Vec<PhysFrame>) -> u64 {
    let off = phys_off();
    let dst = alloc_zeroed(owned);
    unsafe {
        let src = (off + src_phys) as *const PageTable;
        let d = (off + dst.start_address().as_u64()) as *mut PageTable;
        core::ptr::copy_nonoverlapping(src, d, 1);
        if level > 1 {
            for e in (&mut *d).iter_mut() {
                if e.flags().contains(F::PRESENT) && !e.flags().contains(F::HUGE_PAGE) {
                    let c = clone_table(e.addr().as_u64(), level - 1, owned);
                    e.set_addr(PhysAddr::new(c), e.flags() | F::USER_ACCESSIBLE);
                }
            }
        }
    }
    dst.start_address().as_u64()
}

pub struct AddressSpace {
    p4: PhysFrame,
    owned: Vec<PhysFrame>, // mọi frame của không gian này, Drop sẽ trả hết
    brk_start: u64,
    brk: u64,
    brk_mapped: u64,
    mmap_next: u64,
    pages: Vec<(u64, PhysFrame, F)>, // mọi trang user đã map
}

impl AddressSpace {
    pub fn new() -> Self {
        let off = phys_off();
        let mut owned = Vec::new();
        let frame = alloc_zeroed(&mut owned);
        unsafe {
            let new = (off + frame.start_address().as_u64()) as *mut PageTable;
            let kp4 = KERNEL_P4.get().unwrap();
            let old = (off + kp4.start_address().as_u64()) as *const PageTable;
            core::ptr::copy_nonoverlapping(old, new, 1);
            let e = &mut (&mut *new)[0];
            if e.flags().contains(F::PRESENT) {
                let c = clone_table(e.addr().as_u64(), 3, &mut owned);
                e.set_addr(PhysAddr::new(c), e.flags() | F::USER_ACCESSIBLE);
            }
        }
        Self { p4: frame, owned, brk_start: 0, brk: 0, brk_mapped: 0, mmap_next: MMAP_BASE, pages: Vec::new() }
    }

    pub fn p4(&self) -> PhysFrame {
        self.p4
    }

    fn mapper(&self) -> OffsetPageTable<'static> {
        let off = phys_off();
        unsafe {
            let t = &mut *((off + self.p4.start_address().as_u64()) as *mut PageTable);
            OffsetPageTable::new(t, VirtAddr::new(off))
        }
    }

    /// Cấp 1 frame (xoá về 0) và map vào `va`.
    pub fn map_page(&mut self, va: u64, flags: F) -> PhysFrame {
        let f = self.map_page_raw(va, flags);
        self.pages.push((va & !0xfff, f, flags));
        f
    }

    /// Nhân đôi không gian địa chỉ: copy thật từng trang user.
    #[allow(dead_code)]
    pub fn fork(&self) -> AddressSpace {
        let off = phys_off();
        let mut child = AddressSpace::new();
        child.brk_start = self.brk_start;
        child.brk = self.brk;
        child.brk_mapped = self.brk_mapped;
        child.mmap_next = self.mmap_next;
        for &(va, src, flags) in self.pages.iter() {
            let dst = child.map_page(va, flags);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    (off + src.start_address().as_u64()) as *const u8,
                    (off + dst.start_address().as_u64()) as *mut u8,
                    4096,
                );
            }
        }
        child
    }

    fn map_page_raw(&mut self, va: u64, flags: F) -> PhysFrame {
        let off = phys_off();
        let mut m = self.mapper();
        let owned = &mut self.owned;
        with_frames(|fa| {
            let frame = fa.allocate_frame().expect("het frame");
            owned.push(frame);
            unsafe {
                core::ptr::write_bytes((off + frame.start_address().as_u64()) as *mut u8, 0, 4096)
            };
            let mut tr = Tracking { fa, log: owned };
            unsafe {
                m.map_to(
                    Page::<Size4KiB>::containing_address(VirtAddr::new(va)),
                    frame,
                    flags,
                    &mut tr,
                )
                .expect("map_to loi")
                .flush();
            }
            frame
        })
    }

    /// Frame của trang chứa `va`; chưa map thì map mới.
    pub fn frame_for(&mut self, va: u64, flags: F) -> PhysFrame {
        let page = va & !0xfff;
        if let Some(pa) = self.mapper().translate_addr(VirtAddr::new(page)) {
            return PhysFrame::containing_address(pa);
        }
        self.map_page(page, flags)
    }

    pub fn set_brk(&mut self, start: u64) {
        let s = (start + 0xfff) & !0xfff;
        self.brk_start = s;
        self.brk = s;
        self.brk_mapped = s;
    }

    /// Như syscall brk của Linux: lỗi thì trả brk hiện tại.
    pub fn brk(&mut self, req: u64) -> u64 {
        if req < self.brk_start || req > self.brk_start + BRK_MAX {
            return self.brk;
        }
        let want = (req + 0xfff) & !0xfff;
        let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
        while self.brk_mapped < want {
            let p = self.brk_mapped;
            self.map_page(p, flags);
            self.brk_mapped += 4096;
        }
        self.brk = req;
        req
    }

    pub fn mmap_anon(&mut self, len: u64) -> Option<u64> {
        let len = len.checked_add(0xfff)? & !0xfff;
        if len == 0 || len > MMAP_MAX {
            return None;
        }
        let base = self.mmap_next;
        self.mmap_next = base + len;
        let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
        for i in 0..len / 4096 {
            self.map_page(base + i * 4096, flags);
        }
        Some(base)
    }

    /// Chỉ gỡ được trong vùng mmap của chính process này.
    pub fn munmap(&mut self, addr: u64, len: u64) {
        let mut m = self.mapper();
        let end = addr.saturating_add((len + 0xfff) & !0xfff).min(self.mmap_next);
        let mut va = addr.max(MMAP_BASE);
        while va < end {
            if let Ok((frame, flush)) = m.unmap(Page::<Size4KiB>::containing_address(VirtAddr::new(va))) {
                flush.flush();
                self.pages.retain(|p| p.0 != va);
                if let Some(i) = self.owned.iter().position(|f| *f == frame) {
                    self.owned.swap_remove(i);
                }
                with_frames(|fa| unsafe { fa.deallocate_frame(frame) });
            }
            va += 4096;
        }
    }

    pub unsafe fn activate(&self) {
        Cr3::write(self.p4, Cr3Flags::empty());
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        if Cr3::read().0 == self.p4 {
            activate_kernel();
        }
        let owned = core::mem::take(&mut self.owned);
        with_frames(|fa| {
            for f in owned {
                unsafe { fa.deallocate_frame(f) };
            }
        });
    }
}

/// Toàn bộ [start, start+len) nằm ở nửa user, đã map và có cờ USER_ACCESSIBLE
/// trong không gian địa chỉ ĐANG ACTIVE?
pub fn user_range_ok(start: u64, len: u64) -> bool {
    if len == 0 {
        return true;
    }
    let end = match start.checked_add(len) {
        Some(e) if e <= USER_END => e,
        _ => return false,
    };
    let off = phys_off();
    let p4 = Cr3::read().0;
    let m = unsafe {
        let t = &mut *((off + p4.start_address().as_u64()) as *mut PageTable);
        OffsetPageTable::new(t, VirtAddr::new(off))
    };
    let mut page = start & !0xfff;
    while page < end {
        match m.translate(VirtAddr::new(page)) {
            TranslateResult::Mapped { flags, .. } if flags.contains(F::USER_ACCESSIBLE) => {}
            _ => return false,
        }
        page += 4096;
    }
    true
}
