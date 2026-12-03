//! The small language scripts are written in: commands of the registry, one to a line, with variables,
//! sums, repetition and conditions. It reaches nothing but what it is given to run commands with: no files,
//! no network, no clock, and it always ends.
//!
//! ```text
//! # A row of three pieces
//! width = 12cm
//! for i in 1 to 3
//!   piece = pattern.add-rectangle width=width height=width*2 x=i*150
//!   pattern.rename pattern=piece.pattern name="Panel " + i
//! end
//! print "done"
//! ```

use cc_core::json::Json;
use cc_core::math::v2;

/// Lines walked, commands run and text printed before a script is stopped.
const MAX_STEPS: u32 = 200_000;
const MAX_COMMANDS: u32 = 5_000;
const MAX_PRINTED: usize = 1_000;
const MAX_LINES: usize = 20_000;
const MAX_SIZE: usize = 100_000;
const MAX_DEPTH: usize = 20;

/// What is wrong, and the line it is on, counted from 1. Line 0 is the script as a whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub line: usize,
    pub message: String,
}

type Fallible<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    /// A name, with dots and dashes when it is a command's.
    Name(String),
    Sign(&'static str),
}

const SIGNS: &[&str] =
    &["==", "!=", "<=", ">=", "=", "<", ">", "+", "-", "*", "/", "%", "(", ")", "[", "]", ",", "."];

