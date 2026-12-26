import Foundation
import Vivace

public enum UninstallCommand {
    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "uninstall",
            brief: "Remove a package from the Typst data directory (local installs).",
            description: """
                Deletes an installed package identified as namespace/name (as shown by `voila list`). Pass --version to remove a single version; otherwise every installed version of the package is removed. Only affects local installs, not the Typst Universe cache.
                """
        )

        try cmd.addPositional(
            Positional(
                name: "package",
                brief: "Installed package as namespace/name (e.g. gh-user/repo).",
                required: true
            )
        )

        try cmd.addFlag(
            String?.self,
            name: "version",
            short: "v",
            brief: "Remove only this version; omit to remove all installed versions."
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        guard let spec = ctx.positional(0) else {
            throw VivaceError.missingRequiredPositional
        }
        let versionOnly = ctx.stringFlag("version")

        guard let slash = spec.firstIndex(of: "/") else {
            throw VoilaError.failure(
                message: "Package must be namespace/name (exactly one slash), got:",
                detail: spec
            )
        }

        let afterSlash = spec.index(after: slash)
        if slash == spec.startIndex || afterSlash >= spec.endIndex || spec[afterSlash...].contains("/") {
            throw VoilaError.failure(
                message: "Package must be namespace/name (exactly one slash), got:",
                detail: spec
            )
        }

        let namespace = String(spec[..<slash])
        let name = String(spec[afterSlash...])

        if namespace.contains("..") || name.contains("..") {
            throw VoilaError.failure(
                message: "Invalid package spec:",
                detail: spec
            )
        }

        let packagesRoot = try TypstPaths.packageDirectory(for: .data)

        if let ver = versionOnly {
            let target = TypstPaths.joinPath([packagesRoot, namespace, name, ver])
            guard Support.dirExists(target) else {
                throw VoilaError.failure(
                    message: "No such installed version:",
                    detail: target
                )
            }
            try FileManager.default.removeItem(atPath: target)
            TerminalUI.printSuccess("Removed version \(ver) of @\(namespace)/\(name).")
            return
        }

        let packageDir = TypstPaths.joinPath([packagesRoot, namespace, name])
        guard Support.dirExists(packageDir) else {
            throw VoilaError.failure(
                message: "Package is not installed:",
                detail: spec
            )
        }

        try FileManager.default.removeItem(atPath: packageDir)
        TerminalUI.printSuccess("Removed all versions of @\(namespace)/\(name).")
    }
}
