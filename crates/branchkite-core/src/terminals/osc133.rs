//! Incremental parser for OSC 133 shell-integration marks.

/// Longest OSC body kept; longer sequences are dropped.
const MAX_OSC_LEN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellMark {
    CommandStart,
    CommandEnd(Option<i32>),
}

#[derive(Default)]
enum State {
    #[default]
    Ground,
    Esc,
    Osc {
        buf: Vec<u8>,
        dropped: bool,
    },
    OscEsc {
        buf: Vec<u8>,
        dropped: bool,
    },
}

/// Feed raw terminal output in any chunking; state carries across calls.
#[derive(Default)]
pub struct Osc133Parser {
    state: State,
}

impl Osc133Parser {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<ShellMark> {
        let mut marks = Vec::new();
        for &b in bytes {
            self.state = match std::mem::take(&mut self.state) {
                State::Ground | State::Esc if b == 0x1b => State::Esc,
                State::Esc if b == b']' => State::Osc {
                    buf: Vec::new(),
                    dropped: false,
                },
                State::Ground | State::Esc => State::Ground,
                State::Osc { buf, dropped } if b == 0x07 => {
                    finish(&buf, dropped, &mut marks);
                    State::Ground
                }
                State::Osc { buf, dropped } if b == 0x1b => State::OscEsc { buf, dropped },
                State::Osc {
                    mut buf,
                    mut dropped,
                } => {
                    if !dropped {
                        if buf.len() >= MAX_OSC_LEN {
                            dropped = true;
                            buf.clear();
                        } else {
                            buf.push(b);
                        }
                    }
                    State::Osc { buf, dropped }
                }
                State::OscEsc { buf, dropped } if b == b'\\' => {
                    finish(&buf, dropped, &mut marks);
                    State::Ground
                }
                State::OscEsc { .. } if b == b']' => State::Osc {
                    buf: Vec::new(),
                    dropped: false,
                },
                State::OscEsc { .. } if b == 0x1b => State::Esc,
                State::OscEsc { .. } => State::Ground,
            };
        }
        marks
    }
}

fn finish(buf: &[u8], dropped: bool, marks: &mut Vec<ShellMark>) {
    if dropped {
        return;
    }
    let Some(rest) = buf.strip_prefix(b"133;") else {
        return;
    };
    match rest {
        [b'C'] | [b'C', b';', ..] => marks.push(ShellMark::CommandStart),
        [b'D'] => marks.push(ShellMark::CommandEnd(None)),
        [b'D', b';', code @ ..] => {
            let code = std::str::from_utf8(code)
                .ok()
                .and_then(|c| c.split(';').next())
                .and_then(|c| c.parse().ok());
            marks.push(ShellMark::CommandEnd(code));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc133_split_across_chunks() {
        let data = b"\x1b]133;D;1\x07";
        for i in 0..=data.len() {
            let mut p = Osc133Parser::default();
            let mut marks = p.feed(&data[..i]);
            marks.extend(p.feed(&data[i..]));
            assert_eq!(marks, vec![ShellMark::CommandEnd(Some(1))], "split {i}");
        }
    }

    #[test]
    fn osc133_st_and_bel_terminators() {
        let mut p = Osc133Parser::default();
        assert_eq!(p.feed(b"\x1b]133;C\x1b\\"), vec![ShellMark::CommandStart]);
        assert_eq!(p.feed(b"\x1b]133;D\x07"), vec![ShellMark::CommandEnd(None)]);
    }

    #[test]
    fn osc133_ignores_other_osc() {
        let mut p = Osc133Parser::default();
        assert_eq!(p.feed(b"\x1b]0;title\x07\x1b]133;A\x07plain text"), vec![]);
    }

    #[test]
    fn osc133_drops_overlong() {
        let mut p = Osc133Parser::default();
        let mut d = b"\x1b]133;D;".to_vec();
        d.extend(std::iter::repeat_n(b'1', 300));
        d.push(7);
        d.extend_from_slice(b"\x1b]133;C\x07");
        assert_eq!(p.feed(&d), vec![ShellMark::CommandStart]);
    }
}
