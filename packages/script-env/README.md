# script-env

## What it gives you

`ScriptEnv`, one small standard-library-only Rust type (crate `script_env`)
that a script reads its environment variables and working directory through,
and starts its tools with. The real program passes `ScriptEnv::process()`,
which is this process's own, unchanged. Unit tests pass `ScriptEnv::given(...)`
or `ScriptEnv::given_in(..., dir)`: a private set of variables (and folder)
that the script and every tool it starts see instead.

Why it exists: Rust runs a crate's unit tests as threads of one process, and
the environment and working directory belong to the whole process. A test that
calls `std::env::set_var` or `set_current_dir` (to put fake tools first on
`PATH`, say) changes them under every other test running at the same time, so
those tests fail now and then.

## When to use it

In a script or CLI whose unit tests need to control what it reads from the
environment, or which tools it finds on `PATH`. Today: Vitruvian Courier's
release scripts (`apps/desktop/vitruvian-courier/app/scripts`).

## When not to use it

- When the code under test reads only one or two variables: take a
  `&dyn Fn(&str) -> Option<String>` lookup instead.
- When only a child process needs the variable: set it on the `Command`
  (`.env`, `.env_remove`).
- In code that must build with plain `rustc` and no other crate, such as
  Vitruvian Code's release scripts, which its standalone mirror compiles that
  way.

## Example

```rust
use script_env::ScriptEnv;

pub fn run(args: &[String]) -> i32 {
    run_with_env(args, &ScriptEnv::process())
}

pub fn run_with_env(args: &[String], env: &ScriptEnv) -> i32 {
    let identity = env.var("SIGN_IDENTITY").unwrap_or_else(|| "-".into());
    let ok = env
        .command("codesign")
        .args(["--sign", &identity, &args[1]])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok { 0 } else { 1 }
}

#[test]
fn signs_with_the_fake_codesign() {
    let path = format!("{}:{}", fake_bin.display(), std::env::var("PATH").unwrap());
    let env = ScriptEnv::given([("PATH", path)]);
    assert_eq!(run_with_env(&args, &env), 0);
}
```

## Depend on it

Add `//packages/script-env:script_env` to the `deps` of the `rust_library`
that holds the script.

## Constraints

- Standard library only.
- A given set is the child's whole environment (`env_clear` and then the set),
  so a test passes `PATH` (usually its fakes first, then the real `PATH`, which
  shell-script fakes need) and anything else its tools read.
- `given_in`'s folder applies to paths the script resolves with
  `ScriptEnv::path` and to the tools it starts; paths handed to the script as
  arguments are used as they are, so tests pass absolute ones.
