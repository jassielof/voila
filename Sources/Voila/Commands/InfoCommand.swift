import Foundation
import Vivace

public enum InfoCommand {
    /// The namespace `bundle` installs into when `--namespace` is not given.
    public static let defaultLocalNamespace = "local"

    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "info",
            brief: "Show information from an installed or remote Typst package/template.",
            description: """
                Looks up an already-installed package by name first. A bare name is assumed to be a locally bundled package (`bundle`'s default namespace) and resolves to its newest installed version; `namespace/name` and `namespace/name/version` also work, for any namespace. If none is found, treats the argument as a Git source (URL or alias like gh/user/repo) and clones it to inspect its manifest instead. Prints one block per typst.toml found, including the monorepo path when a repository contains more than one package.
                """
        )

        cmd.setHelpOnEmptyArgs(true)
        try cmd.addPositional(
            Positional(
                name: "package",
                brief: "Installed package (bare name, namespace/name, or namespace/name/version), or a Git URL/alias to inspect remotely.",
                required: true
            )
        )
        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        guard let packageName = ctx.positional(0) else {
            throw VivaceError.missingRequiredPositional
        }

        if try tryPrintInstalledPackageInfo(packageName: packageName) {
            return
        }

        let source: GitSource
        do {
            source = try GitSource.parse(packageName)
        } catch {
            throw VoilaError.failure(
                message: "Invalid Git source URL or alias:",
                detail: packageName
            )
        }

        let tempDir = try Support.createTempDirectory(prefix: "voila-info-git-")
        defer { Support.removeTempDirectory(tempDir) }

        TerminalUI.printLine("Cloning \(source.repoURLForClone)...")
        try Support.cloneRepository(source: source, into: tempDir)

        let searchDir = source.pathInRepo.isEmpty
            ? tempDir
            : TypstPaths.joinPath([tempDir, source.pathInRepo])

        let tomlPaths = try findManifests(in: searchDir)
        if tomlPaths.isEmpty {
            throw VoilaError.failure(
                message: "No typst.toml found in the cloned repository:",
                detail: searchDir
            )
        }

        try printManifests(repoRoot: tempDir, tomlPaths: tomlPaths)
    }

    private static func findManifests(in searchDir: String) throws -> [String] {
        let directToml = TypstPaths.joinPath([searchDir, "typst.toml"])
        if Support.fileExists(directToml) {
            return [directToml]
        }
        return try Support.collectTypstTomlFiles(in: searchDir)
    }

    private static func printManifests(repoRoot: String, tomlPaths: [String]) throws {
        let isMonorepo = tomlPaths.count > 1
        if isMonorepo {
            TerminalUI.printHeading("Multiple packages found in this monorepo:")
            TerminalUI.printLine()
        }

        for (index, tomlPath) in tomlPaths.enumerated() {
            let relDir = Support.relativeParentDir(root: repoRoot, filePath: tomlPath)
            try printPackageInfo(
                fromToml: tomlPath,
                monorepoPath: isMonorepo ? relDir : nil
            )
            if isMonorepo && index + 1 < tomlPaths.count {
                TerminalUI.printLine()
            }
        }
    }

    /// Resolves `packageName` to an installed package directory under `packagesRoot`, or `nil` when it isn't installed.
    public static func resolveInstalledPackageDir(
        packagesRoot: String,
        packageName: String
    ) -> String? {
        let candidate = packageName.contains("/")
            ? packageName
            : "\(defaultLocalNamespace)/\(packageName)"
        return resolvePackageOrVersionDir(packagesRoot: packagesRoot, relative: candidate)
    }

    private static func resolvePackageOrVersionDir(
        packagesRoot: String,
        relative: String
    ) -> String? {
        let parts = relative.split(separator: "/").map(String.init)
        let dirPath = TypstPaths.joinPath([packagesRoot] + parts)

        guard Support.dirExists(dirPath) else { return nil }

        let tomlPath = TypstPaths.joinPath([dirPath, "typst.toml"])
        if Support.fileExists(tomlPath) {
            return dirPath
        }

        return newestVersionDir(in: dirPath)
    }

    private static func newestVersionDir(in packageDir: String) -> String? {
        guard let entries = try? FileManager.default.contentsOfDirectory(atPath: packageDir) else {
            return nil
        }

        var newest: SemanticVersion?
        var newestName: String?

        for entry in entries {
            let entryPath = TypstPaths.joinPath([packageDir, entry])
            guard Support.dirExists(entryPath) else { continue }
            guard let version = SemanticVersion(entry) else { continue }
            if let currentNewest = newest, !(version > currentNewest) { continue }
            newest = version
            newestName = entry
        }

        guard let versionName = newestName else { return nil }
        return TypstPaths.joinPath([packageDir, versionName])
    }

    private static func tryPrintInstalledPackageInfo(packageName: String) throws -> Bool {
        let packagesRoot = try TypstPaths.packageDirectory(for: .data)
        guard let packageDir = resolveInstalledPackageDir(
            packagesRoot: packagesRoot,
            packageName: packageName
        ) else {
            return false
        }

        let tomlPath = TypstPaths.joinPath([packageDir, "typst.toml"])
        if !Support.fileExists(tomlPath) {
            throw VoilaError.failure(
                message: "No typst.toml found in the package directory:",
                detail: packageDir
            )
        }

        try printPackageInfo(fromToml: tomlPath, monorepoPath: nil)
        return true
    }

    private static func printPackageInfo(fromToml tomlPath: String, monorepoPath: String?) throws {
        let parsed = try Support.readPackageFile(at: tomlPath)
        let package = parsed.package ?? PackageSection()

        let name = package.name ?? "<unknown>"
        let version = package.version ?? "<unknown>"
        let authors = (package.authors ?? []).joined(separator: ", ")

        if let path = monorepoPath {
            TerminalUI.printLabel("Monorepo Path", value: path.isEmpty ? "." : path)
        }

        TerminalUI.printLabel("Package", value: name)
        TerminalUI.printLabel("Version", value: version)

        if let description = package.description, !description.isEmpty {
            TerminalUI.printLabel("Description", value: description)
        }
        if !authors.isEmpty {
            TerminalUI.printLabel("Authors", value: authors)
        }

        TerminalUI.printLabel("License", value: package.license ?? "<unknown>")

        if let homepage = package.homepage, !homepage.isEmpty {
            TerminalUI.printLabel("Homepage", value: homepage)
        }
        if let repository = package.repository, !repository.isEmpty {
            TerminalUI.printLabel("Repository", value: repository)
        }
    }
}
