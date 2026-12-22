# Missed: compiler transport path

**Measured:** first owned job j261222130510785-3698773-0 reached admission after
shared memory waiting, then127: `rustup: command not found`. No Rust compilation
or test ran; retain build-test.log and exclude it from passing evidence.

**Assumed:** a bare rustup was on the trs job PATH. The shell also has no bare
rustup; /run/current-system/sw/bin/rustc is1.95.0. The canonical recorded Prusti
launcher explicitly prepends its Nix-store rustup path and selects nightly.

**Question that would catch it:** what executable does this transport resolve?
Use that exact existing launcher path for compilation; do not install, repair or
replace tools. The command still selects nightly2026-08-15. Retest under trs.
