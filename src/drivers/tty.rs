//! TTY tối giản trên cổng serial: line discipline (canonical + echo) và hàng đợi đọc cho stdin.
//!
//! `push_byte` được gọi từ IRQ serial (và từ test), nên KHÔNG cấp phát heap ở đây:
//! ngắt có thể chen vào đúng lúc task khác đang giữ lock heap. Mọi truy cập TTY đều tắt ngắt
//! để handler không bao giờ xin lock đang bị chính task bị cắt giữ.

use alloc::vec::Vec;
use spin::Mutex;
use ::x86_64::instructions::interrupts;

const READY_CAP: usize = 4096;
const LINE_CAP: usize = 256;

struct Tty {
    ready: [u8; READY_CAP], // hàng đợi byte đã sẵn sàng cho read()
    head: usize,
    len: usize,
    line: [u8; LINE_CAP], // dòng đang gõ (chế độ canonical)
    line_len: usize,
    eof: bool, // Ctrl-D trên dòng rỗng: read() kế tiếp trả 0 một lần
    canon: bool,
    echo: bool,
}

static TTY: Mutex<Tty> = Mutex::new(Tty {
    ready: [0; READY_CAP],
    head: 0,
    len: 0,
    line: [0; LINE_CAP],
    line_len: 0,
    eof: false,
    canon: true,
    echo: true,
});

impl Tty {
    fn put_ready(&mut self, b: u8) -> bool {
        if self.len == READY_CAP {
            return false;
        }
        let i = (self.head + self.len) % READY_CAP;
        self.ready[i] = b;
        self.len += 1;
        true
    }

    fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        let b = self.ready[self.head];
        self.head = (self.head + 1) % READY_CAP;
        self.len -= 1;
        Some(b)
    }

    fn flush_line(&mut self) {
        for i in 0..self.line_len {
            let b = self.line[i];
            self.put_ready(b);
        }
        self.line_len = 0;
    }
}

fn echo(bytes: &[u8]) {
    for &b in bytes {
        crate::print!("{}", b as char);
    }
}

/// Một byte từ thiết bị đầu vào (IRQ serial). ICRNL: '\r' thành '\n'.
pub fn push_byte(b: u8) {
    interrupts::without_interrupts(|| {
        let mut t = TTY.lock();
        let b = if b == b'\r' { b'\n' } else { b };
        if !t.canon {
            t.put_ready(b);
            if t.echo {
                echo(&[b]);
            }
            return;
        }
        match b {
            0x7f | 0x08 => {
                if t.line_len > 0 {
                    t.line_len -= 1;
                    if t.echo {
                        echo(b"\x08 \x08");
                    }
                }
            }
            0x15 => {
                // Ctrl-U: xoá cả dòng
                while t.line_len > 0 {
                    t.line_len -= 1;
                    if t.echo {
                        echo(b"\x08 \x08");
                    }
                }
            }
            0x03 => {
                // Ctrl-C: chưa có signal, chỉ bỏ dòng đang gõ
                t.line_len = 0;
                if t.echo {
                    echo(b"^C\n");
                }
            }
            0x04 => {
                if t.line_len == 0 {
                    t.eof = true;
                } else {
                    t.flush_line(); // Ctrl-D giữa dòng: đẩy phần đã gõ, không có '\n'
                }
            }
            b'\n' => {
                let n = t.line_len;
                t.line[n] = b'\n'; // luôn còn chỗ vì ký tự thường chỉ nhận tới LINE_CAP-1
                t.line_len = n + 1;
                t.flush_line();
                if t.echo {
                    echo(b"\n");
                }
            }
            _ => {
                if t.line_len < LINE_CAP - 1 {
                    let n = t.line_len;
                    t.line[n] = b;
                    t.line_len = n + 1;
                    if t.echo {
                        echo(&[b]);
                    }
                }
            }
        }
    });
}

/// Số byte đang sẵn sàng để read().
pub fn available() -> usize {
    interrupts::without_interrupts(|| TTY.lock().len)
}

pub fn set_modes(canon: bool, echo: bool) {
    interrupts::without_interrupts(|| {
        let mut t = TTY.lock();
        t.canon = canon;
        t.echo = echo;
    });
}

pub fn modes() -> (bool, bool) {
    interrupts::without_interrupts(|| {
        let t = TTY.lock();
        (t.canon, t.echo)
    })
}

/// Đọc chặn. Canonical: trả tối đa một dòng (tới '\n'). Raw: trả những gì đang có (>= 1 byte).
/// Rỗng nghĩa là EOF (Ctrl-D). Syscall chạy với ngắt tắt nên khi chờ phải bật ngắt lại,
/// nếu không IRQ serial không bao giờ tới.
pub fn read(max: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(max.min(4096));
    let was_enabled = interrupts::are_enabled();
    loop {
        let done = interrupts::without_interrupts(|| {
            let mut t = TTY.lock();
            if t.len == 0 {
                if t.eof {
                    t.eof = false;
                    return true;
                }
                return false;
            }
            let canon = t.canon;
            while out.len() < max {
                match t.pop() {
                    Some(b) => {
                        out.push(b);
                        if canon && b == b'\n' {
                            break;
                        }
                    }
                    None => break,
                }
            }
            true
        });
        if done {
            return out;
        }
        crate::kernel::sched::yield_now(); // nhường cho task khác (vd. process con)
        interrupts::enable_and_hlt(); // ngủ tới ngắt kế tiếp (timer hoặc serial)
        if !was_enabled {
            interrupts::disable();
        }
    }
}