fn tokens(line: &str, commands: &dyn Fn(&str) -> bool) -> Fallible<Vec<Token>> {
    let mut out: Vec<Token> = Vec::new();
    let mut rest = line.trim_start();
    while let Some(c) = rest.chars().next() {
        if c == '#' {
            break;
        }
        if c == '"' {
            let (mut text, mut chars, mut end) = (String::new(), rest.char_indices().skip(1), None);
            while let Some((i, c)) = chars.next() {
                match c {
                    '"' => {
                        end = Some(i + 1);
                        break;
                    }
                    '\\' => match chars.next() {
                        Some((_, 'n')) => text.push('\n'),
                        Some((_, c)) => text.push(c),
                        None => break,
                    },
                    c => text.push(c),
                }
            }
            rest = &rest[end.ok_or("a text is not closed with \"")?..];
            out.push(Token::Text(text));
        } else if c.is_ascii_digit() {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let n: f64 = rest[..end].parse().map_err(|_| format!("'{}' is not a number", &rest[..end]))?;
            rest = &rest[end..];
            let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            let unit = match &rest[..end] {
                "" | "mm" => 1.0,
                "cm" => 10.0,
                "in" => 25.4,
                "m" => 1000.0,
                other => return Err(format!("'{other}' is not a unit: there are mm, cm, m and in")),
            };
            rest = &rest[end..];
            out.push(Token::Number(n * unit));
        } else if c.is_alphabetic() || c == '_' {
            // A command's name has dots and dashes; anything else ends at them.
            let long = rest.find(|c: char| !(c.is_alphanumeric() || "_.-".contains(c))).unwrap_or(rest.len());
            let short = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            let first = matches!(out.as_slice(), [] | [Token::Name(_), Token::Sign("=")]);
            let end = if first && commands(&rest[..long]) { long } else { short };
            out.push(Token::Name(rest[..end].to_string()));
            rest = &rest[end..];
        } else {
            let sign = SIGNS.iter().find(|s| rest.starts_with(**s));
            let sign = sign.ok_or_else(|| format!("'{c}' was not expected"))?;
            out.push(Token::Sign(sign));
            rest = &rest[sign.len()..];
        }
        rest = rest.trim_start();
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Value(Json),
    Variable(String),
    List(Vec<Expr>),
    Field(Box<Expr>, String),
    At(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Two(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    depth: usize,
}

impl Parser<'_> {
    fn next_is(&mut self, sign: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Sign(s)) if *s == sign);
        self.at += usize::from(found);
        found
    }

    fn word(&mut self, word: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Name(n)) if n == word);
        self.at += usize::from(found);
        found
    }

    fn need(&mut self, sign: &str) -> Fallible<()> {
        if self.next_is(sign) {
            Ok(())
        } else {
            Err(format!("'{sign}' is missing"))
        }
    }

    fn name(&mut self) -> Fallible<String> {
        match self.tokens.get(self.at) {
            Some(Token::Name(n)) => {
                self.at += 1;
                Ok(n.clone())
            }
            _ => Err("a name was expected".to_string()),
        }
    }

    fn end(&self) -> Fallible<()> {
        match self.tokens.get(self.at) {
            None => Ok(()),
            Some(Token::Name(n)) => Err(format!("'{n}' was not expected there")),
            Some(Token::Sign(s)) => Err(format!("'{s}' was not expected there")),
            Some(_) => Err("there is something more than expected at the end".to_string()),
        }
    }

    fn expr(&mut self) -> Fallible<Expr> {
        self.depth += 1;
        if self.depth > 60 {
            return Err("there are too many parentheses".to_string());
        }
        let made = self.level(0);
        self.depth -= 1;
        made
    }

    /// The operators from the loosest to the tightest.
    fn level(&mut self, k: usize) -> Fallible<Expr> {
        const LEVELS: [&[&str]; 5] =
            [&["or"], &["and"], &["==", "!=", "<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
        let Some(list) = LEVELS.get(k) else { return self.unary() };
        let mut left = self.level(k + 1)?;
        let mut chain = 0;
        loop {
            let found = list.iter().find(|op| if k < 2 { self.word(op) } else { self.next_is(op) });
            let Some(op) = found else { return Ok(left) };
            // A long chain is a deep tree: it is bounded like parentheses are.
            chain += 1;
            if chain > 200 {
                return Err("the line is too long a sum".to_string());
            }
            let right = self.level(k + 1)?;
            left = Expr::Two(op, Box::new(left), Box::new(right));
        }
    }

    fn unary(&mut self) -> Fallible<Expr> {
        self.depth += 1;
        if self.depth > 60 {
            return Err("there are too many signs".to_string());
        }
        let made = if self.next_is("-") {
            Expr::Minus(Box::new(self.unary()?))
        } else if self.word("not") {
            Expr::Not(Box::new(self.unary()?))
        } else {
            self.primary()?
        };
        self.depth -= 1;
        Ok(made)
    }

    fn list(&mut self, close: &str) -> Fallible<Vec<Expr>> {
        let mut out = Vec::new();
        if self.next_is(close) {
            return Ok(out);
        }
        loop {
            out.push(self.expr()?);
            if self.next_is(close) {
                return Ok(out);
            }
            self.need(",")?;
        }
    }

    fn primary(&mut self) -> Fallible<Expr> {
        let token = self.tokens.get(self.at).cloned().ok_or("the line is not finished")?;
        self.at += 1;
        let mut made = match token {
            Token::Number(n) => Expr::Value(Json::num(n)),
            Token::Text(t) => Expr::Value(Json::Str(t)),
            Token::Sign("(") => {
                let inside = self.expr()?;
                self.need(")")?;
                inside
            }
            Token::Sign("[") => Expr::List(self.list("]")?),
            Token::Name(n) => match n.as_str() {
                "true" => Expr::Value(Json::Bool(true)),
                "false" => Expr::Value(Json::Bool(false)),
                "nothing" => Expr::Value(Json::Null),
                _ if self.next_is("(") => Expr::Call(n, self.list(")")?),
                _ => Expr::Variable(n),
            },
            Token::Sign(s) => return Err(format!("'{s}' was not expected there")),
        };
        for _ in 0..50 {
            if self.next_is(".") {
                made = Expr::Field(Box::new(made), self.name()?);
            } else if self.next_is("[") {
                let index = self.expr()?;
                self.need("]")?;
                made = Expr::At(Box::new(made), Box::new(index));
            } else {
                return Ok(made);
            }
        }
        Err("there are too many steps in a row".to_string())
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// A command, its arguments and the variable its answer goes to.
    Run(String, Vec<(String, Expr)>, Option<String>),
    Set(String, Expr),
    Print(Expr),
    Repeat(Expr, Vec<Line>),
    Count(String, Expr, Expr, Vec<Line>),
    Each(String, Expr, Vec<Line>),
    If(Expr, Vec<Line>, Vec<Line>),
}

#[derive(Clone, Debug)]
struct Line {
    number: usize,
    step: Step,
}

/// A script that has been read and can be run.
#[derive(Debug)]
pub struct Script(Vec<Line>);

const WORDS: &[&str] = &[
    "print", "repeat", "for", "in", "to", "if", "else", "end", "and", "or", "not", "true", "false", "nothing",
];

/// How a block of lines ended.
#[derive(PartialEq)]
enum Close {
    End,
    Else,
    File,
}

struct Reader<'a> {
    lines: std::iter::Enumerate<std::str::Lines<'a>>,
    commands: &'a dyn Fn(&str) -> bool,
}

impl Reader<'_> {
    fn block(&mut self, opened: usize, depth: usize) -> Result<(Vec<Line>, Close), Problem> {
        let mut out = Vec::new();
        while let Some((i, text)) = self.lines.next() {
            let number = i + 1;
            let at = |message: String| Problem { line: number, message };
            if depth > MAX_DEPTH {
                return Err(at("there are too many blocks one inside another".to_string()));
            }
            let tokens = tokens(text, self.commands).map_err(at)?;
            let mut p = Parser { tokens: &tokens, at: 0, depth: 0 };
            let Some(Token::Name(first)) = tokens.first().cloned() else {
                if tokens.is_empty() {
                    continue;
                }
                return Err(at(
                    "a line starts with a command, a variable or one of the words of scripts".into()
                ));
            };
            p.at = 1;
            let closing = match first.as_str() {
                "end" => Some(Close::End),
                "else" => Some(Close::Else),
                _ => None,
            };
            if let Some(close) = closing {
                p.end().map_err(at)?;
                return Ok((out, close));
            }
            let step = match first.as_str() {
                "print" => Step::Print(p.expr().and_then(|e| p.end().map(|()| e)).map_err(at)?),
                "repeat" | "if" => {
                    let e = p.expr().and_then(|e| p.end().map(|()| e)).map_err(at)?;
                    let (inside, close) = self.block(number, depth + 1)?;
                    if first == "repeat" {
                        if close == Close::Else {
                            return Err(at("'else' belongs to an 'if'".to_string()));
                        }
                        Step::Repeat(e, inside)
                    } else if close == Close::Else {
                        let (other, close) = self.block(number, depth + 1)?;
                        if close == Close::Else {
                            return Err(at("an 'if' has one 'else'".to_string()));
                        }
                        Step::If(e, inside, other)
                    } else {
                        Step::If(e, inside, Vec::new())
                    }
                }
                "for" => {
                    let name = p.name().map_err(at)?;
                    if !p.word("in") {
                        return Err(at("it is 'for name in 1 to 5' or 'for name in list'".to_string()));
                    }
                    let from = p.expr().map_err(at)?;
                    let to = if p.word("to") { Some(p.expr().map_err(at)?) } else { None };
                    p.end().map_err(at)?;
                    let (inside, close) = self.block(number, depth + 1)?;
                    if close == Close::Else {
                        return Err(at("'else' belongs to an 'if'".to_string()));
                    }
                    match to {
                        Some(to) => Step::Count(name, from, to, inside),
                        None => Step::Each(name, from, inside),
                    }
                }
                _ if (self.commands)(&first) => Step::Run(first, arguments(&mut p).map_err(at)?, None),
                _ if p.next_is("=") => {
                    if WORDS.contains(&first.as_str()) {
                        return Err(at(format!("'{first}' is a word of scripts and cannot be a variable")));
                    }
                    let command = match tokens.get(p.at) {
                        Some(Token::Name(n)) if (self.commands)(n) => Some(n.clone()),
                        _ => None,
                    };
                    match command {
                        Some(c) => {
                            p.at += 1;
                            Step::Run(c, arguments(&mut p).map_err(at)?, Some(first))
                        }
                        None => Step::Set(first, p.expr().and_then(|e| p.end().map(|()| e)).map_err(at)?),
                    }
                }
                _ => {
                    return Err(at(format!(
                        "there is no command '{}'",
                        text.split_whitespace().next().unwrap_or("")
                    )))
                }
            };
            out.push(Line { number, step });
        }
        if depth > 0 {
            return Err(Problem { line: opened, message: "this block has no 'end'".to_string() });
        }
        Ok((out, Close::File))
    }
}

