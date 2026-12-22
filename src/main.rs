use clap::Parser;
use owo_colors::OwoColorize;
use rbxtest::cli::{Cli, Command};
use rbxtest::{bench, doctor, mcp, mutate, runner, tui};
use std::process::ExitCode;

/// True when printing failed because the reader went away, as in `rbxtest | head`.
fn is_closed_pipe(panic_message: &str) -> bool {
    // ERROR_BROKEN_PIPE and ERROR_NO_DATA on Windows, EPIPE elsewhere.
    let codes: &[&str] = if cfg!(windows) {
        &["(os error 109)", "(os error 232)"]
    } else {
        &["(os error 32)"]
    };
    panic_message.contains("failed printing to")
        && codes.iter().any(|code| panic_message.contains(code))
}

fn main() -> ExitCode {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if is_closed_pipe(&info.to_string()) {
            std::process::exit(0);
        }
        default_hook(info);
    }));

    let cli = Cli::parse();

    let result = match cli.command {
        Some(Command::Run(args)) => runner::execute_run(&args),
        Some(Command::Ui(args)) => tui::run_tui(&args),
        Some(Command::Bench(args)) => bench::execute_bench(&args),
        Some(Command::Mutate(args)) => mutate::execute_mutate(&args),
        Some(Command::Mcp(args)) => mcp::run_mcp_server(&args).map(|()| true),
        Some(Command::Doctor(args)) => doctor::execute_doctor(&args),
        Some(Command::Completions(args)) => doctor::execute_completions(&args).map(|()| true),
        Some(Command::Init(args)) => runner::execute_init(&args).map(|()| true),
        None => runner::execute_run(&cli.run),
    };

    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("{} {err:#}", "error:".red().bold());
            ExitCode::FAILURE
        }
    }
}
