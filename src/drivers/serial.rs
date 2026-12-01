use spin::Mutex;
use uart_16550::SerialPort;

static SERIAL1: Mutex<SerialPort> = Mutex::new(unsafe { SerialPort::new(0x3F8) });

pub fn init() {
    SERIAL1.lock().init();
}

pub fn write_fmt(args: core::fmt::Arguments) {
    use core::fmt::Write;
    ::x86_64::instructions::interrupts::without_interrupts(|| {
        SERIAL1.lock().write_fmt(args).unwrap();
    });
}

pub fn read_byte() -> u8 {
    SERIAL1.lock().receive()
}
