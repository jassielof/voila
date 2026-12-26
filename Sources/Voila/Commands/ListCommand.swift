import Foundation
import Vivace

public enum ListCommand {
    struct VersionInfo {
        let version: String
        let description: String
    }

    public static func register(on root: Command) throws {
        let cmd = try root.addSubcommand(
            name: "list",
            brief: "List installed Typst packages.",
            description: """
                Lists packages from the Typst data directory (installed via `voila install`) and the Typst Universe cache, grouped by namespace, with all installed versions and a description sourced from the newest available typst.toml. Shows both by default.
                """
        )

        try cmd.addFlag(
            Bool.self,
            name: "universe",
            brief: "List only Universe (cache) packages installed from Typst Universe."
        )

        try cmd.addFlag(
            Bool.self,
            name: "local",
            brief: "List only packages from the data directory."
        )

        try cmd.addFlag(
            String?.self,
            name: "namespace",
            brief: "Filter packages by namespace."
        )

        cmd.hooks.run = run
    }

    private static func run(_ ctx: ParseContext) throws {
        let wantLocal = ctx.boolFlag("local") ?? false
        let wantUniverse = ctx.boolFlag("universe") ?? false
        let namespace = ctx.stringFlag("namespace")
        let listAll = !wantLocal && !wantUniverse

        if wantLocal || listAll {
            let packagesRoot = try TypstPaths.packageDirectory(for: .data)
            TerminalUI.printHeading("Data Packages")
            _ = try listPackagesInRoot(
                packagesRootDir: packagesRoot,
                rootType: "data",
                filterNamespace: namespace
            )
        }

        if wantUniverse || listAll {
            let packagesRoot = try TypstPaths.packageDirectory(for: .cache)
            TerminalUI.printHeading("Cache Packages")
            _ = try listPackagesInRoot(
                packagesRootDir: packagesRoot,
                rootType: "cache",
                filterNamespace: namespace
            )
        }
    }

    private static func listPackagesInRoot(
        packagesRootDir: String,
        rootType: String,
        filterNamespace: String?
    ) throws -> Int {
        guard Support.dirExists(packagesRootDir) else {
            TerminalUI.printMuted(
                "  No packages found in \(rootType) directory (\(packagesRootDir) does not exist)."
            )
            return 0
        }

        let fm = FileManager.default
        let namespaces = try fm.contentsOfDirectory(atPath: packagesRootDir).sorted()
        var count = 0

        for nsName in namespaces {
            let nsPath = TypstPaths.joinPath([packagesRootDir, nsName])
            guard Support.dirExists(nsPath) else { continue }
            if let expected = filterNamespace, nsName != expected { continue }

            count += try listNamespace(namespacePath: nsPath, namespace: nsName)
        }

        if count == 0 {
            if let filterNamespace {
                TerminalUI.printMuted(
                    "  No \(rootType) packages found with namespace '\(filterNamespace)'."
                )
            } else {
                TerminalUI.printMuted("  No \(rootType) packages found.")
            }
        }

        return count
    }

    private static func listNamespace(namespacePath: String, namespace: String) throws -> Int {
        let fm = FileManager.default
        let packages = try fm.contentsOfDirectory(atPath: namespacePath).sorted()
        var count = 0

        for pkgName in packages {
            let pkgPath = TypstPaths.joinPath([namespacePath, pkgName])
            guard Support.dirExists(pkgPath) else { continue }
            count += try listPackage(
                packagePath: pkgPath,
                namespace: namespace,
                packageName: pkgName
            )
        }

        return count
    }

    private static func listPackage(
        packagePath: String,
        namespace: String,
        packageName: String
    ) throws -> Int {
        let fm = FileManager.default
        let entries = try fm.contentsOfDirectory(atPath: packagePath)
        var versions: [VersionInfo] = []

        for versionName in entries {
            let versionPath = TypstPaths.joinPath([packagePath, versionName])
            guard Support.dirExists(versionPath) else { continue }
            let description = readPackageDescription(versionDir: versionPath)
            versions.append(VersionInfo(version: versionName, description: description))
        }

        guard !versions.isEmpty else { return 0 }

        versions = sortVersionsDescending(versions)
        printPackageSummary(namespace: namespace, packageName: packageName, versions: versions)
        return versions.count
    }

    private static func readPackageDescription(versionDir: String) -> String {
        let tomlPath = TypstPaths.joinPath([versionDir, "typst.toml"])
        guard Support.fileExists(tomlPath) else { return "" }
        guard let cfg = try? Support.readPackageFile(at: tomlPath) else { return "" }
        return cfg.package?.description ?? ""
    }

    private static func printPackageSummary(
        namespace: String,
        packageName: String,
        versions: [VersionInfo]
    ) {
        TerminalUI.printPackageHeader("@\(namespace)/\(packageName)")
        let versionList = versions.map(\.version).joined(separator: ", ")
        TerminalUI.printLine("    Versions: \(versionList)")

        if let description = versions.first(where: { !$0.description.isEmpty })?.description {
            TerminalUI.printLine("    Description: \(description)")
        }
    }

    static func sortVersionsDescending(_ items: [VersionInfo]) -> [VersionInfo] {
        items.sorted { a, b in
            switch (SemanticVersion(a.version), SemanticVersion(b.version)) {
            case (.some(let pa), .some(let pb)):
                return pa > pb
            case (.some, nil):
                return true
            case (nil, .some):
                return false
            case (nil, nil):
                return a.version > b.version
            }
        }
    }
}