fn arguments(p: &mut Parser<'_>) -> Fallible<Vec<(String, Expr)>> {
    let mut out: Vec<(String, Expr)> = Vec::new();
    while p.at < p.tokens.len() {
        let name = p.name().map_err(|_| "arguments are written name=value".to_string())?;
        if !p.next_is("=") {
            return Err(format!("the argument '{name}' needs a value: {name}=..."));
        }
        if out.iter().any(|a| a.0 == name) {
            return Err(format!("the argument '{name}' is there twice"));
        }
        out.push((name, p.expr()?));
    }
    Ok(out)
}

pub fn read(text: &str, commands: &dyn Fn(&str) -> bool) -> Result<Script, Problem> {
    if text.len() > MAX_SIZE * 10 || text.lines().count() > MAX_LINES {
        return Err(Problem { line: 0, message: "the script is too long".to_string() });
    }
    let mut reader = Reader { lines: text.lines().enumerate(), commands };
    match reader.block(0, 0)? {
        (lines, Close::File) => Ok(Script(lines)),
        (lines, _) => Err(Problem {
            line: lines.last().map_or(1, |l| l.number),
            message: "there is an 'end' or an 'else' after this that closes nothing".to_string(),
        }),
    }
}

/// How a value is written when it is printed or joined to a text.
fn written(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Null => "nothing".to_string(),
        other => other.to_compact(),
    }
}

