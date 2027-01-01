pub mod amalgamator;
pub mod commands;
pub mod error;
pub mod git_source;
pub mod manifest;
pub mod minifier;
pub mod support;
pub mod typst_paths;
pub mod version;

use vivace::{App, AppOptions};

/// Builds the configured `voila` CLI application.
pub fn make_app() -> App {
    let mut app = App::new(
        AppOptions::new("voila")
            .display_name("Voila")
            .tagline("A CLI for managing and bundling Typst packages")
            .brief("Install, bundle, and manage Typst packages and templates.")
            .description(
                "voila resolves packages from Git (GitHub, GitLab, Bitbucket, or a full URL), validates them against their typst.toml manifest, and installs them into Typst's local package data directory so they can be imported by namespace.",
            ),
    );

    let root = app.root_mut();
    root.set_help_on_empty_args(true);

    root.add_subcommand(commands::amalgamate::command());
    root.add_subcommand(commands::bundle::command());
    root.add_subcommand(commands::info::command());
    root.add_subcommand(commands::install::command());
    root.add_subcommand(commands::list::command());
    root.add_subcommand(commands::minify::command());
    root.add_subcommand(commands::update::command());
    root.add_subcommand(commands::uninstall::command());

    app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_bundle_defaults() {
        let mut app = make_app();
        let ctx = app.parse_from(&["bundle"]).unwrap();
        assert!(!ctx.help_requested);
        assert_eq!(ctx.positional(0), None);
        assert_eq!(ctx.string_flag("namespace"), Some("local"));
    }
}
