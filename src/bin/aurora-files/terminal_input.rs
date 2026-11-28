//! X11 key and mouse events encoded for a foreground PTY application.
#[derive(Clone, Copy, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Modifiers {
    fn xterm(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

pub fn key_bytes(key: u32, m: Modifiers, app_cursor: bool, app_keypad: bool) -> Vec<u8> {
    let modifier = m.xterm();
    let final_key = match key {
        0xff52 | 0xff97 => Some('A'), 0xff54 | 0xff99 => Some('B'),
        0xff53 | 0xff98 => Some('C'), 0xff51 | 0xff96 => Some('D'),
        0xff50 | 0xff95 => Some('H'), 0xff57 | 0xff9c => Some('F'),
        0xffbe..=0xffc1 => Some((b'P' + (key - 0xffbe) as u8) as char),
        _ => None,
    };
    if let Some(k) = final_key {
        return if modifier != 1 { format!("\x1b[1;{modifier}{k}") }
            else if matches!(key, 0xffbe..=0xffc1) || app_cursor { format!("\x1bO{k}") }
            else { format!("\x1b[{k}") }.into_bytes();
    }
    let tilde = match key {
        0xff63 | 0xff9e => Some(2), 0xffff | 0xff9f => Some(3),
        0xff55 | 0xff9a => Some(5), 0xff56 | 0xff9b => Some(6),
        0xffc2..=0xffc9 => Some([15,17,18,19,20,21,23,24][(key-0xffc2) as usize]),
        _ => None,
    };
    if let Some(n) = tilde {
        return if modifier == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{modifier}~") }.into_bytes();
    }
    if app_keypad {
        let application = match key {
            0xffb0..=0xffb9 => Some(b'p' + (key - 0xffb0) as u8),
            0xff8d => Some(b'M'), 0xffaa => Some(b'j'), 0xffab => Some(b'k'),
            0xffac => Some(b'l'), 0xffad => Some(b'm'), 0xffae => Some(b'n'), 0xffaf => Some(b'o'),
            _ => None,
        };
        if let Some(k) = application { return vec![27,b'O',k]; }
    }
    if key == 0xfe20 || (key == 0xff09 && m.shift) { return b"\x1b[Z".to_vec(); }
    let ch = match key {
        0xff0d | 0xff8d => '\r', 0xff08 => '\x7f', 0xff1b => '\x1b', 0xff09 => '\t',
        0xffaa..=0xffaf => (b'*' + (key - 0xffaa) as u8) as char,
        0xffb0..=0xffb9 => (b'0' + (key - 0xffb0) as u8) as char,
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(key).unwrap(),
        0x0100_0100..=0x0110_ffff => match char::from_u32(key - 0x0100_0000) { Some(c) => c, None => return Vec::new() },
        _ => return Vec::new(),
    };
    let mut bytes = Vec::with_capacity(5);
    if m.alt { bytes.push(27); }
    if m.ctrl && ch.is_ascii() {
        let c = ch.to_ascii_uppercase() as u8;
        let control = match c {
            b' ' | b'2' | b'@' => 0, b'A'..=b'_' => c & 31,
            b'3'..=b'7' => c - b'3' + 27, b'8' | b'?' => 127, _ => c,
        };
        if !matches!(c, b'A'..=b'Z') && control == c { bytes.push(ch as u8); }
        else { bytes.push(control); }
    } else {
        bytes.extend_from_slice(ch.encode_utf8(&mut [0;4]).as_bytes());
    }
    bytes
}

pub fn mouse_bytes(code: u8, row: usize, col: usize, pressed: bool, sgr: bool, m: Modifiers) -> Vec<u8> {
    let modifiers = 4 * m.shift as u8 + 8 * m.alt as u8 + 16 * m.ctrl as u8;
    if sgr {
        format!("\x1b[<{};{};{}{}", code + modifiers, col + 1, row + 1, if pressed { 'M' } else { 'm' }).into_bytes()
    } else if col < 223 && row < 223 {
        vec![27,b'[',b'M',32 + modifiers + if pressed { code } else { 3 }, 33 + col as u8, 33 + row as u8]
    } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_keys_modifiers_unicode_and_mouse() {
        let plain = Modifiers::default();
        let ctrl = Modifiers { ctrl: true, ..plain };
        assert_eq!(key_bytes('v' as u32, ctrl, false, false), [22]);
        assert_eq!(key_bytes(0xff52, plain, true, false), b"\x1bOA");
        assert_eq!(key_bytes(0xff51, ctrl, true, false), b"\x1b[1;5D");
        assert_eq!(key_bytes(0xffc9, plain, false, false), b"\x1b[24~");
        assert_eq!(key_bytes(0x0100754c, plain, false, false), "界".as_bytes());
        assert_eq!(key_bytes(0xffb1, plain, false, true), b"\x1bOq");
        assert_eq!(mouse_bytes(64, 0, 4, true, true, plain), b"\x1b[<64;5;1M");
        assert_eq!(mouse_bytes(0, 0, 4, false, false, plain), [27,91,77,35,37,33]);
    }
}
