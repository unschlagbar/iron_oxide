//! Typed numbers: arithmetic over decimal numbers with units, as a number
//! field takes them (`width/2 + 3mm` without the names: `12/2 + 3mm`).
//!
//! `+ - * /`, parentheses and a sign before any operand; a unit after a
//! number or a parenthesis scales it into the field's unit; a number without
//! one is in the field's unit. A comma counts as the decimal point, because
//! the numpad's separator key types one on many layouts (German among them),
//! so there are no thousands separators.

/// A unit a field takes: its name as typed (case blind) and the factor to
/// the field's own unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub name: &'static str,
    pub factor: f64,
}

/// The value of `text`, or `None` when it is not an expression of numbers
/// and `units`, or its value is not finite.
pub fn parse_number(text: &str, units: &[Unit]) -> Option<f64> {
    let mut parser = Parser { text: text.as_bytes(), at: 0, units };
    let value = parser.sum(0)?;
    parser.skip_space();
    (parser.at == parser.text.len() && value.is_finite()).then_some(value)
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    units: &'a [Unit],
}

/// Deeper nesting is refused, so a typed text cannot overflow the stack.
const MAX_DEPTH: usize = 64;

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    /// The next byte past spaces, taken when it is `byte`.
    fn take(&mut self, byte: u8) -> bool {
        self.skip_space();
        let taken = self.text.get(self.at) == Some(&byte);
        self.at += taken as usize;
        taken
    }

    fn sum(&mut self, depth: usize) -> Option<f64> {
        let mut value = self.product(depth)?;
        loop {
            if self.take(b'+') {
                value += self.product(depth)?;
            } else if self.take(b'-') {
                value -= self.product(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self, depth: usize) -> Option<f64> {
        let mut value = self.signed(depth)?;
        loop {
            if self.take(b'*') {
                value *= self.signed(depth)?;
            } else if self.take(b'/') {
                value /= self.signed(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    /// An operand: a sign and an operand, or a number or parenthesis with
    /// its unit. `depth` counts the signs and parentheses around it.
    fn signed(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.take(b'-') {
            Some(-self.signed(depth + 1)?)
        } else if self.take(b'+') {
            self.signed(depth + 1)
        } else {
            let value = if self.take(b'(') {
                let value = self.sum(depth + 1)?;
                self.take(b')').then_some(value)?
            } else {
                self.number()?
            };
            Some(value * self.unit()?)
        }
    }

    /// Digits with at most one decimal point or comma.
    fn number(&mut self) -> Option<f64> {
        self.skip_space();
        let start = self.at;
        let mut digits = String::new();
        let mut point = false;
        while let Some(&byte) = self.text.get(self.at) {
            match byte {
                b'0'..=b'9' => digits.push(byte as char),
                b'.' | b',' if !point => {
                    point = true;
                    digits.push('.');
                }
                _ => break,
            }
            self.at += 1;
        }
        if !digits.bytes().any(|b| b.is_ascii_digit()) {
            self.at = start;
            return None;
        }
        digits.parse().ok()
    }

    /// The factor of the unit that follows, 1 for none.
    fn unit(&mut self) -> Option<f64> {
        self.skip_space();
        let rest = std::str::from_utf8(&self.text[self.at..]).ok()?;
        let name: &str = &rest[..rest
            .char_indices()
            .find(|(_, c)| !(c.is_alphabetic() || *c == '°' || *c == '"'))
            .map_or(rest.len(), |(i, _)| i)];
        if name.is_empty() {
            return Some(1.0);
        }
        let unit = self.units.iter().find(|unit| unit.name.eq_ignore_ascii_case(name))?;
        self.at += name.len();
        Some(unit.factor)
    }
}
