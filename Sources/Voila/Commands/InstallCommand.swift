import Foundation
import Vivace

public enum InstallCommand {
    private struct Manifest {
        let packageDir: String
        let tomlPath: String
    }

    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "install",
            brief: "Install a package from a Git URL or alias.",
            description: """
                Clones the given Git repository (or resolves a _gh/gl/bb_ alias) into a temporary directory, locates its typst.toml — prompting if more than one is found in a monorepo — validates the manifest, and copies it into Typst's data directory under `@<provider>-<owner>/<name>:<version>`.
                """
        )

        try cmd.addPositional(
            Positional(
                name: "git-source",
                brief: "Git URL or alias (e.g., gh/user/repo[/path]).",
                required: true
            )
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        guard let gitSourceInput = ctx.positional(0) else {
            throw VivaceError.missingRequiredPositional
        }

        TerminalUI.printLine("Attempting to install from: \(gitSourceInput)")

        let source: GitSource
        do {
            source = try GitSource.parse(gitSourceInput)
        } catch {
            throw VoilaError.failure(
                message: "Invalid Git source URL or alias:",
                detail: gitSourceInput
            )
        }

        let tempDir = try Support.createTempDirectory(prefix: "typst-build-git-")
        defer { Support.removeTempDirectory(tempDir) }

        TerminalUI.printLine("Cloning \(source.repoURLForClone) into \(tempDir)...")
        try Support.cloneRepository(source: source, into: tempDir)
        TerminalUI.printLine("Clone successful.")

        let searchDir = source.pathInRepo.isEmpty
            ? tempDir
            : TypstPaths.joinPath([tempDir, source.pathInRepo])

        let manifest = try locateManifest(repoRoot: tempDir, searchDir: searchDir)

        let cfg = try Support.readPackageFile(at: manifest.tomlPath)
        let pkg = cfg.package ?? PackageSection()

        try Support.validatePackageConfig(name: pkg.name, version: pkg.version)
        let name = pkg.name!
        let version = pkg.version!

        try Support.checkCompilerVersion(pkg.compiler)

        let packagesRoot = try TypstPaths.packageDirectory(for: .data)
        let provider = GitSource.providerPrefix(forHost: source.providerHost)
        let namespace = "\(provider)-\(source.userOrOrg)"
        let finalInstallDir = TypstPaths.joinPath([packagesRoot, namespace, name, version])

        try FileManager.default.createDirectory(
            atPath: finalInstallDir,
            withIntermediateDirectories: true
        )

        TerminalUI.printLine("Installing to: \(finalInstallDir)")

        let importBase = "\(namespace)/\(name)"
        try Support.copyPackageFiles(
            sourceDir: manifest.packageDir,
            destDir: finalInstallDir,
            excludePatterns: pkg.exclude ?? [],
            packageImportBase: importBase,
            packageVersion: version,
            packageEntrypoint: pkg.entrypoint ?? "main.typ"
        )

        TerminalUI.printLine()
        TerminalUI.printSuccess("Package '\(name)' v\(version) installed successfully.")
        TerminalUI.printLine(
            "You can now import it using: #import \"@\(namespace)/\(name):\(version)\": ..."
        )
    }

    private static func locateManifest(repoRoot: String, searchDir: String) throws -> Manifest {
        let directToml = TypstPaths.joinPath([searchDir, "typst.toml"])
        if Support.fileExists(directToml) {
            return Manifest(packageDir: searchDir, tomlPath: directToml)
        }

        TerminalUI.printLine("typst.toml not found at \(directToml). Searching recursively in \(searchDir)...")

        let found = try Support.collectTypstTomlFiles(in: searchDir)
        if found.isEmpty {
            throw VoilaError.failure(
                message: "No typst.toml found under",
                detail: searchDir
            )
        }

        let tomlPath: String
        if found.count == 1 {
            tomlPath = found[0]
            TerminalUI.printLine("Found typst.toml at: \(tomlPath)")
        } else {
            tomlPath = try promptForManifest(repoRoot: repoRoot, found: found)
            TerminalUI.printLine("Selected: \(tomlPath)")
        }

        let packageDir = URL(fileURLWithPath: tomlPath).deletingLastPathComponent().path
        return Manifest(
            packageDir: packageDir.isEmpty ? repoRoot : packageDir,
            tomlPath: tomlPath
        )
    }

    private static func promptForManifest(repoRoot: String, found: [String]) throws -> String {
        TerminalUI.printLine("\nMultiple typst.toml files found. Please choose one to install:")
        for (index, path) in found.enumerated() {
            let display = Support.relativePath(from: repoRoot, to: path)
            TerminalUI.printLine("  \(index + 1): \(display)")
        }

        let choice = try Support.promptSelection(maxChoice: found.count)
        return found[choice - 1]
    }
}
