import Foundation
import Vivace

public enum MinifyCommand {
    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "minify",
            brief: "Minify a Typst source file safely using its concrete syntax tree.",
            description: """
                Parses the input `.typ` file with `typst-syntax`, strips comments, and collapses redundant whitespace while preserving raw blocks, string literals, math spacing, and paragraph breaks.
                """
        )
        cmd.addAlias("min")

        try cmd.addPositional(
            Positional(
                name: "input",
                brief: "Path to the .typ file to minify.",
                required: true
            )
        )

        try cmd.addFlag(
            String?.self,
            name: "output",
            short: "o",
            brief: "Write minified output to this file instead of stdout.",
            valueHint: "PATH"
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        guard let inputPath = ctx.positional(0) else {
            throw VivaceError.missingRequiredPositional
        }
        guard Support.fileExists(inputPath) else {
            throw VoilaError.failure(message: "Input Typst file not found:", detail: inputPath)
        }

        let source = try String(contentsOfFile: inputPath, encoding: .utf8)
        let minified = try Minifier.minify(source)

        if let outputPath = ctx.stringFlag("output") {
            let parent = URL(fileURLWithPath: outputPath).deletingLastPathComponent().path
            if !parent.isEmpty {
                try FileManager.default.createDirectory(
                    atPath: parent,
                    withIntermediateDirectories: true
                )
            }
            try minified.write(toFile: outputPath, atomically: true, encoding: .utf8)
            TerminalUI.printSuccess("Minified '\(inputPath)' -> '\(outputPath)'")
        } else {
            TerminalUI.writeStdout(minified)
            if !minified.hasSuffix("\n") {
                TerminalUI.writeStdout("\n")
            }
        }
    }
}
