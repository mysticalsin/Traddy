//! Answers request envelopes from standard input with the native build of the very code that runs in the browser,
//! so a test can compare the two byte for byte. Each line is `<time in ms> <envelope>`; each answer is one line.
use std::io::{BufRead, Write};
use traddy_wasm::{Answer, Engine};

fn main() -> std::io::Result<()> {
    let mut engine = Engine::new("");
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let Some((now, request)) = line.split_once(' ') else { continue };
        match engine.call(now.parse().unwrap_or(0), request) {
            Answer::Done(a) => writeln!(out, "{a}")?,
            Answer::Needs(keys) => writeln!(out, "needs {keys:?}")?,
        }
        writeln!(out, "{}", engine.drain())?;
    }
    Ok(())
}
