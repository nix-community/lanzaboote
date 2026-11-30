use clap::Parser;

use lzbt_systemd::cli::Cli;

fn main() {
    Cli::parse().call(module_path!())
}