fn size(v: &Json) -> usize {
    match v {
        Json::Str(s) => s.len(),
        Json::Arr(l) => l.iter().map(|x| 1 + size(x)).sum(),
        Json::Obj(l) => l.iter().map(|x| 1 + x.0.len() + size(&x.1)).sum(),
        _ => 1,
    }
}

fn number(v: &Json) -> Fallible<f64> {
    v.as_f64().ok_or_else(|| format!("{} is not a number", written(v)))
}

fn truth(v: &Json) -> Fallible<bool> {
    v.as_bool().ok_or_else(|| format!("{} is neither true nor false", written(v)))
}

fn sound(n: f64) -> Fallible<Json> {
    if n.is_finite() {
        Ok(Json::num(n))
    } else {
        Err("the result is not a number".to_string())
    }
}

fn call(name: &str, args: &[Json]) -> Fallible<Json> {
    let n = |k: usize| args.get(k).ok_or(format!("{name} needs more")).and_then(number);
    let many = || match args {
        [Json::Arr(list)] => list.iter().map(number).collect::<Fallible<Vec<f64>>>(),
        _ => args.iter().map(number).collect(),
    };
    match name {
        "abs" => sound(n(0)?.abs()),
        "sqrt" => sound(n(0)?.sqrt()),
        "round" => sound(match args.len() {
            1 => n(0)?.round(),
            _ => {
                let by = 10f64.powi(n(1)?.clamp(0.0, 9.0) as i32);
                (n(0)? * by).round() / by
            }
        }),
        "floor" => sound(n(0)?.floor()),
        "sin" => sound(n(0)?.to_radians().sin()),
        "cos" => sound(n(0)?.to_radians().cos()),
        "min" | "max" => {
            let all = many()?;
            let pick = if name == "min" { f64::min } else { f64::max };
            all.into_iter().reduce(pick).map_or(Err(format!("{name} of nothing")), sound)
        }
        "sum" => sound(many()?.into_iter().sum()),
        "len" => match args {
            [Json::Arr(l)] => Ok(l.len().into()),
            [Json::Str(s)] => Ok(s.chars().count().into()),
            _ => Err("len is for lists and texts".to_string()),
        },
        // Where two places of a flat piece are from each other.
        "distance" => {
            let at = |k: usize| match args.get(k).and_then(Json::as_array) {
                Some([x, y]) => Ok(v2(number(x)? as f32, number(y)? as f32)),
                _ => Err("distance is between two places like [10, 20]".to_string()),
            };
            Ok(Json::f32(at(0)?.distance(at(1)?)))
        }
        _ => Err(format!("there is no function '{name}'")),
    }
}

