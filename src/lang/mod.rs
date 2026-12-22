//! The Plume script language: parse, evaluate, and turn `--set name=value` overrides into
//! statement edits.

mod builtins;
pub mod interp;
pub mod parse;
mod partops;
pub mod value;

pub use builtins::{NAMES, PALETTES};
pub use interp::{guard_stack, Assets, Interp, RunOpts};
pub use parse::{parse, Error, Stmt};

use std::cell::RefCell;
use std::rc::Rc;

/// Replaces the value of the first top-level `name = ...` for each override. Each override is
/// `name=expr`; several may be joined with ';'.
pub fn apply_sets(stmts: &mut [Stmt], sets: &[String]) -> Result<(), Error> {
    for group in sets {
        for item in split_sets(group) {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let (name, expr) = item.split_once('=').ok_or_else(|| Error::new(format!("--set \"{}\": expected name=value", item)))?;
            let name = name.trim();
            let e = parse::Parser::new(parse::lex(expr).map_err(|e| Error::new(format!("--set {}: {}", name, e.msg)))?)
                .expr()
                .map_err(|e| Error::new(format!("--set {}: {}", name, e.msg)))?;
            let mut found = false;
            for s in stmts.iter_mut() {
                if let Stmt::Assign(n, v, _) = s {
                    if &**n == name {
                        *v = e.clone();
                        found = true;
                        break;
                    }
                }
            }
            if !found {
                let names: Vec<&str> = stmts
                    .iter()
                    .filter_map(|s| match s {
                        Stmt::Assign(n, _, _) => Some(&**n),
                        _ => None,
                    })
                    .collect();
                let hint = value::closest(name, names.iter().copied()).map(|h| format!(" (did you mean '{}'?)", h)).unwrap_or_default();
                return Err(Error::new(format!("--set {}: the script has no top-level '{} = ...'{}", name, name, hint)));
            }
        }
    }
    Ok(())
}

/// Splits "a=1;b=\"x;y\"" at semicolons outside quotes.
fn split_sets(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q: Option<char> = None;
    for c in s.chars() {
        match (q, c) {
            (None, '"' | '\'') => {
                q = Some(c);
                cur.push(c);
            }
            (Some(x), _) if c == x => {
                q = None;
                cur.push(c);
            }
            (None, ';') => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Evaluates one frame of a parsed script.
pub fn eval_frame(stmts: &[Stmt], opts: RunOpts, assets: Rc<RefCell<Assets>>) -> Result<crate::scene::Scene, Error> {
    Interp::new(opts, assets).run(stmts)
}
