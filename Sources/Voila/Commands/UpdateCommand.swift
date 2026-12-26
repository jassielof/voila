import Vivace

public enum UpdateCommand {
    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "update",
            brief: "Update installed packages.",
            description: """
                voila does not currently record the Git remote or ref a package was installed from, so it has nothing to diff against. To pick up upstream changes, re-run `voila install` with the same source — it overwrites the matching version in place.
                """
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        TerminalUI.printLine("voila does not yet compare installed packages against Git remotes.")
        TerminalUI.printLine(
            "To refresh a package, run `voila install` again with the same source URL or alias."
        )
    }
}
