use super::{gdt, pic};
use core::sync::atomic::{AtomicU64, Ordering};

pub static TICKS: AtomicU64 = AtomicU64::new(0);
use ::x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame};
use lazy_static::lazy_static;

lazy_static! {
    static ref IDT: InterruptDescriptorTable = {
        let mut idt = InterruptDescriptorTable::new();
        idt.breakpoint.set_handler_fn(breakpoint_handler);
        idt.page_fault.set_handler_fn(page_fault_handler);
        idt.invalid_opcode.set_handler_fn(invalid_opcode_handler);
        idt.general_protection_fault.set_handler_fn(gp_handler);
        unsafe {
            idt.double_fault
                .set_handler_fn(double_fault_handler)
                .set_stack_index(gdt::DOUBLE_FAULT_IST_INDEX);
        }
        idt[pic::Irq::Timer as u8 as usize].set_handler_fn(timer_handler);
        idt[pic::Irq::Keyboard as u8 as usize].set_handler_fn(keyboard_handler);
        idt[pic::Irq::Serial as u8 as usize].set_handler_fn(serial_handler);
        idt
    };
}

pub fn init() {
    IDT.load();
}

extern "x86-interrupt" fn breakpoint_handler(frame: InterruptStackFrame) {
    println!("EXCEPTION: BREAKPOINT\n{:#?}", frame);
}

extern "x86-interrupt" fn double_fault_handler(frame: InterruptStackFrame, _code: u64) -> ! {
    panic!("EXCEPTION: DOUBLE FAULT\n{:#?}", frame);
}

extern "x86-interrupt" fn timer_handler(frame: InterruptStackFrame) {
    if frame.code_segment & 3 == 3 && TICKS.load(Ordering::Relaxed) % 18 == 0 {
        crate::println!("[timer ngat tu RING 3, cs={:#x}]", frame.code_segment);
    }
    TICKS.fetch_add(1, Ordering::Relaxed);
    unsafe {
        pic::PICS.lock().notify_end_of_interrupt(pic::Irq::Timer as u8);
    }
    crate::kernel::sched::tick();
}

extern "x86-interrupt" fn keyboard_handler(_frame: InterruptStackFrame) {
    let mut port = ::x86_64::instructions::port::Port::<u8>::new(0x60);
    let scancode = unsafe { port.read() };
    println!("[kbd scancode {:#x}]", scancode);
    unsafe {
        pic::PICS.lock().notify_end_of_interrupt(pic::Irq::Keyboard as u8);
    }
}

extern "x86-interrupt" fn serial_handler(_frame: InterruptStackFrame) {
    let b = crate::drivers::serial::read_byte();
    match b {
        b'\r' => println!(),
        0x7f => crate::print!("\x08 \x08"),
        _ => crate::print!("{}", b as char),
    }
    unsafe {
        pic::PICS.lock().notify_end_of_interrupt(pic::Irq::Serial as u8);
    }
}

extern "x86-interrupt" fn page_fault_handler(
    frame: InterruptStackFrame,
    code: ::x86_64::structures::idt::PageFaultErrorCode,
) {
    let addr = ::x86_64::registers::control::Cr2::read();
    println!("EXCEPTION: PAGE FAULT");
    println!("  address: {:?}", addr);
    println!("  error:   {:?}", code);
    println!("  fs_base: {:?}", ::x86_64::registers::model_specific::FsBase::read());
    {
        let sp = frame.stack_pointer.as_u64();
        if crate::mm::addrspace::user_range_ok(sp, 16) {
            let w = unsafe { core::slice::from_raw_parts(sp as *const u64, 2) };
            println!("  ret_addr: {:#x} next: {:#x}", w[0], w[1]);
        }
    }
    println!("{:#?}", frame);
    super::hlt_loop();
}

extern "x86-interrupt" fn invalid_opcode_handler(frame: InterruptStackFrame) {
    crate::println!("EXCEPTION: INVALID OPCODE (#UD)\n{:#?}", frame);
    super::hlt_loop();
}

extern "x86-interrupt" fn gp_handler(frame: InterruptStackFrame, code: u64) {
    crate::println!("EXCEPTION: GENERAL PROTECTION (#GP) code={:#x}\n{:#?}", code, frame);
    super::hlt_loop();
}
