//! Formulas of function charts, such as `a*sin(x)^2`, compiled to a flat program
//! so that evaluating one neither recurses nor allocates per operation.

const MAX_LEN: usize = 1000;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug)]
enum Op {
    Num(f64),
    X,
    /// Index into the parameter values.
    Param(usize),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Call(fn(f64) -> f64),
    /// Smallest or largest of the last n values.
    Min(usize),
    Max(usize),
}

#[derive(Clone, Debug)]
pub struct Expr(Vec<Op>);

impl Expr {
    /// `params` are the names whose values `eval` gets in the same order.
    /// The error is a short German reason.
    pub fn parse(source: &str, params: &[&str]) -> Result<Self, String> {
        if source.len() > MAX_LEN {
            return Err("Formel ist zu lang".into());
        }
        // "y = 2x" and "f(x) = 2x" are written often enough.
        let source = source.rsplit('=').next().unwrap_or(source);
        let mut parser = Parser {
            tokens: tokens(source)?,
            at: 0,
            params,
            ops: Vec::new(),
        };
        parser.sum(0)?;
        match parser.peek() {
            None => Ok(Self(parser.ops)),
            Some(token) => Err(format!("„{}“ passt hier nicht", token.show())),
        }
    }

    /// NaN where the formula is undefined.
    pub fn eval(&self, x: f64, params: &[f64]) -> f64 {
        let mut stack: Vec<f64> = Vec::with_capacity(16);
        for op in &self.0 {
            let value = match *op {
                Op::Num(n) => n,
                Op::X => x,
                Op::Param(i) => params.get(i).copied().unwrap_or(f64::NAN),
                Op::Neg => -pop(&mut stack),
                Op::Call(f) => f(pop(&mut stack)),
                Op::Min(n) => (0..n).map(|_| pop(&mut stack)).fold(f64::NAN, f64::min),
                Op::Max(n) => (0..n).map(|_| pop(&mut stack)).fold(f64::NAN, f64::max),
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow => {
                    let b = pop(&mut stack);
                    let a = pop(&mut stack);
                    match op {
                        Op::Add => a + b,
                        Op::Sub => a - b,
                        Op::Mul => a * b,
                        Op::Div => a / b,
                        _ => a.powf(b),
                    }
                }
            };
            stack.push(value);
        }
        pop(&mut stack)
    }
}

fn pop(stack: &mut Vec<f64>) -> f64 {
    stack.pop().unwrap_or(f64::NAN)
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Name(String),
    Sign(char),
}

impl Token {
    fn show(&self) -> String {
        match self {
            Token::Num(n) => n.to_string(),
            Token::Name(name) => name.clone(),
            Token::Sign(c) => c.to_string(),
        }
    }
}

fn tokens(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let start = i;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let digits = |mut i: usize| {
                while chars.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                    i += 1;
                }
                i
            };
            i = digits(i);
            // "2e-3" is a number, "2e" is two times e.
            if matches!(chars.get(i), Some('e' | 'E')) {
                let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                if chars.get(i + 1 + sign).is_some_and(char::is_ascii_digit) {
                    i = digits(i + 1 + sign);
                }
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Token::Num(
                text.parse().map_err(|_| format!("„{text}“ ist keine Zahl"))?,
            ));
        } else if c.is_alphabetic() || c == '_' {
            while chars.get(i).is_some_and(|c| c.is_alphanumeric() && !"²³".contains(*c) || *c == '_') {
                i += 1;
            }
            out.push(Token::Name(chars[start..i].iter().collect()));
        } else {
            i += 1;
            let sign = match c {
                '*' if chars.get(i) == Some(&'*') => {
                    i += 1;
                    '^'
                }
                '·' | '×' | '⋅' => '*',
                '÷' | ':' => '/',
                '−' | '–' => '-',
                '[' | '{' => '(',
                ']' | '}' => ')',
                ';' => ',',
                '²' | '³' => {
                    out.push(Token::Sign('^'));
                    out.push(Token::Num(if c == '²' { 2. } else { 3. }));
                    continue;
                }
                '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' => c,
                _ => return Err(format!("„{c}“ ist hier nicht erlaubt")),
            };
            out.push(Token::Sign(sign));
        }
    }
    Ok(out)
}

