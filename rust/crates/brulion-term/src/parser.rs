//! The escape sequence parser: a byte stream from the program into actions — the state machine of
//! Paul Williams' DEC-compatible parser (vt100.net/emu/dec_ansi_parser: ground, escape, escape
//! intermediate, CSI entry / param / intermediate / ignore, DCS entry / param / intermediate /
//! passthrough / ignore, OSC string, SOS/PM/APC string), for a UTF-8 terminal:
//!
//! * UTF-8 is decoded in the ground state only, robust to sequences split across feed() calls; an
//!   invalid byte, an overlong form, a surrogate, a code point beyond U+10FFFF or a sequence cut
//!   short by another byte gives U+FFFD (one per maximal invalid subpart, as the Unicode Standard
//!   recommends). 8-bit C1 controls are not recognised (in UTF-8 they are part of characters).
//! * CSI parameters: up to 32, each saturating at 65535; ':' separates sub-parameters (SGR's
//!   38:2::r:g:b). More parameters are dropped, the sequence still dispatched.
//! * OSC strings end with BEL or ST (ESC \) and are cut at 4096 bytes; DCS strings and SOS / PM /
//!   APC strings are consumed and ignored.
//! * CAN and SUB cancel a sequence; ESC starts a new one anywhere; C0 controls inside a CSI are
//!   executed as they come.

const REPLACEMENT: char = '\u{FFFD}';
const MAX_PARAM_VALUE: i32 = 65535;

/// A CSI's parameters as received: every number in order, -1 where one was left out, and whether
/// it followed a ':' (a sub-parameter of the one before it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsiParams {
    pub values: [i32; CsiParams::MAX],
    pub sub: [bool; CsiParams::MAX],
    pub count: usize,
}

impl Default for CsiParams {
    fn default() -> Self {
        CsiParams {
            values: [0; CsiParams::MAX],
            sub: [false; CsiParams::MAX],
            count: 0,
        }
    }
}

impl CsiParams {
    pub const MAX: usize = 32;

    /// Parameter `i` (counting sub-parameters too), `fallback` when missing or 0 if
    /// `zero_is_default`.
    pub fn at(&self, i: usize, fallback: i32, zero_is_default: bool) -> i32 {
        if i >= self.count || self.values[i] < 0 || (zero_is_default && self.values[i] == 0) {
            return fallback;
        }
        self.values[i]
    }

    /// The parameters given, in order.
    pub fn values(&self) -> &[i32] {
        &self.values[..self.count]
    }
}

/// What the parser recognises, in order. Intermediates are the bytes 0x20-0x2f (at most two);
/// `prefix` is a CSI's private marker ('?', '>', '<', '=') or 0.
pub trait ParserHandler {
    fn print(&mut self, cp: char);
    fn execute(&mut self, control: u8);
    fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8);
    fn csi_dispatch(
        &mut self,
        params: &CsiParams,
        intermediates: &[u8],
        prefix: u8,
        final_byte: u8,
    );
    /// An OSC string's bytes (UTF-8 as sent, cut at the limit).
    fn osc_dispatch(&mut self, data: &[u8]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    OscString,
    SosPmApcString,
}

/// The parser's state between two feeds (it holds no handler: each feed is given one).
#[derive(Debug, Clone)]
pub struct Parser {
    state: State,
    // UTF-8 decoding (ground state).
    utf8_need: u32,
    utf8_code: u32,
    utf8_lower: u8,
    utf8_upper: u8,
    params: CsiParams,
    /// Digits of the current parameter came.
    in_number: bool,
    /// The last byte was ';' or ':'.
    after_separator: bool,
    /// The next parameter follows a ':'.
    next_is_sub: bool,
    /// A parameter beyond CsiParams::MAX is being dropped.
    params_full: bool,
    intermediates: [u8; 2],
    intermediate_count: usize,
    too_many_intermediates: bool,
    prefix: u8,
    osc: Vec<u8>,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub const MAX_OSC_LENGTH: usize = 4096;

    pub fn new() -> Self {
        Parser {
            state: State::Ground,
            utf8_need: 0,
            utf8_code: 0,
            utf8_lower: 0x80,
            utf8_upper: 0xbf,
            params: CsiParams::default(),
            in_number: false,
            after_separator: false,
            next_is_sub: false,
            params_full: false,
            intermediates: [0; 2],
            intermediate_count: 0,
            too_many_intermediates: false,
            prefix: 0,
            osc: Vec::new(),
        }
    }

