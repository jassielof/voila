import Foundation
import Vivace

public enum AmalgamateCommand {
    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "amalgamate",
            brief: "Combine a multi-file Typst project into a single self-contained .typ file.",
            description: """
                Recursively inlines local `#include` directives, hoists local `#import` modules once into scoped module dictionaries to avoid duplicate declarations, and embeds static assets (images, bibliographies, JSON, YAML, CSV, TOML, XML, CBOR, and `read` files) as UTF-8 or Base64 bytes.

                Namespaced package imports (such as `@preview/...` or `@local/...`) are always preserved untouched.
                """
        )
        cmd.addAlias("amalg")

        try cmd.addPositional(
            Positional(
                name: "entry",
                brief: "Path to the entry .typ file.",
                required: true
            )
        )

        try cmd.addFlag(
            String?.self,
            name: "output",
            short: "o",
            brief: "Write amalgamated output to this file instead of stdout.",
            valueHint: "PATH"
        )

        try cmd.addFlag(
            String?.self,
            name: "root",
            brief: "Project root used to resolve leading-slash paths. Defaults to the entry file's directory.",
            valueHint: "DIR"
        )

        try cmd.addFlag(
            Bool.self,
            name: "assets",
            brief: "Embed static assets (images, bibliographies, data files).",
            negatable: true,
            default: true
        )

        try cmd.addFlag(
            Bool.self,
            name: "minify",
            short: "m",
            brief: "Also minify the amalgamated output.",
            default: false
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        guard let entry = ctx.positional(0) else {
            throw VivaceError.missingRequiredPositional
        }

        let outputPath = ctx.stringFlag("output")
        let rootDir = ctx.stringFlag("root")
        let embedAssets = ctx.boolFlag("assets") ?? true
        let shouldMinify = ctx.boolFlag("minify") ?? false

        var result = try Amalgamator.amalgamate(
            entryFile: entry,
            options: AmalgamateOptions(rootDir: rootDir, embedAssets: embedAssets)
        )

        if shouldMinify {
            result = try Minifier.minify(result)
        }

        if let outputPath {
            let parent = URL(fileURLWithPath: outputPath).deletingLastPathComponent().path
            if !parent.isEmpty {
                try FileManager.default.createDirectory(
                    atPath: parent,
                    withIntermediateDirectories: true
                )
            }
            try result.write(toFile: outputPath, atomically: true, encoding: .utf8)
            TerminalUI.printSuccess("Amalgamated '\(entry)' -> '\(outputPath)'")
        } else {
            TerminalUI.writeStdout(result)
            if !result.hasSuffix("\n") {
                TerminalUI.writeStdout("\n")
            }
        }
    }
}
