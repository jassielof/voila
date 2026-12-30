use std::fs;
use std::path::{Path, PathBuf};

use vivace::{Command, Flag, ParseContext, Positional, ValueHint, VivaceError};

use crate::amalgamator::{self, AmalgamateOptions};
use crate::error::TerminalUi;
use crate::minifier;

pub fn command() -> Command {
    Command::new("amalgamate")
        .brief("Combine a multi-file Typst project into a single self-contained .typ file.")
        .description(
            "Recursively inlines local `#include` directives, hoists local `#import` modules once into scoped module dictionaries to avoid duplicate declarations, and embeds static assets (images, bibliographies, JSON, YAML, CSV, TOML, XML, CBOR, and `read` files) as UTF-8 or Z85 bytes.\n\nNamespaced package imports (such as `@preview/...` or `@local/...`) are always preserved untouched.",
        )
        .alias("amalg")
        .positional(
            Positional::new("entry")
                .brief("Path to the entry .typ file.")
                .completion_hint(ValueHint::FilePath)
                .required(true),
        )
        .flag(
            Flag::string("output")
                .short('o')
                .value_hint("PATH")
                .completion_hint(ValueHint::FilePath)
                .brief("Write amalgamated output to this file instead of stdout."),
        )
        .flag(
            Flag::string("root")
                .value_hint("DIR")
                .completion_hint(ValueHint::DirPath)
                .brief("Project root used to resolve leading-slash paths. Defaults to the entry file's directory."),
        )
        .flag(
            Flag::bool("assets")
                .negatable(true)
                .default_bool(true)
                .brief("Embed static assets (images, bibliographies, data files)."),
        )
        .flag(
            Flag::bool("minify")
                .short('m')
                .default_bool(false)
                .brief("Also minify the amalgamated output."),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let entry = ctx
        .positional(0)
        .ok_or_else(|| VivaceError::MissingRequiredPositional("entry".to_string()))?;

    let output_path = ctx.string_flag("output");
    let root_dir = ctx.string_flag("root").map(PathBuf::from);
    let embed_assets = ctx.bool_flag("assets").unwrap_or(true);
    let should_minify = ctx.bool_flag("minify").unwrap_or(false);

    let mut result = amalgamator::amalgamate(
        Path::new(entry),
        AmalgamateOptions {
            root_dir,
            embed_assets,
        },
    )?;

    if should_minify {
        result = minifier::minify(&result);
    }

    if let Some(out) = output_path {
        let out_path = Path::new(out);
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &result)?;
        TerminalUi::print_success(&format!("Amalgamated '{entry}' -> '{out}'"));
    } else {
        print!("{result}");
        if !result.ends_with('\n') {
            println!();
        }
    }

    Ok(())
}
