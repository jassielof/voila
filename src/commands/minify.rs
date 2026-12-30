use std::fs;
use std::path::Path;

use vivace::{Command, Flag, ParseContext, Positional, ValueHint, VivaceError};

use crate::error::{TerminalUi, VoilaError};
use crate::minifier;

pub fn command() -> Command {
    Command::new("minify")
        .brief("Minify a Typst source file safely using its concrete syntax tree.")
        .description(
            "Parses the input `.typ` file with `typst-syntax`, strips comments, and collapses redundant whitespace while preserving raw blocks, string literals, math spacing, and paragraph breaks.",
        )
        .alias("min")
        .positional(
            Positional::new("input")
                .brief("Path to the .typ file to minify.")
                .completion_hint(ValueHint::FilePath)
                .required(true),
        )
        .flag(
            Flag::string("output")
                .short('o')
                .value_hint("PATH")
                .completion_hint(ValueHint::FilePath)
                .brief("Write minified output to this file instead of stdout."),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let input = ctx
        .positional(0)
        .ok_or_else(|| VivaceError::MissingRequiredPositional("input".to_string()))?;

    let input_path = Path::new(input);
    if !input_path.is_file() {
        return Err(Box::new(VoilaError::with_detail(
            "Input Typst file not found:",
            input,
        )));
    }

    let source = fs::read_to_string(input_path)?;
    let minified = minifier::minify(&source);

    if let Some(out) = ctx.string_flag("output") {
        let out_path = Path::new(out);
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &minified)?;
        TerminalUi::print_success(&format!("Minified '{input}' -> '{out}'"));
    } else {
        print!("{minified}");
        if !minified.ends_with('\n') {
            println!();
        }
    }

    Ok(())
}
