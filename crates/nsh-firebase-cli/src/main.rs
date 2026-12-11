mod android;
mod app;
mod apple;
mod check;
mod config;
mod download;
mod features;
mod flags;
mod kotlin;
mod setup;
mod symbols;
mod web;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "nsh-firebase",
    version,
    about = "Sets up Firebase in a Native Shell app"
)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Writes the app's Firebase settings and fetches the native SDKs")]
    Setup(setup::Arguments),
    #[command(about = "Reports what the app still needs, and fails when it needs anything")]
    Check(check::Arguments),
    #[command(about = "Uploads the symbols Crashlytics needs to read a native stack trace")]
    UploadSymbols(symbols::Arguments),
}

fn main() -> anyhow::Result<()> {
    match Arguments::parse().command {
        Command::Setup(arguments) => setup::run(&arguments),
        Command::Check(arguments) => check::run(&arguments),
        Command::UploadSymbols(arguments) => symbols::run(&arguments),
    }
}