fn function(name: &str) -> Option<fn(f64) -> f64> {
    Some(match name {
        "sin" => f64::sin,
        "cos" => f64::cos,
        "tan" => f64::tan,
        "asin" | "arcsin" => f64::asin,
        "acos" | "arccos" => f64::acos,
        "atan" | "arctan" => f64::atan,
        "sinh" => f64::sinh,
        "cosh" => f64::cosh,
        "tanh" => f64::tanh,
        "exp" => f64::exp,
        "ln" => f64::ln,
        "log" | "log10" => f64::log10,
        "log2" => f64::log2,
        "sqrt" => f64::sqrt,
        "abs" => f64::abs,
        "floor" => f64::floor,
        "ceil" => f64::ceil,
        "round" => f64::round,
        "sign" | "sgn" => |v| if v == 0. { 0. } else { v.signum() },
        _ => return None,
    })
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    params: &'a [&'a str],
    ops: Vec<Op>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn sign(&mut self, sign: char) -> bool {
        let found = self.peek() == Some(&Token::Sign(sign));
        self.at += usize::from(found);
        found
    }

    fn sum(&mut self, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("Formel ist zu tief verschachtelt".into());
        }
        self.product(depth)?;
        loop {
            let op = if self.sign('+') {
                Op::Add
            } else if self.sign('-') {
                Op::Sub
            } else {
                return Ok(());
            };
            self.product(depth)?;
            self.ops.push(op);
        }
    }

    fn product(&mut self, depth: usize) -> Result<(), String> {
        self.unary(depth)?;
        loop {
            let op = if self.sign('*') {
                Op::Mul
            } else if self.sign('/') {
                Op::Div
            } else if matches!(
                self.peek(),
                Some(Token::Num(_) | Token::Name(_) | Token::Sign('('))
            ) {
                // Implicit multiplication: 2x, 3(x+1).
                Op::Mul
            } else {
                return Ok(());
            };
            self.unary(depth)?;
            self.ops.push(op);
        }
    }

    /// Binds weaker than a power, so -x^2 is -(x^2).
    fn unary(&mut self, depth: usize) -> Result<(), String> {
        let mut negative = false;
        loop {
            if self.sign('-') {
                negative = !negative;
            } else if !self.sign('+') {
                break;
            }
        }
        self.power(depth)?;
        if negative {
            self.ops.push(Op::Neg);
        }
        Ok(())
    }

    fn power(&mut self, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("Formel ist zu tief verschachtelt".into());
        }
        self.atom(depth)?;
        if self.sign('^') {
            self.unary(depth + 1)?;
            self.ops.push(Op::Pow);
        }
        Ok(())
    }

    fn atom(&mut self, depth: usize) -> Result<(), String> {
        let token = self.peek().cloned().ok_or("Formel ist unvollständig")?;
        self.at += 1;
        match token {
            Token::Num(n) => self.ops.push(Op::Num(n)),
            Token::Sign('(') => {
                self.sum(depth + 1)?;
                self.close()?;
            }
            Token::Sign(sign) => return Err(format!("„{sign}“ passt hier nicht")),
            Token::Name(name) => self.name(&name, depth)?,
        }
        Ok(())
    }

    /// A missing bracket at the very end is forgiven.
    fn close(&mut self) -> Result<(), String> {
        if self.sign(')') || self.peek().is_none() {
            Ok(())
        } else {
            Err("Klammer fehlt".into())
        }
    }

    fn name(&mut self, name: &str, depth: usize) -> Result<(), String> {
        if let Some(op) = self.variable(name) {
            self.ops.push(op);
            return Ok(());
        }
        let lower = name.to_lowercase();
        if let Some(f) = function(&lower) {
            if self.sign('(') {
                self.sum(depth + 1)?;
                self.close()?;
            } else {
                // sin x
                self.power(depth + 1)?;
            }
            self.ops.push(Op::Call(f));
            return Ok(());
        }
        if lower == "min" || lower == "max" || lower == "pow" {
            if !self.sign('(') {
                return Err(format!("Nach „{name}“ fehlt eine Klammer"));
            }
            let mut count = 1;
            self.sum(depth + 1)?;
            while self.sign(',') {
                self.sum(depth + 1)?;
                count += 1;
            }
            self.close()?;
            self.ops.push(match (lower.as_str(), count) {
                ("min", n) => Op::Min(n),
                ("max", n) => Op::Max(n),
                (_, 2) => Op::Pow,
                _ => return Err("„pow“ braucht zwei Werte".into()),
            });
            return Ok(());
        }
        // "ax" for a*x, if every letter is known.
        let letters: Option<Vec<Op>> = name
            .chars()
            .map(|c| self.variable(c.encode_utf8(&mut [0; 4])))
            .collect();
        let letters = letters.ok_or_else(|| format!("„{name}“ ist unbekannt"))?;
        for (i, op) in letters.into_iter().enumerate() {
            self.ops.push(op);
            if i > 0 {
                self.ops.push(Op::Mul);
            }
        }
        Ok(())
    }

    fn variable(&self, name: &str) -> Option<Op> {
        if let Some(i) = self.params.iter().position(|p| *p == name) {
            return Some(Op::Param(i));
        }
        Some(match name {
            "x" | "X" => Op::X,
            "pi" | "PI" | "Pi" | "π" => Op::Num(std::f64::consts::PI),
            "e" => Op::Num(std::f64::consts::E),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(source: &str, x: f64) -> f64 {
        Expr::parse(source, &["a", "b"])
            .unwrap_or_else(|e| panic!("{source}: {e}"))
            .eval(x, &[3., 5.])
    }

    #[test]
    fn follows_the_usual_order_of_operations() {
        for (source, expected) in [
            ("1+2*3", 7.),
            ("8/4/2", 1.),
            ("10-4-3", 3.),
            ("2^3^2", 512.),
            ("-x^2", -4.),
            ("(-x)^2", 4.),
            ("2^-1", 0.5),
            ("--3", 3.),
            ("2*-3", -6.),
            ("a*x+b", 11.),
            ("min(4, x, 3)", 2.),
            ("max(1,x)", 2.),
            ("sin(pi/2)", 1.),
            ("log(1000)", 3.),
            ("ln(e)", 1.),
            ("1.5e2", 150.),
            ("sign(-4)", -1.),
        ] {
            assert!((at(source, 2.) - expected).abs() < 1e-9, "{source}");
        }
    }

    #[test]
    fn tolerates_what_people_write() {
        for (source, expected) in [
            ("2x", 4.),
            ("2x^2", 8.),
            ("3(x+1)", 9.),
            ("(x+1)(x-1)", 3.),
            ("ax", 6.),
            ("2e", 2. * std::f64::consts::E),
            ("y = x²", 4.),
            ("f(x) = 2·x", 4.),
            ("x**3", 8.),
            ("sqrt 16", 4.),
            ("(1+x", 3.),
        ] {
            assert!((at(source, 2.) - expected).abs() < 1e-9, "{source}");
        }
    }

    #[test]
    fn rejects_nonsense_without_panicking() {
        for source in ["", "+", "1+", ")", "foo(x)", "x $ 2", "1..2", "min()", "sin", "2,3", "((", "^2"] {
            assert!(Expr::parse(source, &[]).is_err(), "{source}");
        }
        assert!(Expr::parse(&"(".repeat(900), &[]).is_err());
        assert!(Expr::parse(&"2^".repeat(400), &[]).is_err());
        assert!(Expr::parse(&"sin ".repeat(240), &[]).is_err());
        assert!(Expr::parse(&"1+".repeat(4000), &[]).is_err());
    }

    #[test]
    fn undefined_values_are_not_finite() {
        assert!(at("1/x", 0.).is_infinite());
        assert!(at("ln(x)", -1.).is_nan());
        assert!(at("sqrt(x)", -1.).is_nan());
    }
}
