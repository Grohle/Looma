//! Sums typed by a person: numbers, `+ - * /`, parentheses and `#12` for the value of something.

/// The value of `text`; `value` gives what each `#id` is worth.
pub fn eval(text: &str, value: &dyn Fn(u32) -> Option<f64>) -> Result<f64, String> {
    let mut p = Parser { text: text.as_bytes(), at: 0, value };
    let v = p.sum(0)?;
    p.space();
    if p.at < p.text.len() {
        return Err(format!("'{}' was not expected", p.rest()));
    }
    if v.is_finite() {
        Ok(v)
    } else {
        Err("the result is not a number".to_string())
    }
}

/// What a cell of a table becomes when a person types `text` in it: a sum, or, starting with an
/// operator (`*2`, `+5`), a change to the value it has. A minus is a negative number, as typed.
pub fn cell(text: &str, now: f64) -> Result<f64, String> {
    let t = text.trim();
    let text = if t.starts_with(['+', '*', '/']) { format!("({now}){t}") } else { t.to_string() };
    eval(&text, &|_| None)
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    value: &'a dyn Fn(u32) -> Option<f64>,
}

impl Parser<'_> {
    fn rest(&self) -> String {
        String::from_utf8_lossy(&self.text[self.at..]).chars().take(20).collect()
    }

    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn take(&mut self, of: &[u8]) -> Option<u8> {
        self.space();
        let c = *self.text.get(self.at)?;
        of.contains(&c).then(|| {
            self.at += 1;
            c
        })
    }

    fn sum(&mut self, depth: usize) -> Result<f64, String> {
        let mut v = self.product(depth)?;
        while let Some(op) = self.take(b"+-") {
            let w = self.product(depth)?;
            v = if op == b'+' { v + w } else { v - w };
        }
        Ok(v)
    }

    fn product(&mut self, depth: usize) -> Result<f64, String> {
        let mut v = self.term(depth)?;
        while let Some(op) = self.take(b"*/") {
            let w = self.term(depth)?;
            if op == b'/' && w == 0.0 {
                return Err("nothing can be divided by zero".to_string());
            }
            v = if op == b'*' { v * w } else { v / w };
        }
        Ok(v)
    }

    fn term(&mut self, depth: usize) -> Result<f64, String> {
        if depth > 40 {
            return Err("there are too many parentheses".to_string());
        }
        if let Some(sign) = self.take(b"+-") {
            let v = self.term(depth + 1)?;
            return Ok(if sign == b'-' { -v } else { v });
        }
        if self.take(b"(").is_some() {
            let v = self.sum(depth + 1)?;
            return self.take(b")").map(|_| v).ok_or_else(|| "a parenthesis is not closed".to_string());
        }
        let named = self.take(b"#").is_some();
        let from = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_digit() || (!named && *c == b'.')) {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.text[from..self.at]).unwrap_or("");
        if named {
            let id = word.parse().map_err(|_| "# needs the number of a measure".to_string())?;
            return (self.value)(id).ok_or_else(|| format!("there is no measure #{id}"));
        }
        word.parse().map_err(|_| match self.rest() {
            rest if rest.is_empty() => "the sum is not finished".to_string(),
            rest => format!("a number was expected at '{rest}'"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_follow_the_usual_order() {
        let value = |id| (id == 7).then_some(40.0);
        for (text, want) in [
            ("10+2", 12.0),
            ("20*1.5", 30.0),
            ("25-3", 22.0),
            ("1/4", 0.25),
            ("2 + 3 * 4", 14.0),
            ("(2 + 3) * 4", 20.0),
            ("-(#7 - 4) / 2", -18.0),
            ("2 - -1", 3.0),
        ] {
            assert_eq!(eval(text, &value), Ok(want), "{text}");
        }
        for text in ["", "1+", "(1", "1 2", "#8", "1/0", "=1", "é", "#", &"(".repeat(5000)] {
            assert!(eval(text, &value).is_err(), "{text}");
        }
        assert_eq!(cell("*2", 6.0), Ok(12.0));
        assert_eq!(cell("+5", -6.0), Ok(-1.0));
        assert_eq!(cell("-5", 6.0), Ok(-5.0));
        assert_eq!(cell("10+2", 6.0), Ok(12.0));
    }
}