    pub fn feed(&mut self, data: &[u8], h: &mut impl ParserHandler) {
        let mut p = 0;
        while p < data.len() {
            // The common case: printable ASCII in the ground state.
            if self.state == State::Ground && self.utf8_need == 0 {
                while p < data.len() && (0x20..0x7f).contains(&data[p]) {
                    h.print(char::from(data[p]));
                    p += 1;
                }
                if p == data.len() {
                    break;
                }
            }
            self.byte(data[p], h);
            p += 1;
        }
    }

    /// Back to the ground state, any partial sequence and UTF-8 character dropped.
    pub fn reset(&mut self) {
        self.state = State::Ground;
        self.utf8_need = 0;
        self.clear();
        self.osc.clear();
    }

    fn clear(&mut self) {
        self.params.count = 0;
        self.in_number = false;
        self.after_separator = false;
        self.next_is_sub = false;
        self.params_full = false;
        self.intermediate_count = 0;
        self.too_many_intermediates = false;
        self.prefix = 0;
    }

    fn enter(&mut self, state: State) {
        self.state = state;
        match state {
            State::Escape | State::CsiEntry | State::DcsEntry => self.clear(),
            State::OscString => self.osc.clear(),
            _ => {}
        }
    }

    fn collect(&mut self, b: u8) {
        if self.intermediate_count < 2 {
            self.intermediates[self.intermediate_count] = b;
            self.intermediate_count += 1;
        } else {
            self.too_many_intermediates = true;
        }
    }

    fn push_param(&mut self, value: i32) {
        let n = self.params.count;
        self.params.values[n] = value;
        self.params.sub[n] = self.next_is_sub;
        self.params.count += 1;
    }

    fn param(&mut self, b: u8) {
        if b == b';' || b == b':' {
            if !self.in_number && self.params.count < CsiParams::MAX {
                // A parameter left out: "CSI ;5H".
                self.push_param(-1);
            }
            self.in_number = false;
            self.params_full = false;
            self.after_separator = true;
            self.next_is_sub = b == b':';
            return;
        }
        self.after_separator = false;
        if !self.in_number {
            self.in_number = true;
            if self.params.count >= CsiParams::MAX {
                self.params_full = true;
                return;
            }
            self.push_param(0);
        }
        if self.params_full {
            return;
        }
        let value = &mut self.params.values[self.params.count - 1];
        *value = (*value * 10 + i32::from(b - b'0')).min(MAX_PARAM_VALUE);
    }

    fn dispatch_csi(&mut self, final_byte: u8, h: &mut impl ParserHandler) {
        if self.too_many_intermediates {
            return;
        }
        if self.after_separator && self.params.count < CsiParams::MAX {
            // A trailing separator: "CSI 5;H" has a second parameter left out.
            self.push_param(-1);
        }
        h.csi_dispatch(
            &self.params,
            &self.intermediates[..self.intermediate_count],
            self.prefix,
            final_byte,
        );
    }

    fn end_osc(&mut self, h: &mut impl ParserHandler) {
        h.osc_dispatch(&self.osc);
        self.osc.clear();
    }

    fn ground(&mut self, b: u8, h: &mut impl ParserHandler) {
        if self.utf8_need > 0 {
            if b >= self.utf8_lower && b <= self.utf8_upper {
                self.utf8_code = (self.utf8_code << 6) | u32::from(b & 0x3f);
                self.utf8_lower = 0x80;
                self.utf8_upper = 0xbf;
                self.utf8_need -= 1;
                if self.utf8_need == 0 {
                    h.print(char::from_u32(self.utf8_code).unwrap_or(REPLACEMENT));
                }
                return;
            }
            // Cut short: the bytes so far are one invalid subpart, `b` starts afresh.
            self.utf8_need = 0;
            h.print(REPLACEMENT);
        }
        if b < 0x20 {
            if b == 0x1b {
                self.enter(State::Escape);
            } else {
                h.execute(b);
            }
            return;
        }
        if b < 0x7f {
            h.print(char::from(b));
            return;
        }
        if b == 0x7f {
            return;
        }
        self.utf8_lower = 0x80;
        self.utf8_upper = 0xbf;
        match b {
            0xc2..=0xdf => {
                self.utf8_need = 1;
                self.utf8_code = u32::from(b & 0x1f);
            }
            0xe0..=0xef => {
                self.utf8_need = 2;
                self.utf8_code = u32::from(b & 0x0f);
                if b == 0xe0 {
                    self.utf8_lower = 0xa0; // no overlong forms
                } else if b == 0xed {
                    self.utf8_upper = 0x9f; // no surrogates
                }
            }
            0xf0..=0xf4 => {
                self.utf8_need = 3;
                self.utf8_code = u32::from(b & 0x07);
                if b == 0xf0 {
                    self.utf8_lower = 0x90; // no overlong forms
                } else if b == 0xf4 {
                    self.utf8_upper = 0x8f; // nothing beyond U+10FFFF
                }
            }
            // A continuation byte without a lead, C0 / C1 overlong leads, F5-FF.
            _ => h.print(REPLACEMENT),
        }
    }

