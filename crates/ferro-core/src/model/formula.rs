//! Family formulas (ADR 0013 §2.3): numbers with an optional unit,
//! parameter names, arithmetic, comparisons, logic and a few functions.
//!
//! Values carry a dimension (powers of length and angle), so units are
//! checked: `Width * Depth` is an area, `Width + 30°` fails with
//! `ferro.family.formula_units`. Lengths are millimetres and angles radians
//! inside; literals may name a unit (`900`, `0.9m`, `90 cm`, `30°`).
//! Parsing and evaluation are pure and deterministic.

use crate::math::{tol, QuantitySpec};
use std::fmt;

/// Formula text that does not parse.
pub const SYNTAX: &str = "ferro.family.formula_syntax";
/// Dimensions that do not fit (adding a length to an angle...).
pub const UNITS: &str = "ferro.family.formula_units";
/// Division by zero or a value outside a function's domain.
pub const INVALID: &str = "ferro.family.formula_invalid";
/// A name that is not a parameter of the family.
pub const UNKNOWN: &str = "ferro.family.unknown_reference";

/// A formula problem with its stable `ferro.family.*` code.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaError {
    pub code: &'static str,
    pub message: String,
}

impl FormulaError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        FormulaError {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for FormulaError {}

/// Physical dimension of a formula value: powers of length and angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dim {
    pub length: i8,
    pub angle: i8,
}

impl Dim {
    /// A plain number.
    pub const NONE: Dim = Dim {
        length: 0,
        angle: 0,
    };
    /// Millimetres.
    pub const LENGTH: Dim = Dim {
        length: 1,
        angle: 0,
    };
    /// Radians.
    pub const ANGLE: Dim = Dim {
        length: 0,
        angle: 1,
    };

    /// The dimension of a quantity spec; `None` for specs formulas do not
    /// compute with (density, currency...).
    pub fn of_spec(spec: QuantitySpec) -> Option<Dim> {
        match spec {
            QuantitySpec::Length => Some(Dim::LENGTH),
            QuantitySpec::Area => Some(Dim {
                length: 2,
                angle: 0,
            }),
            QuantitySpec::Volume => Some(Dim {
                length: 3,
                angle: 0,
            }),
            QuantitySpec::Angle => Some(Dim::ANGLE),
            QuantitySpec::Number | QuantitySpec::Ratio => Some(Dim::NONE),
            _ => None,
        }
    }

    fn name(&self) -> String {
        match (self.length, self.angle) {
            (0, 0) => "a number".into(),
            (1, 0) => "a length".into(),
            (2, 0) => "an area".into(),
            (3, 0) => "a volume".into(),
            (0, 1) => "an angle".into(),
            (l, a) => format!("length^{l} angle^{a}"),
        }
    }
}

/// A formula value: a number with a dimension (storage units), or a
/// boolean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FormulaValue {
    Number { value: f64, dim: Dim },
    Bool(bool),
}

