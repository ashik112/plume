//! A deep script ends in an error, never in a crash: the threads that run scripts have stacks
//! that hold the language's limits (run::EVAL_STACK), and a guard stops evaluation before any
//! stack runs out (lang::guard_stack).

use plume::lang::{self, Assets, RunOpts};
use std::cell::RefCell;
use std::rc::Rc;

/// A function recursing to the call limit with its body nested `n` deep by `open`/`close`.
fn deep(open: &str, close: &str, n: usize) -> String {
    format!("canvas(50, 50)\ndef f(n) = 0 if n <= 0 else {}(1 + f(n - 1)){}\nx = f(100000)\n", open.repeat(n), close.repeat(n))
}

fn eval_here(src: &str) -> Result<(), String> {
    let stmts = lang::parse(src).map_err(|e| e.to_string())?;
    lang::eval_frame(&stmts, RunOpts::default(), Rc::new(RefCell::new(Assets::default()))).map(|_| ()).map_err(|e| e.to_string())
}

#[test]
fn guard_stops_a_deep_script_before_the_stack_ends() {
    // Nested lists at the deepest the parser takes need about 50 MiB here: far more than 8.
    let src = deep("[", "][0]", 197);
    let stack = 8 << 20;
    let r = std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            lang::guard_stack(stack);
            eval_here(&src)
        })
        .unwrap()
        .join()
        .unwrap();
    let e = r.unwrap_err();
    assert!(e.contains("nested too deeply to run"), "{e}");
}

#[test]
fn the_script_stack_holds_the_language_limits() {
    // The deepest each kind of nesting can go, inside a function at the call limit: the language
    // stops it with its own error, and the guard never has to.
    for (open, close, n) in [("[", "][0]", 197), ("abs(", ")", 197), ("(0 if n < 0 else ", ")", 197), ("sum([v for v in [", "]])", 98)] {
        let src = deep(open, close, n);
        let e = plume::run::on_big_stack(|| eval_here(&src)).unwrap_err();
        assert!(e.contains("recursion too deep (over 160 calls)"), "{open}: {e}");
    }
}
