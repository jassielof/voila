use vivace::{Command, ParseContext};

pub fn command() -> Command {
    Command::new("update")
        .brief("Update installed packages.")
        .description(
            "voila does not currently record the Git remote or ref a package was installed from, so it has nothing to diff against. To pick up upstream changes, re-run `voila install` with the same source — it overwrites the matching version in place.",
        )
        .run(run)
}

fn run(_ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("voila does not yet compare installed packages against Git remotes.");
    println!("To refresh a package, run `voila install` again with the same source URL or alias.");
    Ok(())
}
