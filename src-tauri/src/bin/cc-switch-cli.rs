//! Headless command-line entry point (FEAT-13). See `cc_switch_lib::cli`.

fn main() {
    std::process::exit(cc_switch_lib::cli::run(std::env::args().collect()));
}
