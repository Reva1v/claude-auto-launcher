//! Entry point: every argument goes to the launcher untouched; its result is the exit code.

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // (local) `--launcher-then <program>`: the launcher, then that program in the same console.
    let code = match claude_auto::app::then_program(&args) {
        Some(Ok(program)) => claude_auto::app::run_then(&program),
        Some(Err(e)) => claude_auto::app::refuse_then(&e),
        None => claude_auto::app::run(args),
    };
    std::process::exit(code);
}