/// Runs commands for a script: the name and the arguments, and the answer or what was wrong.
pub type Runner<'a> = dyn FnMut(&str, &Json) -> Result<Json, String> + 'a;

pub struct Machine<'a> {
    run: &'a mut Runner<'a>,
    pub variables: Vec<(String, Json)>,
    pub printed: Vec<String>,
    pub commands: u32,
    steps: u32,
}

impl<'a> Machine<'a> {
    pub fn new(run: &'a mut Runner<'a>) -> Machine<'a> {
        Machine { run, variables: Vec::new(), printed: Vec::new(), commands: 0, steps: 0 }
    }

    pub fn set(&mut self, name: &str, value: Json) {
        match self.variables.iter_mut().find(|v| v.0 == name) {
            Some(v) => v.1 = value,
            None => self.variables.push((name.to_string(), value)),
        }
    }

    fn eval(&self, e: &Expr) -> Fallible<Json> {
        let made = match e {
            Expr::Value(v) => v.clone(),
            Expr::Variable(n) => match self.variables.iter().find(|v| v.0 == *n) {
                Some(v) => v.1.clone(),
                None => return Err(format!("'{n}' has no value (a text is written \"{n}\")")),
            },
            Expr::List(l) => Json::Arr(l.iter().map(|x| self.eval(x)).collect::<Fallible<_>>()?),
            Expr::Field(of, name) => {
                let v = self.eval(of)?;
                v.get(name).cloned().ok_or_else(|| format!("there is no '{name}' in {}", short(&v)))?
            }
            Expr::At(of, index) => {
                let (v, n) = (self.eval(of)?, number(&self.eval(index)?)?);
                // Counted from 1, as people do.
                let list = v.as_array().ok_or_else(|| format!("{} is not a list", short(&v)))?;
                let found = (n >= 1.0).then(|| list.get(n as usize - 1)).flatten();
                found
                    .cloned()
                    .ok_or_else(|| format!("the list has {} places, and {n} is not one", list.len()))?
            }
            Expr::Not(x) => Json::Bool(!truth(&self.eval(x)?)?),
            Expr::Minus(x) => sound(-number(&self.eval(x)?)?)?,
            Expr::Call(name, args) => {
                call(name, &args.iter().map(|x| self.eval(x)).collect::<Fallible<Vec<_>>>()?)?
            }
            Expr::Two(op @ ("and" | "or"), a, b) => {
                let first = truth(&self.eval(a)?)?;
                if first == (*op == "or") {
                    Json::Bool(first)
                } else {
                    Json::Bool(truth(&self.eval(b)?)?)
                }
            }
            Expr::Two(op, a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                match (*op, &a, &b) {
                    ("==", _, _) => Json::Bool(a == b),
                    ("!=", _, _) => Json::Bool(a != b),
                    ("+", Json::Arr(x), Json::Arr(y)) => Json::Arr(x.iter().chain(y).cloned().collect()),
                    ("+", Json::Str(_), _) | ("+", _, Json::Str(_)) => Json::Str(written(&a) + &written(&b)),
                    _ => {
                        let (x, y) = (number(&a)?, number(&b)?);
                        match *op {
                            "+" => sound(x + y)?,
                            "-" => sound(x - y)?,
                            "*" => sound(x * y)?,
                            "/" | "%" if y == 0.0 => return Err("nothing can be divided by zero".to_string()),
                            "/" => sound(x / y)?,
                            "%" => sound(x.rem_euclid(y))?,
                            "<" => Json::Bool(x < y),
                            ">" => Json::Bool(x > y),
                            "<=" => Json::Bool(x <= y),
                            _ => Json::Bool(x >= y),
                        }
                    }
                }
            }
        };
        if matches!(made, Json::Str(_) | Json::Arr(_)) && size(&made) > 10 * MAX_SIZE {
            return Err("a value has grown too large".to_string());
        }
        Ok(made)
    }

    fn step(&mut self) -> Fallible<()> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(format!("the script was stopped after {MAX_STEPS} steps"));
        }
        Ok(())
    }

    pub fn play(&mut self, script: &Script) -> Result<(), Problem> {
        self.block(&script.0)
    }

    fn block(&mut self, lines: &[Line]) -> Result<(), Problem> {
        for l in lines {
            let at = |message: String| Problem { line: l.number, message };
            self.step().map_err(at)?;
            match &l.step {
                Step::Set(name, e) => {
                    let v = self.eval(e).map_err(at)?;
                    self.set(name, v);
                }
                Step::Print(e) => {
                    let text: String = written(&self.eval(e).map_err(at)?).chars().take(MAX_SIZE).collect();
                    if self.printed.len() >= MAX_PRINTED {
                        return Err(at(format!("a script prints at most {MAX_PRINTED} times")));
                    }
                    self.printed.push(text);
                }
                Step::Run(command, args, into) => {
                    self.commands += 1;
                    if self.commands > MAX_COMMANDS {
                        return Err(at(format!("a script runs at most {MAX_COMMANDS} commands")));
                    }
                    let mut given = Json::obj();
                    for (name, e) in args {
                        given.set(name, self.eval(e).map_err(at)?);
                    }
                    let answer = (self.run)(command, &given).map_err(at)?;
                    if let Some(name) = into {
                        self.set(name, answer);
                    }
                }
                Step::If(e, yes, no) => {
                    let which = truth(&self.eval(e).map_err(at)?).map_err(at)?;
                    self.block(if which { yes } else { no })?;
                }
                Step::Repeat(e, inside) => {
                    let times = number(&self.eval(e).map_err(at)?).map_err(at)?;
                    let mut k = 1.0;
                    while k <= times {
                        self.step().map_err(at)?;
                        self.block(inside)?;
                        k += 1.0;
                    }
                }
                Step::Count(name, from, to, inside) => {
                    let mut k = self.eval(from).and_then(|v| number(&v)).map_err(at)?;
                    let to = self.eval(to).and_then(|v| number(&v)).map_err(at)?;
                    while k <= to {
                        self.step().map_err(at)?;
                        self.set(name, Json::num(k));
                        self.block(inside)?;
                        k += 1.0;
                    }
                }
                Step::Each(name, list, inside) => {
                    let list = self.eval(list).map_err(at)?;
                    let list =
                        list.as_array().ok_or_else(|| at(format!("{} is not a list", short(&list))))?;
                    for v in list {
                        self.step().map_err(at)?;
                        self.set(name, v.clone());
                        self.block(inside)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn short(v: &Json) -> String {
    let text = written(v);
    match text.char_indices().nth(60) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text,
    }
}

/// A sum on one line with units, for the calculator of the number fields: millimetres, or a plain number.
pub fn sum(text: &str) -> Result<f64, String> {
    let tokens = tokens(text, &|_| false)?;
    let mut p = Parser { tokens: &tokens, at: 0, depth: 0 };
    let e = p.expr()?;
    p.end()?;
    let mut none = |_: &str, _: &Json| Err(String::new());
    number(&Machine::new(&mut none).eval(&e)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(text: &str) -> Result<(Vec<String>, Vec<String>), Problem> {
        let known = |c: &str| matches!(c, "piece.add-one" | "doctor");
        let script = read(text, &known)?;
        let mut ran = Vec::new();
        let mut run = |c: &str, a: &Json| {
            ran.push(format!("{c} {}", a.to_compact()));
            if a.get("bad").is_some() {
                return Err("it was refused".to_string());
            }
            Ok(Json::obj()
                .with("piece", ran.len().into())
                .with("list", vec![Json::num(4.0), Json::num(6.0)].into()))
        };
        let mut m = Machine::new(&mut run);
        m.play(&script)?;
        let printed = m.printed;
        Ok((printed, ran))
    }

    #[test]
    fn variables_sums_loops_and_answers() {
        let (printed, ran) = play(
            "# a comment\nwidth = 12cm  # another\nfor i in 1 to 2\n  made = piece.add-one w=width*i name=\"P \" + i\n  print made.piece + made.list[2]\nend\n\
             if width > 100 and not (width == 5)\n print \"wide\"\nelse\n print \"narrow\"\nend\n\
             total = 0\nfor x in [1, 2.5, 3in]\n total = total + x\nend\nprint round(total, 1)\nrepeat 2\n doctor\nend\nprint -2 - -3",
        )
        .unwrap();
        assert_eq!(printed, ["7", "8", "wide", "79.7", "1"]);
        assert_eq!(
            ran[..2],
            [r#"piece.add-one {"w":120,"name":"P 1"}"#, r#"piece.add-one {"w":240,"name":"P 2"}"#]
        );
        assert_eq!(ran.len(), 4);
    }

    #[test]
    fn problems_say_where() {
        for (text, line) in [
            ("print 1\nnothing.there x=1", 2),
            ("print y", 1),
            ("x = 1\nif x\nprint x\nend", 2),
            ("repeat 3\nprint 1", 1),
            ("print 1\nend", 1),
            ("piece.add-one 5", 1),
            ("piece.add-one a=1 a=2", 1),
            ("\n\npiece.add-one bad=1", 3),
            ("print \"open", 1),
            ("print 1/0", 1),
            ("print [1,2][3]", 1),
            ("print 5kg", 1),
            ("end = 3", 1),
            ("print 1 2", 1),
        ] {
            let p = play(text).expect_err(text);
            assert_eq!(p.line, line, "{text}: {}", p.message);
        }
    }

    #[test]
    fn it_always_ends() {
        for text in [
            "repeat 1000000000\nend".to_string(),
            "for i in 1 to 1000000000\nx = i\nend".to_string(),
            "repeat 100000\ndoctor\nend".to_string(),
            "x = \"ab\"\nrepeat 100\nx = x + x\nend".to_string(),
            format!("print {}1{}", "(".repeat(3000), ")".repeat(3000)),
            format!("print {}1", "-".repeat(3000)),
            format!("print 1{}", "+1".repeat(3000)),
            "repeat 1\n".repeat(60) + &"end\n".repeat(60),
        ] {
            assert!(play(&text).is_err(), "{}", text.chars().take(40).collect::<String>());
        }
        // Counting stops where numbers no longer have room for one more.
        assert!(play("for i in 9007199254740992 to 9007199254740999\nend").is_err());
    }

    #[test]
    fn a_calculator_knows_units() {
        assert_eq!(sum("2in + 1cm"), Ok(60.8));
        assert_eq!(sum("(3 + 4) * 2 / 7"), Ok(2.0));
        assert_eq!(sum("sqrt(16)"), Ok(4.0));
        for wrong in ["", "x", "1 +", "2kg", "\"a\"", "1/0"] {
            assert!(sum(wrong).is_err(), "{wrong}");
        }
    }
}
