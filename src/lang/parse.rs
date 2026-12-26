//! Lexer and parser for Plume scripts.
//!
//! ```text
//! name = shape(...) | op(...) | ...     a line starting with | continues the one before
//! def f(a, b=2) = expr                  x if c else y      [e for i in range(n) if c]
//! ```

use std::fmt;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl fmt::Display for Pos {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "line {} col {}", self.line, self.col)
    }
}

/// An error tied to a place in the script.
#[derive(Clone, Debug)]
pub struct Error {
    pub pos: Option<Pos>,
    pub msg: String,
}

impl Error {
    pub fn at(pos: Pos, msg: impl Into<String>) -> Error {
        Error { pos: Some(pos), msg: msg.into() }
    }
    pub fn new(msg: impl Into<String>) -> Error {
        Error { pos: None, msg: msg.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.pos {
            Some(p) => write!(f, "{}: {}", p, self.msg),
            None => write!(f, "{}", self.msg),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(Rc<str>),
    Name(Rc<str>),
    Sym(&'static str),
    Newline,
    Eof,
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Tok::Num(n) => write!(f, "number {}", n),
            Tok::Str(s) => write!(f, "string \"{}\"", s),
            Tok::Name(s) => write!(f, "'{}'", s),
            Tok::Sym(s) => write!(f, "'{}'", s),
            Tok::Newline => write!(f, "end of line"),
            Tok::Eof => write!(f, "end of script"),
        }
    }
}

const SYMS: [&str; 28] = [
    "**", "//", "==", "!=", "<=", ">=", "+", "-", "*", "/", "%", "(", ")", "[", "]", ",", "=", "<", ">", "|", ":", ".", "{", "}", ";", "!", "&", "@",
];

pub fn lex(src: &str) -> Result<Vec<(Tok, Pos)>, Error> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut col) = (0usize, 1u32, 1u32);
    let mut depth: Vec<(char, Pos)> = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        let pos = Pos { line, col };
        if c == '\n' {
            // Newlines inside brackets do not end a statement.
            if depth.is_empty() {
                out.push((Tok::Newline, pos));
            }
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        if c == '\\' && chars.get(i + 1) == Some(&'\n') {
            i += 2;
            line += 1;
            col = 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let s = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '_') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                if i < chars.len() && chars[i].is_ascii_digit() {
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = save;
                }
            }
            let text: String = chars[s..i].iter().filter(|&&c| c != '_').collect();
            let v: f64 = text.parse().map_err(|_| Error::at(pos, format!("bad number '{}'", text)))?;
            out.push((Tok::Num(v), pos));
            col += (i - s) as u32;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let s = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let w: String = chars[s..i].iter().collect();
            out.push((Tok::Name(w.into()), pos));
            col += (i - s) as u32;
            continue;
        }
        if c == '"' || c == '\'' {
            let q = c;
            let mut s = String::new();
            i += 1;
            col += 1;
            loop {
                match chars.get(i) {
                    None | Some('\n') => return Err(Error::at(pos, "unterminated string")),
                    Some(&ch) if ch == q => {
                        i += 1;
                        col += 1;
                        break;
                    }
                    Some('\\') => {
                        let e = chars.get(i + 1).copied().unwrap_or('\\');
                        s.push(match e {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        i += 2;
                        col += 2;
                    }
                    Some(&ch) => {
                        s.push(ch);
                        i += 1;
                        col += 1;
                    }
                }
            }
            out.push((Tok::Str(s.into()), pos));
            continue;
        }
        let rest: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        let sym = SYMS.iter().find(|s| rest.starts_with(**s));
        match sym {
            Some(&s) => {
                match s {
                    "(" | "[" | "{" => depth.push((s.chars().next().unwrap_or('('), pos)),
                    ")" | "]" | "}" => {
                        let want = match s {
                            ")" => '(',
                            "]" => '[',
                            _ => '{',
                        };
                        match depth.pop() {
                            Some((o, _)) if o == want => {}
                            Some((o, p)) => {
                                return Err(Error::at(pos, format!("'{}' does not match the '{}' at {}", s, o, p)));
                            }
                            None => return Err(Error::at(pos, format!("unexpected '{}'", s))),
                        }
                    }
                    _ => {}
                }
                out.push((Tok::Sym(s), pos));
                i += s.len();
                col += s.len() as u32;
            }
            None => return Err(Error::at(pos, format!("unexpected character '{}'", c))),
        }
    }
    if let Some((o, p)) = depth.pop() {
        let close = match o {
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        return Err(Error::at(Pos { line, col }, format!("missing '{}' for the '{}' at {}", close, o, p)));
    }
    out.push((Tok::Newline, Pos { line, col }));
    out.push((Tok::Eof, Pos { line, col }));
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<Rc<str>>,
    pub value: Expr,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub enum Clause {
    For(Target, Expr),
    If(Expr),
}

/// What a loop fills: a name, or several to unpack into, as in `for i, (x, y) in`.
#[derive(Clone, Debug)]
pub enum Target {
    Name(Rc<str>),
    Several(Vec<Target>),
}

#[derive(Clone, Debug)]
pub enum Expr {
    Num(f64),
    Str(Rc<str>),
    Bool(bool),
    Name(Rc<str>, Pos),
    List(Vec<Expr>),
    Call(Rc<str>, Vec<Arg>, Pos),
    /// `base | name(args)`
    Pipe(Box<Expr>, Rc<str>, Vec<Arg>, Pos),
    Bin(&'static str, Box<Expr>, Box<Expr>, Pos),
    Neg(Box<Expr>, Pos),
    Not(Box<Expr>, Pos),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>, Pos),
    /// xs[from:to:step], each part optional.
    Slice(Box<Expr>, [Option<Box<Expr>>; 3], Pos),
    Comp(Box<Expr>, Vec<Clause>, Pos),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Rc<str>,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Assign(Rc<str>, Expr, Pos),
    Def(Rc<str>, Rc<Vec<Param>>, Rc<Expr>, Pos),
    Expr(Expr, Pos),
}

pub struct Parser {
    toks: Vec<(Tok, Pos)>,
    i: usize,
    depth: u32,
}

const MAX_DEPTH: u32 = 200;
const KEYWORDS: [&str; 10] = ["def", "if", "else", "for", "in", "and", "or", "not", "true", "false"];

impl Parser {
    pub fn new(toks: Vec<(Tok, Pos)>) -> Parser {
        Parser { toks, i: 0, depth: 0 }
    }
    fn peek(&self) -> &Tok {
        &self.toks[self.i.min(self.toks.len() - 1)].0
    }
    fn peek_at(&self, k: usize) -> &Tok {
        &self.toks[(self.i + k).min(self.toks.len() - 1)].0
    }
    fn pos(&self) -> Pos {
        self.toks[self.i.min(self.toks.len() - 1)].1
    }
    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.i < self.toks.len() - 1 {
            self.i += 1;
        }
        t
    }
    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Tok::Sym(x) if *x == s)
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Name(x) if &**x == w)
    }
    fn expect(&mut self, s: &'static str) -> Result<(), Error> {
        if self.is_sym(s) {
            self.next();
            Ok(())
        } else {
            Err(Error::at(self.pos(), format!("expected '{}', found {}", s, self.peek())))
        }
    }
    fn skip_newlines(&mut self) {
        while *self.peek() == Tok::Newline {
            self.next();
        }
    }
    /// A newline followed by a line starting with `|` continues the expression.
    fn continues_with_pipe(&self) -> bool {
        let mut k = 0;
        while *self.peek_at(k) == Tok::Newline {
            k += 1;
        }
        k > 0 && matches!(self.peek_at(k), Tok::Sym("|"))
    }
    fn name(&mut self, what: &str) -> Result<Rc<str>, Error> {
        match self.next() {
            Tok::Name(n) if !KEYWORDS.contains(&&*n) => Ok(n),
            t => Err(Error::at(self.toks[self.i.saturating_sub(1)].1, format!("expected {}, found {}", what, t))),
        }
    }

    /// What a loop fills: `x`, `i, p`, `(x, y)` or `i, (x, y)`.
    fn targets(&mut self) -> Result<Target, Error> {
        let mut all = Vec::new();
        loop {
            all.push(if self.is_sym("(") {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(Error::at(self.pos(), "expression nested too deeply"));
                }
                self.next();
                let t = self.targets()?;
                self.expect(")")?;
                self.depth -= 1;
                t
            } else {
                Target::Name(self.name("a loop variable")?)
            });
            if !self.is_sym(",") {
                break;
            }
            self.next();
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Target::Several(all) })
    }

    pub fn program(&mut self) -> Result<Vec<Stmt>, Error> {
        let mut out = Vec::new();
        loop {
            self.skip_newlines();
            if *self.peek() == Tok::Eof {
                break;
            }
            out.push(self.stmt()?);
            match self.peek() {
                Tok::Newline | Tok::Eof => {}
                Tok::Sym(";") => {
                    self.next();
                }
                t => return Err(Error::at(self.pos(), format!("unexpected {} after the statement", t))),
            }
        }
        Ok(out)
    }

    fn stmt(&mut self) -> Result<Stmt, Error> {
        let pos = self.pos();
        if self.is_word("def") {
            self.next();
            let name = self.name("a function name after def")?;
            self.expect("(")?;
            let mut params = Vec::new();
            while !self.is_sym(")") {
                let p = self.name("a parameter name")?;
                let default = if self.is_sym("=") {
                    self.next();
                    Some(self.expr()?)
                } else {
                    None
                };
                params.push(Param { name: p, default });
                if !self.is_sym(")") {
                    self.expect(",")?;
                }
            }
            self.expect(")")?;
            if !self.is_sym("=") {
                return Err(Error::at(self.pos(), format!("expected '=' and the body after def {}(...), found {}", name, self.peek())));
            }
            self.next();
            let body = self.expr()?;
            return Ok(Stmt::Def(name, Rc::new(params), Rc::new(body), pos));
        }
        if let (Tok::Name(n), Tok::Sym("=")) = (self.peek().clone(), self.peek_at(1).clone()) {
            if KEYWORDS.contains(&&*n) {
                return Err(Error::at(pos, format!("'{}' is a keyword and cannot be a name", n)));
            }
            self.next();
            self.next();
            let e = self.expr()?;
            return Ok(Stmt::Assign(n, e, pos));
        }
        let e = self.expr()?;
        Ok(Stmt::Expr(e, pos))
    }

    pub fn expr(&mut self) -> Result<Expr, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Error::at(self.pos(), "expression nested too deeply"));
        }
        let r = self.pipe();
        self.depth -= 1;
        r
    }

    fn pipe(&mut self) -> Result<Expr, Error> {
        let mut e = self.cond()?;
        loop {
            if self.continues_with_pipe() {
                self.skip_newlines();
            }
            if !self.is_sym("|") {
                break;
            }
            self.next();
            let pos = self.pos();
            let name = match self.next() {
                Tok::Name(n) if !KEYWORDS.contains(&&*n) => n,
                t => return Err(Error::at(pos, format!("expected an operation after '|', found {}", t))),
            };
            let args = if self.is_sym("(") { self.args()? } else { Vec::new() };
            e = Expr::Pipe(Box::new(e), name, args, pos);
        }
        Ok(e)
    }

    fn cond(&mut self) -> Result<Expr, Error> {
        let e = self.or()?;
        if self.is_word("if") {
            self.next();
            let c = self.or()?;
            if !self.is_word("else") {
                return Err(Error::at(self.pos(), format!("expected 'else' in 'a if c else b', found {}", self.peek())));
            }
            self.next();
            let b = self.cond()?;
            return Ok(Expr::Cond(Box::new(c), Box::new(e), Box::new(b)));
        }
        Ok(e)
    }

    fn or(&mut self) -> Result<Expr, Error> {
        let mut e = self.and()?;
        while self.is_word("or") {
            let pos = self.pos();
            self.next();
            let b = self.and()?;
            e = Expr::Bin("or", Box::new(e), Box::new(b), pos);
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, Error> {
        let mut e = self.not()?;
        while self.is_word("and") {
            let pos = self.pos();
            self.next();
            let b = self.not()?;
            e = Expr::Bin("and", Box::new(e), Box::new(b), pos);
        }
        Ok(e)
    }

    fn not(&mut self) -> Result<Expr, Error> {
        if self.is_word("not") {
            let pos = self.pos();
            self.next();
            let e = self.not()?;
            return Ok(Expr::Not(Box::new(e), pos));
        }
        self.cmp()
    }

    fn cmp(&mut self) -> Result<Expr, Error> {
        let mut e = self.add()?;
        loop {
            let op = match self.peek() {
                Tok::Sym(s) if ["==", "!=", "<", "<=", ">", ">="].contains(s) => *s,
                Tok::Name(n) if &**n == "in" => "in",
                _ => break,
            };
            let pos = self.pos();
            self.next();
            let b = self.add()?;
            e = Expr::Bin(op, Box::new(e), Box::new(b), pos);
        }
        Ok(e)
    }

    fn add(&mut self) -> Result<Expr, Error> {
        let mut e = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Sym(s) if *s == "+" || *s == "-" => *s,
                _ => break,
            };
            let pos = self.pos();
            self.next();
            let b = self.mul()?;
            e = Expr::Bin(op, Box::new(e), Box::new(b), pos);
        }
        Ok(e)
    }

    fn mul(&mut self) -> Result<Expr, Error> {
        let mut e = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Sym(s) if ["*", "/", "//", "%"].contains(s) => *s,
                _ => break,
            };
            let pos = self.pos();
            self.next();
            let b = self.unary()?;
            e = Expr::Bin(op, Box::new(e), Box::new(b), pos);
        }
        Ok(e)
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        let pos = self.pos();
        if self.is_sym("-") {
            self.next();
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err(Error::at(pos, "expression nested too deeply"));
            }
            let e = self.unary();
            self.depth -= 1;
            return Ok(Expr::Neg(Box::new(e?), pos));
        }
        if self.is_sym("+") {
            self.next();
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, Error> {
        let e = self.postfix()?;
        if self.is_sym("**") {
            let pos = self.pos();
            self.next();
            let b = self.unary()?;
            return Ok(Expr::Bin("**", Box::new(e), Box::new(b), pos));
        }
        Ok(e)
    }

    fn postfix(&mut self) -> Result<Expr, Error> {
        let mut e = self.atom()?;
        while self.is_sym("[") {
            let pos = self.pos();
            self.next();
            let mut at: [Option<Box<Expr>>; 3] = [None, None, None];
            let mut k = 0;
            loop {
                if !self.is_sym(":") && !self.is_sym("]") {
                    at[k] = Some(Box::new(self.expr()?));
                }
                if k == 2 || !self.is_sym(":") {
                    break;
                }
                self.next();
                k += 1;
            }
            if k == 0 && at[0].is_none() {
                at[0] = Some(Box::new(self.expr()?));
            }
            self.expect("]")?;
            e = match (k, at) {
                (0, [Some(i), ..]) => Expr::Index(Box::new(e), i, pos),
                (_, at) => Expr::Slice(Box::new(e), at, pos),
            };
        }
        Ok(e)
    }

    fn args(&mut self) -> Result<Vec<Arg>, Error> {
        self.expect("(")?;
        let mut args: Vec<Arg> = Vec::new();
        while !self.is_sym(")") {
            let pos = self.pos();
            let named = matches!((self.peek(), self.peek_at(1)), (Tok::Name(_), Tok::Sym("=")));
            if named {
                let n = self.name("an argument name")?;
                self.next();
                let v = self.expr()?;
                args.push(Arg { name: Some(n), value: v, pos });
            } else {
                if args.iter().any(|a| a.name.is_some()) {
                    return Err(Error::at(pos, "a positional argument cannot follow a named one"));
                }
                let v = self.expr()?;
                args.push(Arg { name: None, value: v, pos });
            }
            if !self.is_sym(")") {
                if !self.is_sym(",") {
                    return Err(Error::at(self.pos(), format!("expected ',' or ')' in the call, found {}", self.peek())));
                }
                self.next();
            }
        }
        self.next();
        Ok(args)
    }

    fn atom(&mut self) -> Result<Expr, Error> {
        let pos = self.pos();
        match self.next() {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Name(n) => match &*n {
                "true" | "True" => Ok(Expr::Bool(true)),
                "false" | "False" => Ok(Expr::Bool(false)),
                w if KEYWORDS.contains(&w) => Err(Error::at(pos, format!("unexpected '{}'", w))),
                _ => {
                    if self.is_sym("(") {
                        let args = self.args()?;
                        Ok(Expr::Call(n, args, pos))
                    } else {
                        Ok(Expr::Name(n, pos))
                    }
                }
            },
            Tok::Sym("(") => {
                if self.is_sym(")") {
                    self.next();
                    return Ok(Expr::List(Vec::new()));
                }
                let first = self.expr()?;
                if self.is_sym(")") {
                    self.next();
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.is_sym(",") {
                    self.next();
                    if self.is_sym(")") {
                        break;
                    }
                    items.push(self.expr()?);
                }
                self.expect(")")?;
                Ok(Expr::List(items))
            }
            Tok::Sym("[") => {
                if self.is_sym("]") {
                    self.next();
                    return Ok(Expr::List(Vec::new()));
                }
                let first = self.expr()?;
                if self.is_word("for") {
                    let mut clauses = Vec::new();
                    while self.is_word("for") || self.is_word("if") {
                        if self.is_word("for") {
                            self.next();
                            let vars = self.targets()?;
                            if !self.is_word("in") {
                                return Err(Error::at(self.pos(), format!("expected 'in', found {}", self.peek())));
                            }
                            self.next();
                            let it = self.or()?;
                            clauses.push(Clause::For(vars, it));
                        } else {
                            self.next();
                            let c = self.or()?;
                            clauses.push(Clause::If(c));
                        }
                    }
                    self.expect("]")?;
                    return Ok(Expr::Comp(Box::new(first), clauses, pos));
                }
                let mut items = vec![first];
                while self.is_sym(",") {
                    self.next();
                    if self.is_sym("]") {
                        break;
                    }
                    items.push(self.expr()?);
                }
                self.expect("]")?;
                Ok(Expr::List(items))
            }
            t => Err(Error::at(pos, format!("unexpected {}", t))),
        }
    }
}

pub fn parse(src: &str) -> Result<Vec<Stmt>, Error> {
    Parser::new(lex(src)?).program()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_scene() {
        let src = "_r = 10\ndef f(a, b=2) = a * b\nsun = circle(_r) | fill(\"gold\")\n  | move(1, 2)\nxs = [i * 2 for i in range(3) if i > 0]\ncanvas(100, 100)\n";
        let p = parse(src).unwrap();
        assert_eq!(p.len(), 5);
    }

    #[test]
    fn errors_have_positions() {
        let e = parse("a = (1, 2").unwrap_err();
        assert!(e.to_string().contains("missing ')'"), "{}", e);
        let e = parse("a = 1 +").unwrap_err();
        assert!(e.to_string().starts_with("line 1"), "{}", e);
        let e = parse("a = circle(1) |").unwrap_err();
        assert!(e.to_string().contains("expected an operation"), "{}", e);
    }
}
