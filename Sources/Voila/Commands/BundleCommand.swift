import Foundation
import Vivace

public enum BundleCommand {
    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "bundle",
            brief: "Build a Typst package/template from a typst.toml file to be published or installed.",
            description: """
                Reads the package manifest, validates its name and version, checks the declared Typst compiler requirement, compiles any template listed under `[template]`, and copies the package files (respecting `exclude` patterns) into `<output-dir>/<name>/<version>`, rewriting local imports to the `@<namespace>/<name>:<version>` form along the way.

                Without --output-dir the package goes straight into Typst's local package directory as `<namespace>/<name>/<version>`, so it can be imported right away. An existing package is never overwritten unless `--force` is given.
                """
        )
        cmd.addAlias("build")
        cmd.addAlias("pack")

        try cmd.addPositional(
            Positional(
                name: "manifest",
                brief: "Path to the typst.toml file or its directory. Defaults to the current directory."
            )
        )

        try cmd.addFlag(
            String?.self,
            name: "output-dir",
            short: "o",
            brief: "Directory to place `<name>/<version>` in. Defaults to Typst's local package directory."
        )

        try cmd.addFlag(
            String.self,
            name: "namespace",
            short: "n",
            brief: "Namespace for the package, as in `@<namespace>/<name>`.",
            default: "local"
        )

        try cmd.addFlag(
            Bool.self,
            name: "force",
            short: "f",
            brief: "Overwrite the package if it already exists."
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        let manifest = manifestInput(ctx.positional(0))
        let outputDir = ctx.stringFlag("output-dir")
        let namespace = ctx.stringFlag("namespace") ?? "local"
        let force = ctx.boolFlag("force") ?? false

        let tomlPath = try Support.resolveTomlPath(manifest)
        let tomlParent = URL(fileURLWithPath: tomlPath).deletingLastPathComponent().path
        let tomlDir = resolvePackageDir(tomlParent.isEmpty ? "." : tomlParent)

        let cfg = try Support.readPackageFile(at: tomlPath)
        let pkg = cfg.package ?? PackageSection()

        try Support.validatePackageConfig(name: pkg.name, version: pkg.version)
        let packageName = pkg.name!
        let packageVersion = pkg.version!
        let packageEntrypoint = pkg.entrypoint ?? "main.typ"

        try Support.validatePackageName(packageName, tomlDir: tomlDir)
        try Support.checkCompilerVersion(pkg.compiler)

        let finalOutputDir = try destinationDir(
            outputDir: outputDir,
            namespace: namespace,
            packageName: packageName,
            packageVersion: packageVersion
        )

        // Fail before doing any work if the package is there and we were not told to replace it.
        let alreadyExists = Support.dirExists(finalOutputDir)
        if alreadyExists && !force {
            throw VoilaError.failure(
                message: "Package already exists (use --force to overwrite it):",
                detail: finalOutputDir
            )
        }

        try Support.buildTemplate(
            tomlDir: tomlDir,
            packageName: packageName,
            template: cfg.template
        )

        let excludes = excludePatterns(manifestExcludes: pkg.exclude, outputDir: outputDir)

        if alreadyExists {
            try removeExisting(tomlDir: tomlDir, finalOutputDir: finalOutputDir)
        }

        TerminalUI.printLine("Copying files to: \(finalOutputDir)")

        let importBase = "\(namespace)/\(packageName)"
        try Support.copyPackageFiles(
            sourceDir: tomlDir,
            destDir: finalOutputDir,
            excludePatterns: excludes,
            packageImportBase: importBase,
            packageVersion: packageVersion,
            packageEntrypoint: packageEntrypoint
        )

        TerminalUI.printSuccess(
            "Package '\(packageName)' v\(packageVersion) built successfully to \(finalOutputDir)"
        )
    }

    public static func manifestInput(_ positional: String?) -> String {
        positional ?? "."
    }

    /// Resolves `.` and other relative forms before package-name validation so the
    /// directory name is the actual package folder rather than a lexical `.`.
    public static func resolvePackageDir(_ path: String) -> String {
        Support.realPath(path)
    }

    static func destinationDir(
        outputDir: String?,
        namespace: String,
        packageName: String,
        packageVersion: String
    ) throws -> String {
        if let dir = outputDir {
            return TypstPaths.joinPath([dir, packageName, packageVersion])
        }

        let packagesRoot = try TypstPaths.packageDirectory(for: .data)
        return TypstPaths.joinPath([packagesRoot, namespace, packageName, packageVersion])
    }

    static func excludePatterns(manifestExcludes: [String]?, outputDir: String?) -> [String] {
        var excludes = manifestExcludes ?? []
        if let dir = outputDir {
            let outputName = URL(fileURLWithPath: dir).lastPathComponent
            if !excludes.contains(outputName) {
                excludes.append(outputName)
            }
        }
        return excludes
    }

    private static func removeExisting(tomlDir: String, finalOutputDir: String) throws {
        if isSameOrInside(inner: tomlDir, outer: finalOutputDir) {
            throw VoilaError.failure(
                message: "Refusing to overwrite the package's own source:",
                detail: finalOutputDir
            )
        }
        try FileManager.default.removeItem(atPath: finalOutputDir)
    }

    static func isSameOrInside(inner: String, outer: String) -> Bool {
        pathIsSameOrInside(Support.realPath(inner), Support.realPath(outer))
    }

    public static func pathIsSameOrInside(_ inner: String, _ outer: String) -> Bool {
        guard inner.count >= outer.count else { return false }

        let prefix = String(inner.prefix(outer.count))
        #if os(Windows)
            let matches = prefix.caseInsensitiveCompare(outer) == .orderedSame
        #else
            let matches = prefix == outer
        #endif
        guard matches else { return false }

        if inner.count == outer.count {
            return true
        }

        let nextChar = inner[inner.index(inner.startIndex, offsetBy: outer.count)]
        if isPathSeparator(nextChar) {
            return true
        }
        if let lastOuter = outer.last, isPathSeparator(lastOuter) {
            return true
        }
        return false
    }

    private static func isPathSeparator(_ c: Character) -> Bool {
        #if os(Windows)
            return c == "\\" || c == "/"
        #else
            return c == "/"
        #endif
    }
}
