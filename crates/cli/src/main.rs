mod cli;

use std::process;

use clap::Parser;

use cli::ctx::Ctx;
use cli::op::Op;
use cli::ui;
use cli::Cli;

fn main() {
    let cli = Cli::parse();
    ui::set_plain(cli.plain);

    let ctx = match Ctx::load(&cli) {
        Ok(ctx) => ctx,
        Err(e) => {
            ui::print_error(&e);
            process::exit(1);
        }
    };

    match cli.command.run(&ctx) {
        Ok(output) => {
            let s = output.to_string();
            if !s.is_empty() {
                println!("{s}");
            }
        }
        Err(e) => {
            ui::print_error(&e);
            process::exit(1);
        }
    }
}
