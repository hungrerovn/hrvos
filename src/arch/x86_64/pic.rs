use pic8259::ChainedPics;
use spin::Mutex;

pub const PIC_1_OFFSET: u8 = 32;
pub const PIC_2_OFFSET: u8 = PIC_1_OFFSET + 8;

pub static PICS: Mutex<ChainedPics> =
    Mutex::new(unsafe { ChainedPics::new(PIC_1_OFFSET, PIC_2_OFFSET) });

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Irq {
    Timer = PIC_1_OFFSET,
    Keyboard = PIC_1_OFFSET + 1,
    Serial = PIC_1_OFFSET + 4,
}

pub fn init() {
    unsafe {
        let mut pics = PICS.lock();
        pics.initialize();
        // bit 0 = mở: IRQ0 timer, IRQ1 bàn phím, IRQ4 serial
        pics.write_masks(0b1110_1100, 0xFF);
    }
}