    fn byte(&mut self, b: u8, h: &mut impl ParserHandler) {
        if self.state == State::Ground {
            self.ground(b, h);
            return;
        }
        // Anywhere: CAN and SUB cancel, ESC starts a new sequence (and ends a string).
        if b == 0x18 || b == 0x1a {
            self.enter(State::Ground);
            return;
        }
        if b == 0x1b {
            if self.state == State::OscString {
                self.end_osc(h);
            }
            self.enter(State::Escape);
            return;
        }

        match self.state {
            State::Ground => {}
            State::Escape => {
                if b < 0x20 {
                    h.execute(b);
                    return;
                }
                if b >= 0x80 {
                    self.enter(State::Ground);
                    self.ground(b, h);
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    self.state = State::EscapeIntermediate;
                    return;
                }
                match b {
                    b'P' => return self.enter(State::DcsEntry),
                    b'[' => return self.enter(State::CsiEntry),
                    b']' => return self.enter(State::OscString),
                    b'X' | b'^' | b'_' => return self.enter(State::SosPmApcString),
                    0x7f => return,
                    _ => {}
                }
                h.esc_dispatch(&[], b);
                self.enter(State::Ground);
            }
            State::EscapeIntermediate => {
                if b < 0x20 {
                    h.execute(b);
                    return;
                }
                if b >= 0x80 {
                    self.enter(State::Ground);
                    self.ground(b, h);
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    return;
                }
                if b == 0x7f {
                    return;
                }
                if !self.too_many_intermediates {
                    h.esc_dispatch(&self.intermediates[..self.intermediate_count], b);
                }
                self.enter(State::Ground);
            }
            State::CsiEntry | State::CsiParam => {
                if b < 0x20 {
                    h.execute(b);
                    return;
                }
                if b >= 0x80 {
                    self.state = State::CsiIgnore;
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    self.state = State::CsiIntermediate;
                    return;
                }
                if b <= 0x3b {
                    self.param(b);
                    self.state = State::CsiParam;
                    return;
                }
                if b <= 0x3f {
                    if self.state == State::CsiEntry {
                        self.prefix = b;
                        self.state = State::CsiParam;
                    } else {
                        self.state = State::CsiIgnore;
                    }
                    return;
                }
                if b == 0x7f {
                    return;
                }
                self.dispatch_csi(b, h);
                self.enter(State::Ground);
            }
            State::CsiIntermediate => {
                if b < 0x20 {
                    h.execute(b);
                    return;
                }
                if b >= 0x80 || (0x30..=0x3f).contains(&b) {
                    self.state = State::CsiIgnore;
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    return;
                }
                if b == 0x7f {
                    return;
                }
                self.dispatch_csi(b, h);
                self.enter(State::Ground);
            }
            State::CsiIgnore => {
                if b < 0x20 {
                    h.execute(b);
                    return;
                }
                if (0x40..=0x7e).contains(&b) {
                    self.enter(State::Ground);
                }
            }
            State::DcsEntry | State::DcsParam => {
                if b < 0x20 || b == 0x7f {
                    return;
                }
                if b >= 0x80 {
                    self.state = State::DcsIgnore;
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    self.state = State::DcsIntermediate;
                    return;
                }
                if b <= 0x3b {
                    self.state = State::DcsParam;
                    return;
                }
                if b <= 0x3f {
                    self.state = if self.state == State::DcsEntry {
                        State::DcsParam
                    } else {
                        State::DcsIgnore
                    };
                    return;
                }
                self.state = State::DcsPassthrough;
            }
            State::DcsIntermediate => {
                if b < 0x20 || b == 0x7f {
                    return;
                }
                if b >= 0x80 || (0x30..=0x3f).contains(&b) {
                    self.state = State::DcsIgnore;
                    return;
                }
                if b <= 0x2f {
                    self.collect(b);
                    return;
                }
                self.state = State::DcsPassthrough;
            }
            // Consumed until ST (ESC, above): DCS requests (DECRQSS, XTGETTCAP, sixel) are not
            // answered.
            State::DcsPassthrough | State::DcsIgnore | State::SosPmApcString => {}
            State::OscString => {
                if b == 0x07 {
                    self.end_osc(h);
                    self.enter(State::Ground);
                    return;
                }
                if b < 0x20 {
                    return;
                }
                if self.osc.len() < Self::MAX_OSC_LENGTH {
                    self.osc.push(b);
                }
            }
        }
    }
}
