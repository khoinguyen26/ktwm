use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!(
        "ktwm {}: tiling is not implemented yet (only the layout engine exists)",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::FAILURE
}
