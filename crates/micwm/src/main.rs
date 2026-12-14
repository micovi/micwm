//! The `micwm` binary: daemon and command line client in one.

use std::process::ExitCode;

fn main() -> ExitCode {
    micwm::cli::main(micwm::wiring::seams())
}
