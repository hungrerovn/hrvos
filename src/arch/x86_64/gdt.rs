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

lazy_static! {
    static ref TSS: TaskStateSegment = {
        let mut tss = TaskStateSegment::new();
        tss.interrupt_stack_table[DOUBLE_FAULT_IST_INDEX as usize] =
            VirtAddr::from_ptr(core::ptr::addr_of!(DF_STACK)) + STACK_SIZE as u64;
        // RSP0: stack kernel CPU dùng khi bị ngắt từ ring 3
        tss.privilege_stack_table[0] =
            VirtAddr::from_ptr(core::ptr::addr_of!(RING0_STACK)) + STACK_SIZE as u64;
        tss
    };
}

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
        let kcode = gdt.add_entry(Descriptor::kernel_code_segment()); // 0x08
        let kdata = gdt.add_entry(Descriptor::kernel_data_segment()); // 0x10
        let udata = gdt.add_entry(Descriptor::user_data_segment());   // 0x18 (|3)
        let ucode = gdt.add_entry(Descriptor::user_code_segment());   // 0x20 (|3)
        let tss = gdt.add_entry(Descriptor::tss_segment(&TSS));       // 0x28
        (gdt, Selectors { kcode, kdata, udata, ucode, tss })
    };
}

pub fn selectors() -> &'static Selectors {
    &GDT.1
}

pub fn init() {
    GDT.0.load();
    unsafe {
        CS::set_reg(GDT.1.kcode);
        SS::set_reg(GDT.1.kdata);
        DS::set_reg(GDT.1.kdata);
        ES::set_reg(GDT.1.kdata);
        load_tss(GDT.1.tss);
    }
}
