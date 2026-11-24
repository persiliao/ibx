//! `ibx` — a Docker buildx helper CLI written in Rust.
//!
//! Replaces the original `ibx` zsh function with a single self-contained
//! binary. See <https://github.com/persiliao/ibx>.

mod cli;
mod clock;
mod commands;
mod compose;
mod config;
mod docker;
mod logger;

use anyhow::Result;
use clap::{CommandFactory, Parser};
use cli::{Cli, Commands};

fn main() {
    let cli = Cli::parse();
    logger::set_debug(cli.verbose);

    if let Err(e) = dispatch(cli) {
        // The chain shows the root cause first (anyhow convention).
        eprintln!("[ERROR] {:#}", e);
        std::process::exit(1);
    }
}

fn dispatch(cli: Cli) -> Result<()> {
    match cli.command {
        Some(Commands::Build(args)) => {
            commands::doctor(args.name.as_deref(), args.tag.first().map(String::as_str))?;
            commands::build(&args)
        }
        Some(Commands::Push(args)) => {
            commands::doctor(args.name.as_deref(), args.tag.first().map(String::as_str))?;
            commands::push(&args)
        }
        Some(Commands::Tar(args)) => {
            commands::doctor(
                args.build.name.as_deref(),
                args.build.tag.first().map(String::as_str),
            )?;
            commands::tar(&args)
        }
        Some(Commands::Test(args)) => {
            commands::doctor(
                args.build.name.as_deref(),
                args.build.tag.first().map(String::as_str),
            )?;
            commands::test(&args)
        }
        Some(Commands::Run(args)) => {
            commands::doctor(
                args.build.name.as_deref(),
                args.build.tag.first().map(String::as_str),
            )?;
            commands::run(&args)
        }
        Some(Commands::Pull) => commands::pull(),
        Some(Commands::Clean) => commands::clean(),
        Some(Commands::Prune(args)) => commands::prune(&args),
        // Options written before the subcommand are inherited by it, so
        // `ibx builder --cache-max 8GB rebuild` behaves like the same command
        // with the option after the subcommand.
        Some(Commands::Builder(cmd)) => match &cmd.command {
            Some(cli::BuilderSubcommand::Rebuild(args)) => {
                commands::rebuild(&args.merged_with(&cmd.args))
            }
            Some(cli::BuilderSubcommand::Create(args)) => {
                commands::builder(&args.merged_with(&cmd.args))
            }
            None => commands::builder(&cmd.args),
        },
        Some(Commands::Inspect) => commands::inspect(),
        Some(Commands::Ls) => commands::ls(),
        Some(Commands::Bake(args)) => commands::bake(&args),
        Some(Commands::Promote(args)) => commands::promote(&args),
        Some(Commands::Scan(args)) => commands::scan(&args),
        Some(Commands::Init(args)) => commands::init(&args),
        Some(Commands::Doctor) => commands::doctor(None, None),
        Some(Commands::Config(cmd)) => commands::config(&cmd),
        Some(Commands::Completions(args)) => commands::completions(&args),
        Some(Commands::Compose(cmd)) => match &cmd.command {
            Some(cli::ComposeSubcommand::Init(args)) => compose::init(&args.merged_with(&cmd.args)),
            Some(cli::ComposeSubcommand::Up(args)) => compose::up(&args.merged_with(&cmd.args)),
            Some(cli::ComposeSubcommand::Down(args)) => compose::down(&args.merged_with(&cmd.args)),
            None => compose::up(&cmd.args),
        },
        None => {
            Cli::command()
                .print_long_help()
                .map_err(|e| anyhow::anyhow!(e))?;
            println!();
            Ok(())
        }
    }
}