impl FormulaValue {
    /// A length in mm.
    pub fn length(mm: f64) -> Self {
        FormulaValue::Number {
            value: mm,
            dim: Dim::LENGTH,
        }
    }
    /// A plain number.
    pub fn number(v: f64) -> Self {
        FormulaValue::Number {
            value: v,
            dim: Dim::NONE,
        }
    }
    fn num(&self) -> Result<(f64, Dim), FormulaError> {
        match self {
            FormulaValue::Number { value, dim } => Ok((*value, *dim)),
            FormulaValue::Bool(_) => Err(FormulaError::new(
                UNITS,
                "a yes / no value is used as a number",
            )),
        }
    }
    fn truth(&self) -> Result<bool, FormulaError> {
        match self {
            FormulaValue::Bool(b) => Ok(*b),
            FormulaValue::Number { .. } => Err(FormulaError::new(
                UNITS,
                "a number is used as a yes / no value",
            )),
        }
    }
    /// The value in storage units when it has dimension `dim`.
    ///
    /// # Errors
    /// `ferro.family.formula_units` for another dimension or a boolean.
    pub fn as_dim(&self, dim: Dim) -> Result<f64, FormulaError> {
        let (v, d) = self.num()?;
        if d != dim {
            return Err(FormulaError::new(
                UNITS,
                format!("expected {}, got {}", dim.name(), d.name()),
            ));
        }
        Ok(v)
    }
    /// The boolean.
    ///
    /// # Errors
    /// `ferro.family.formula_units` for a number.
    pub fn as_bool(&self) -> Result<bool, FormulaError> {
        self.truth()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Num(f64, Dim),
    Bool(bool),
    Name(String),
    Neg(Box<Node>),
    Not(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

/// A parsed formula.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    root: Node,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64, Dim),
    Ident(String),
    Bracket(String),
    Sym(&'static str),
}

/// Unit words after a number: (word, factor to storage, dimension).
const UNITS_TABLE: &[(&str, f64, Dim)] = &[
    ("mm", 1.0, Dim::LENGTH),
    ("cm", 10.0, Dim::LENGTH),
    ("m", 1000.0, Dim::LENGTH),
    ("km", 1_000_000.0, Dim::LENGTH),
    ("in", 25.4, Dim::LENGTH),
    ("ft", 304.8, Dim::LENGTH),
    ("'", 304.8, Dim::LENGTH),
    ("\"", 25.4, Dim::LENGTH),
    ("°", std::f64::consts::PI / 180.0, Dim::ANGLE),
    ("deg", std::f64::consts::PI / 180.0, Dim::ANGLE),
    ("rad", 1.0, Dim::ANGLE),
];

fn unit(word: &str) -> Option<(f64, Dim)> {
    UNITS_TABLE
        .iter()
        .find(|(w, _, _)| *w == word)
        .map(|(_, f, d)| (*f, *d))
}

fn tokens(text: &str) -> Result<Vec<Tok>, FormulaError> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let syntax = |m: String| FormulaError::new(SYNTAX, m);
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let s: String = chars[start..i].iter().collect();
            let v: f64 = s
                .parse()
                .map_err(|_| syntax(format!("cannot read the number {s:?}")))?;
            // An optional unit, attached or after spaces.
            let mut j = i;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            let (mut factor, mut dim) = (1.0, Dim::NONE);
            if j < chars.len() && matches!(chars[j], '°' | '\'' | '"') {
                let (f, d) = unit(&chars[j].to_string()).unwrap_or((1.0, Dim::NONE));
                (factor, dim) = (f, d);
                i = j + 1;
            } else if j < chars.len() && chars[j].is_alphabetic() {
                let mut k = j;
                while k < chars.len() && chars[k].is_alphabetic() {
                    k += 1;
                }
                let w: String = chars[j..k].iter().collect();
                let call = chars[k..].iter().find(|c| !c.is_whitespace()) == Some(&'(');
                if let (Some((f, d)), false) = (unit(&w), call) {
                    (factor, dim) = (f, d);
                    i = k;
                }
            }
            out.push(Tok::Num(v * factor, dim));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
        } else if c == '[' {
            let start = i + 1;
            let end = chars[start..]
                .iter()
                .position(|c| *c == ']')
                .ok_or_else(|| syntax("a [name] is not closed".into()))?;
            let name: String = chars[start..start + end].iter().collect();
            if name.trim().is_empty() {
                return Err(syntax("an empty [name]".into()));
            }
            out.push(Tok::Bracket(name.trim().to_string()));
            i = start + end + 1;
        } else {
            let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
            let sym = match two.as_str() {
                "<=" => Some("<="),
                ">=" => Some(">="),
                "==" => Some("="),
                "!=" | "<>" => Some("<>"),
                _ => None,
            };
            if let Some(s) = sym {
                out.push(Tok::Sym(s));
                i += 2;
                continue;
            }
            let s = match c {
                '+' => "+",
                '-' => "-",
                '*' => "*",
                '/' => "/",
                '(' => "(",
                ')' => ")",
                ',' => ",",
                '<' => "<",
                '>' => ">",
                '=' => "=",
                _ => return Err(syntax(format!("unexpected character {c:?}"))),
            };
            out.push(Tok::Sym(s));
            i += 1;
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Sym(t)) if *t == s)
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(t)) if t.eq_ignore_ascii_case(w))
    }
    fn expect(&mut self, s: &str) -> Result<(), FormulaError> {
        if self.is_sym(s) {
            self.at += 1;
            Ok(())
        } else {
            Err(FormulaError::new(SYNTAX, format!("expected {s:?}")))
        }
    }
    fn or(&mut self) -> Result<Node, FormulaError> {
        let mut a = self.and()?;
        while self.is_word("or") {
            self.at += 1;
            a = Node::Bin(Op::Or, Box::new(a), Box::new(self.and()?));
        }
        Ok(a)
    }
    fn and(&mut self) -> Result<Node, FormulaError> {
        let mut a = self.not()?;
        while self.is_word("and") {
            self.at += 1;
            a = Node::Bin(Op::And, Box::new(a), Box::new(self.not()?));
        }
        Ok(a)
    }
    fn not(&mut self) -> Result<Node, FormulaError> {
        if self.is_word("not") {
            self.at += 1;
            return Ok(Node::Not(Box::new(self.not()?)));
        }
        self.cmp()
    }
    fn cmp(&mut self) -> Result<Node, FormulaError> {
        let a = self.add()?;
        let op = match self.peek() {
            Some(Tok::Sym("<")) => Op::Lt,
            Some(Tok::Sym("<=")) => Op::Le,
            Some(Tok::Sym(">")) => Op::Gt,
            Some(Tok::Sym(">=")) => Op::Ge,
            Some(Tok::Sym("=")) => Op::Eq,
            Some(Tok::Sym("<>")) => Op::Ne,
            _ => return Ok(a),
        };
        self.at += 1;
        Ok(Node::Bin(op, Box::new(a), Box::new(self.add()?)))
    }
    fn add(&mut self) -> Result<Node, FormulaError> {
        let mut a = self.mul()?;
        loop {
            let op = if self.is_sym("+") {
                Op::Add
            } else if self.is_sym("-") {
                Op::Sub
            } else {
                return Ok(a);
            };
            self.at += 1;
            a = Node::Bin(op, Box::new(a), Box::new(self.mul()?));
        }
    }
    fn mul(&mut self) -> Result<Node, FormulaError> {
        let mut a = self.unary()?;
        loop {
            let op = if self.is_sym("*") {
                Op::Mul
            } else if self.is_sym("/") {
                Op::Div
            } else {
                return Ok(a);
            };
            self.at += 1;
            a = Node::Bin(op, Box::new(a), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> Result<Node, FormulaError> {
        if self.is_sym("-") {
            self.at += 1;
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.is_sym("+") {
            self.at += 1;
            return self.unary();
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<Node, FormulaError> {
        let t = self
            .peek()
            .cloned()
            .ok_or_else(|| FormulaError::new(SYNTAX, "the formula ends too early"))?;
        self.at += 1;
        match t {
            Tok::Num(v, d) => Ok(Node::Num(v, d)),
            Tok::Bracket(n) => Ok(Node::Name(n)),
            Tok::Sym("(") => {
                let e = self.or()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Ident(w) if self.is_sym("(") => {
                self.at += 1;
                let mut args = Vec::new();
                if !self.is_sym(")") {
                    loop {
                        args.push(self.or()?);
                        if self.is_sym(",") {
                            self.at += 1;
                        } else {
                            break;
                        }
                    }
                }
                self.expect(")")?;
                Ok(Node::Call(w.to_ascii_lowercase(), args))
            }
            Tok::Ident(w) if w.eq_ignore_ascii_case("true") => Ok(Node::Bool(true)),
            Tok::Ident(w) if w.eq_ignore_ascii_case("false") => Ok(Node::Bool(false)),
            Tok::Ident(w) => Ok(Node::Name(w)),
            Tok::Sym(s) => Err(FormulaError::new(SYNTAX, format!("unexpected {s:?}"))),
        }
    }
}

fn collect_names(n: &Node, out: &mut Vec<String>) {
    match n {
        Node::Name(s) => {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
        Node::Neg(a) | Node::Not(a) => collect_names(a, out),
        Node::Bin(_, a, b) => {
            collect_names(a, out);
            collect_names(b, out);
        }
        Node::Call(_, args) => args.iter().for_each(|a| collect_names(a, out)),
        Node::Num(..) | Node::Bool(_) => {}
    }
}

const FUNCTIONS: &[&str] = &[
    "if",
    "min",
    "max",
    "abs",
    "round",
    "roundup",
    "rounddown",
    "sqrt",
    "sin",
    "cos",
    "tan",
];

impl Formula {
    /// Parse formula text.
    ///
    /// # Errors
    /// `ferro.family.formula_syntax` for text that does not parse or an
    /// unknown function.
    pub fn parse(text: &str) -> Result<Formula, FormulaError> {
        let toks = tokens(text)?;
        if toks.is_empty() {
            return Err(FormulaError::new(SYNTAX, "the formula is empty"));
        }
        let mut p = Parser { toks, at: 0 };
        let root = p.or()?;
        if p.at != p.toks.len() {
            return Err(FormulaError::new(
                SYNTAX,
                format!("unexpected text after the formula in {text:?}"),
            ));
        }
        fn check(n: &Node) -> Result<(), FormulaError> {
            match n {
                Node::Call(f, args) => {
                    if !FUNCTIONS.contains(&f.as_str()) {
                        return Err(FormulaError::new(SYNTAX, format!("unknown function {f}")));
                    }
                    args.iter().try_for_each(check)
                }
                Node::Neg(a) | Node::Not(a) => check(a),
                Node::Bin(_, a, b) => {
                    check(a)?;
                    check(b)
                }
                _ => Ok(()),
            }
        }
        check(&root)?;
        Ok(Formula { root })
    }

    /// Parameter names the formula reads, in first-use order.
    pub fn names(&self) -> Vec<String> {
        let mut v = Vec::new();
        collect_names(&self.root, &mut v);
        v
    }

    /// The constant value when the formula reads no parameter.
    pub fn constant(&self) -> Option<FormulaValue> {
        if self.names().is_empty() {
            self.eval(&|_| None).ok()
        } else {
            None
        }
    }

    /// Evaluate with `lookup` giving each parameter's value.
    ///
    /// # Errors
    /// `ferro.family.unknown_reference` (a name `lookup` does not know),
    /// `ferro.family.formula_units` (dimensions do not fit),
    /// `ferro.family.formula_invalid` (division by zero, a domain error, a
    /// result that is not finite).
    pub fn eval(
        &self,
        lookup: &dyn Fn(&str) -> Option<FormulaValue>,
    ) -> Result<FormulaValue, FormulaError> {
        let v = eval(&self.root, lookup)?;
        if let FormulaValue::Number { value, .. } = v {
            if !value.is_finite() {
                return Err(FormulaError::new(
                    INVALID,
                    "the result is not a finite number",
                ));
            }
        }
        Ok(v)
    }
}

fn units_err(m: impl Into<String>) -> FormulaError {
    FormulaError::new(UNITS, m)
}

fn same(a: Dim, b: Dim, what: &str) -> Result<(), FormulaError> {
    if a == b {
        Ok(())
    } else {
        Err(units_err(format!(
            "cannot {what} {} and {}",
            a.name(),
            b.name()
        )))
    }
}

fn close(a: f64, b: f64, d: Dim) -> bool {
    if d == Dim::LENGTH {
        tol::eq_len(a, b)
    } else if d == Dim::ANGLE {
        tol::eq_angle(a, b)
    } else {
        tol::eq_quantity(a, b)
    }
}

fn eval(
    n: &Node,
    lookup: &dyn Fn(&str) -> Option<FormulaValue>,
) -> Result<FormulaValue, FormulaError> {
    let num = |value: f64, dim: Dim| FormulaValue::Number { value, dim };
    Ok(match n {
        Node::Num(v, d) => num(*v, *d),
        Node::Bool(b) => FormulaValue::Bool(*b),
        Node::Name(s) => lookup(s).ok_or_else(|| {
            FormulaError::new(UNKNOWN, format!("{s:?} is not a parameter of this family"))
        })?,
        Node::Neg(a) => {
            let (v, d) = eval(a, lookup)?.num()?;
            num(-v, d)
        }
        Node::Not(a) => FormulaValue::Bool(!eval(a, lookup)?.truth()?),
        Node::Bin(Op::And, a, b) => {
            FormulaValue::Bool(eval(a, lookup)?.truth()? && eval(b, lookup)?.truth()?)
        }
        Node::Bin(Op::Or, a, b) => {
            FormulaValue::Bool(eval(a, lookup)?.truth()? || eval(b, lookup)?.truth()?)
        }
        Node::Bin(op, a, b) => {
            let (x, dx) = eval(a, lookup)?.num()?;
            let (y, dy) = eval(b, lookup)?.num()?;
            match op {
                Op::Add => {
                    same(dx, dy, "add")?;
                    num(x + y, dx)
                }
                Op::Sub => {
                    same(dx, dy, "subtract")?;
                    num(x - y, dx)
                }
                Op::Mul => num(
                    x * y,
                    Dim {
                        length: dx.length + dy.length,
                        angle: dx.angle + dy.angle,
                    },
                ),
                Op::Div => {
                    if y.abs() < tol::PARAM_TOL {
                        return Err(FormulaError::new(INVALID, "division by zero"));
                    }
                    num(
                        x / y,
                        Dim {
                            length: dx.length - dy.length,
                            angle: dx.angle - dy.angle,
                        },
                    )
                }
                _ => {
                    same(dx, dy, "compare")?;
                    let eq = close(x, y, dx);
                    FormulaValue::Bool(match op {
                        Op::Lt => x < y && !eq,
                        Op::Le => x < y || eq,
                        Op::Gt => x > y && !eq,
                        Op::Ge => x > y || eq,
                        Op::Eq => eq,
                        _ => !eq,
                    })
                }
            }
        }
        Node::Call(f, args) => call(f, args, lookup)?,
    })
}

fn call(
    f: &str,
    args: &[Node],
    lookup: &dyn Fn(&str) -> Option<FormulaValue>,
) -> Result<FormulaValue, FormulaError> {
    let arity = |n: usize| {
        if args.len() == n {
            Ok(())
        } else {
            Err(FormulaError::new(
                SYNTAX,
                format!("{f} takes {n} argument(s), got {}", args.len()),
            ))
        }
    };
    let num = |value: f64, dim: Dim| FormulaValue::Number { value, dim };
    match f {
        "if" => {
            arity(3)?;
            let c = eval(&args[0], lookup)?.truth()?;
            let a = eval(&args[1], lookup)?;
            let b = eval(&args[2], lookup)?;
            match (a, b) {
                (FormulaValue::Number { dim: da, .. }, FormulaValue::Number { dim: db, .. }) => {
                    same(da, db, "choose between")?
                }
                (FormulaValue::Bool(_), FormulaValue::Bool(_)) => {}
                _ => return Err(units_err("if() branches must have the same kind")),
            }
            Ok(if c { a } else { b })
        }
        "min" | "max" => {
            if args.is_empty() {
                return Err(FormulaError::new(SYNTAX, format!("{f} needs arguments")));
            }
            let mut best: Option<(f64, Dim)> = None;
            for a in args {
                let (v, d) = eval(a, lookup)?.num()?;
                best = Some(match best {
                    None => (v, d),
                    Some((b, bd)) => {
                        same(bd, d, "compare")?;
                        let pick = if f == "min" { v < b } else { v > b };
                        if pick {
                            (v, d)
                        } else {
                            (b, bd)
                        }
                    }
                });
            }
            let (v, d) = best.unwrap_or((0.0, Dim::NONE));
            Ok(num(v, d))
        }
        "abs" => {
            arity(1)?;
            let (v, d) = eval(&args[0], lookup)?.num()?;
            Ok(num(v.abs(), d))
        }
        "round" | "roundup" | "rounddown" => {
            arity(1)?;
            let (v, d) = eval(&args[0], lookup)?.num()?;
            // Angles round in whole degrees, everything else in storage
            // units (whole millimetres for lengths).
            let scale = if d == Dim::ANGLE {
                180.0 / std::f64::consts::PI
            } else {
                1.0
            };
            let x = v * scale;
            let r = match f {
                "round" => x.round(),
                "roundup" => (x - tol::PARAM_TOL).ceil(),
                _ => (x + tol::PARAM_TOL).floor(),
            };
            Ok(num(r / scale, d))
        }
        "sqrt" => {
            arity(1)?;
            let (v, d) = eval(&args[0], lookup)?.num()?;
            if v < 0.0 {
                return Err(FormulaError::new(
                    INVALID,
                    "square root of a negative value",
                ));
            }
            if d.length % 2 != 0 || d.angle % 2 != 0 {
                return Err(units_err(format!(
                    "cannot take the square root of {}",
                    d.name()
                )));
            }
            Ok(num(
                v.sqrt(),
                Dim {
                    length: d.length / 2,
                    angle: d.angle / 2,
                },
            ))
        }
        "sin" | "cos" | "tan" => {
            arity(1)?;
            let (v, d) = eval(&args[0], lookup)?.num()?;
            if d != Dim::ANGLE && d != Dim::NONE {
                return Err(units_err(format!("{f} takes an angle, not {}", d.name())));
            }
            let r = match f {
                "sin" => v.sin(),
                "cos" => v.cos(),
                _ => {
                    if v.cos().abs() < tol::PARAM_TOL {
                        return Err(FormulaError::new(INVALID, "tan of a right angle"));
                    }
                    v.tan()
                }
            };
            Ok(num(r, Dim::NONE))
        }
        _ => Err(FormulaError::new(SYNTAX, format!("unknown function {f}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(text: &str) -> Result<FormulaValue, FormulaError> {
        let env = |n: &str| match n {
            "Width" => Some(FormulaValue::length(900.0)),
            "Frame width" => Some(FormulaValue::length(50.0)),
            "Height" => Some(FormulaValue::length(2100.0)),
            "Open" => Some(FormulaValue::Bool(true)),
            "Swing" => Some(FormulaValue::Number {
                value: std::f64::consts::FRAC_PI_2,
                dim: Dim::ANGLE,
            }),
            _ => None,
        };
        Formula::parse(text)?.eval(&env)
    }

    fn mm(text: &str) -> f64 {
        ev(text).unwrap().as_dim(Dim::LENGTH).unwrap()
    }

    #[test]
    fn numbers_units_names_and_arithmetic() {
        assert_eq!(ev("900").unwrap(), FormulaValue::number(900.0));
        assert!(tol::eq_len(mm("900mm"), 900.0));
        assert!(tol::eq_len(mm("0.9m"), 900.0));
        assert!(tol::eq_len(mm("90 cm"), 900.0));
        assert!(tol::eq_len(mm("Width - 2 * [Frame width]"), 800.0));
        assert!(tol::eq_len(mm("(Width + 100mm) / 2"), 500.0));
        assert!(tol::eq_len(mm("-Width / 2"), -450.0));
        let a = ev("30°").unwrap().as_dim(Dim::ANGLE).unwrap();
        assert!(tol::eq_angle(a, std::f64::consts::PI / 6.0));
        let area = ev("Width * Height").unwrap();
        assert!(area
            .as_dim(Dim {
                length: 2,
                angle: 0
            })
            .is_ok());
        assert!(tol::eq_len(mm("sqrt(Width * Width)"), 900.0));
    }

    #[test]
    fn logic_functions_and_comparisons() {
        assert!(tol::eq_len(mm("if(Width > 800mm, 10, 0) * 1mm"), 10.0));
        assert!(tol::eq_len(
            mm("if(Open and not (Width < 600mm), Width, 0mm)"),
            900.0
        ));
        assert!(tol::eq_len(mm("min(Width, Height, 1m)"), 900.0));
        assert!(tol::eq_len(mm("max(Width, Height)"), 2100.0));
        assert!(tol::eq_len(mm("abs(-Width)"), 900.0));
        assert!(tol::eq_len(mm("round(900.4)*1mm"), 900.0));
        assert!(tol::eq_len(mm("roundup(Width / 7)"), 129.0));
        assert!(tol::eq_len(mm("rounddown(Width / 7)"), 128.0));
        let s = ev("sin(Swing)").unwrap().as_dim(Dim::NONE).unwrap();
        assert!(tol::eq_param(s, 1.0));
        assert_eq!(ev("Width = 900mm").unwrap(), FormulaValue::Bool(true));
        assert_eq!(ev("Width <> 900mm").unwrap(), FormulaValue::Bool(false));
        assert_eq!(
            ev("Width >= 900mm or false").unwrap(),
            FormulaValue::Bool(true)
        );
        assert_eq!(
            Formula::parse("[Frame width] + Width").unwrap().names(),
            vec!["Frame width".to_string(), "Width".to_string()]
        );
    }

    #[test]
    fn degenerate_inputs_fail_with_their_codes() {
        let code = |t: &str| ev(t).unwrap_err().code;
        assert_eq!(code(""), SYNTAX);
        assert_eq!(code("Width +"), SYNTAX);
        assert_eq!(code("(Width"), SYNTAX);
        assert_eq!(code("[Width"), SYNTAX);
        assert_eq!(code("Width $ 2"), SYNTAX);
        assert_eq!(code("frob(Width)"), SYNTAX);
        assert_eq!(code("if(Open, 1)"), SYNTAX);
        assert_eq!(code("Width Height"), SYNTAX);
        assert_eq!(code("Depth * 2"), UNKNOWN);
        assert_eq!(code("Width + 30°"), UNITS);
        assert_eq!(code("Width + 2"), UNITS);
        assert_eq!(code("Open + 1"), UNITS);
        assert_eq!(code("if(Width, 1, 2)"), UNITS);
        assert_eq!(code("sin(Width)"), UNITS);
        assert_eq!(code("sqrt(Width)"), UNITS);
        assert_eq!(code("Width / 0"), INVALID);
        assert_eq!(code("Width / (Width - 900mm)"), INVALID);
        assert_eq!(code("sqrt(-4)"), INVALID);
        assert_eq!(code("tan(90°)"), INVALID);
    }

    #[test]
    fn tolerance_edges_compare_lengths_at_vertex_tolerance() {
        // 0.005 mm apart: equal; 0.02 mm apart: different (VERTEX_TOL 0.01).
        assert_eq!(ev("Width = 900.005mm").unwrap(), FormulaValue::Bool(true));
        assert_eq!(ev("Width > 899.995mm").unwrap(), FormulaValue::Bool(false));
        assert_eq!(ev("Width = 900.02mm").unwrap(), FormulaValue::Bool(false));
        assert_eq!(ev("Width < 900.02mm").unwrap(), FormulaValue::Bool(true));
        assert!(tol::eq_len(mm("5km - Width"), 5_000_000.0 - 900.0));
        let a = ev("30° + 0.5 rad").unwrap().as_dim(Dim::ANGLE).unwrap();
        assert!(tol::eq_angle(a, std::f64::consts::PI / 6.0 + 0.5));
        // A constant formula is its own value.
        assert_eq!(
            Formula::parse("2 * 450mm").unwrap().constant(),
            Some(FormulaValue::length(900.0))
        );
        assert_eq!(Formula::parse("Width").unwrap().constant(), None);
    }
}
