use ::x86_64::instructions::segmentation::{Segment, CS, DS, ES, SS};
use ::x86_64::instructions::tables::load_tss;
use ::x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use ::x86_64::structures::tss::TaskStateSegment;
use ::x86_64::VirtAddr;
use lazy_static::lazy_static;

pub const DOUBLE_FAULT_IST_INDEX: u16 = 0;
const STACK_SIZE: usize = 4096 * 5;

static mut DF_STACK: [u8; STACK_SIZE] = [0; STACK_SIZE];
static mut RING0_STACK: [u8; STACK_SIZE] = [0; STACK_SIZE];
static mut TSS: TaskStateSegment = TaskStateSegment::new();

pub struct Selectors {
    pub kcode: SegmentSelector,
    pub kdata: SegmentSelector,
    pub udata: SegmentSelector,
    pub ucode: SegmentSelector,
    tss: SegmentSelector,
}

lazy_static! {
    static ref GDT: (GlobalDescriptorTable, Selectors) = {
        let mut gdt = GlobalDescriptorTable::new();
        let kcode = gdt.add_entry(Descriptor::kernel_code_segment());
        let kdata = gdt.add_entry(Descriptor::kernel_data_segment());
        let udata = gdt.add_entry(Descriptor::user_data_segment());
        let ucode = gdt.add_entry(Descriptor::user_code_segment());
        let tss = gdt.add_entry(Descriptor::tss_segment(unsafe { &*core::ptr::addr_of!(TSS) }));
        (gdt, Selectors { kcode, kdata, udata, ucode, tss })
    };
}

pub fn selectors() -> &'static Selectors {
    &GDT.1
}

/// RSP0: stack kernel mà CPU dùng khi bị ngắt từ ring 3.
pub fn set_kernel_stack(top: u64) {
    unsafe {
        (*core::ptr::addr_of_mut!(TSS)).privilege_stack_table[0] = VirtAddr::new(top);
    }
}

pub fn init() {
    unsafe {
        let t = &mut *core::ptr::addr_of_mut!(TSS);
        t.interrupt_stack_table[DOUBLE_FAULT_IST_INDEX as usize] =
            VirtAddr::from_ptr(core::ptr::addr_of!(DF_STACK)) + STACK_SIZE as u64;
        t.privilege_stack_table[0] =
            VirtAddr::from_ptr(core::ptr::addr_of!(RING0_STACK)) + STACK_SIZE as u64;
    }
    GDT.0.load();
    unsafe {
        CS::set_reg(GDT.1.kcode);
        SS::set_reg(GDT.1.kdata);
        DS::set_reg(GDT.1.kdata);
        ES::set_reg(GDT.1.kdata);
        load_tss(GDT.1.tss);
    }
}
