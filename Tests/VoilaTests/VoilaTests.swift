import Foundation
import Testing
import Vivace
@testable import Voila

// MARK: - TypstPaths Tests

@Suite("TypstPaths")
struct TypstPathsTests {
    private func expectPackageDir(
        os: PlatformOS,
        package: TypstPackageDirectory,
        env: [String: String],
        expectedParts: [String],
        sourceLocation: SourceLocation = #_sourceLocation
    ) throws {
        let actual = try TypstPaths.packageDirectory(for: package, os: os, environment: env)
        let expected = TypstPaths.joinPath(expectedParts)
        #expect(actual == expected, sourceLocation: sourceLocation)
    }

    @Test("data and cache resolve to different directories on every platform")
    func platformResolution() throws {
        try expectPackageDir(os: .windows, package: .data, env: ["APPDATA": "R"], expectedParts: ["R", "typst", "packages"])
        try expectPackageDir(os: .windows, package: .cache, env: ["LOCALAPPDATA": "L"], expectedParts: ["L", "typst", "packages"])
        try expectPackageDir(os: .windows, package: .data, env: ["USERPROFILE": "H"], expectedParts: ["H", "AppData", "Roaming", "typst", "packages"])
        try expectPackageDir(os: .windows, package: .cache, env: ["USERPROFILE": "H"], expectedParts: ["H", "AppData", "Local", "typst", "packages"])

        try expectPackageDir(os: .macOS, package: .data, env: ["HOME": "H"], expectedParts: ["H", "Library", "Application Support", "typst", "packages"])
        try expectPackageDir(os: .macOS, package: .cache, env: ["HOME": "H"], expectedParts: ["H", "Library", "Caches", "typst", "packages"])

        try expectPackageDir(os: .linux, package: .data, env: ["XDG_DATA_HOME": "D"], expectedParts: ["D", "typst", "packages"])
        try expectPackageDir(os: .linux, package: .cache, env: ["XDG_CACHE_HOME": "C"], expectedParts: ["C", "typst", "packages"])
        try expectPackageDir(os: .linux, package: .data, env: ["HOME": "H"], expectedParts: ["H", ".local", "share", "typst", "packages"])
        try expectPackageDir(os: .linux, package: .cache, env: ["HOME": "H"], expectedParts: ["H", ".cache", "typst", "packages"])
    }

    @Test("Typst's package path variables override the platform default")
    func envOverrides() throws {
        try expectPackageDir(
            os: .linux,
            package: .data,
            env: ["TYPST_PACKAGE_PATH": "custom/data", "XDG_DATA_HOME": "D"],
            expectedParts: ["custom/data"]
        )
        try expectPackageDir(
            os: .linux,
            package: .cache,
            env: ["TYPST_PACKAGE_CACHE_PATH": "custom/cache", "HOME": "H"],
            expectedParts: ["custom/cache"]
        )
        try expectPackageDir(
            os: .linux,
            package: .cache,
            env: ["TYPST_PACKAGE_PATH": "custom/data", "XDG_CACHE_HOME": "C"],
            expectedParts: ["C", "typst", "packages"]
        )
    }

    @Test("empty variables are treated as unset")
    func emptyVariables() throws {
        try expectPackageDir(
            os: .linux,
            package: .data,
            env: ["TYPST_PACKAGE_PATH": "", "XDG_DATA_HOME": "", "HOME": "H"],
            expectedParts: ["H", ".local", "share", "typst", "packages"]
        )
    }

    @Test("a missing home directory is reported")
    func missingHome() {
        #expect(throws: TypstPathError.homeDirectoryNotFound) {
            _ = try TypstPaths.packageDirectory(for: .data, os: .linux, environment: [:])
        }
        #expect(throws: TypstPathError.homeDirectoryNotFound) {
            _ = try TypstPaths.packageDirectory(for: .cache, os: .windows, environment: [:])
        }
    }
}

// MARK: - GitSource Tests

@Suite("GitSource")
struct GitSourceTests {
    @Test("parse alias git source")
    func parseAlias() throws {
        #if os(Windows)
            let expectedPath = "templates\\report"
        #else
            let expectedPath = "templates/report"
        #endif

        let source = try GitSource.parse("gh/example/demo/templates/report")
        #expect(source.repoURLForClone == "https://github.com/example/demo.git")
        #expect(source.gitRef == nil)
        #expect(source.pathInRepo == expectedPath)
        #expect(source.providerHost == "github.com")
        #expect(source.userOrOrg == "example")
    }

    @Test("parse github tree url")
    func parseGitHubTreeURL() throws {
        #if os(Windows)
            let expectedPath = "packages\\report"
        #else
            let expectedPath = "packages/report"
        #endif

        let source = try GitSource.parse("https://github.com/example/demo/tree/main/packages/report")
        #expect(source.repoURLForClone == "https://github.com/example/demo.git")
        #expect(source.gitRef == "main")
        #expect(source.pathInRepo == expectedPath)
    }

    @Test("parse gitlab and bitbucket urls")
    func parseGitLabAndBitbucket() throws {
        let gl = try GitSource.parse("https://gitlab.com/org/repo/-/tree/v1.0/sub")
        #expect(gl.repoURLForClone == "https://gitlab.com/org/repo.git")
        #expect(gl.gitRef == "v1.0")
        #expect(gl.pathInRepo == "sub")

        let bb = try GitSource.parse("https://bitbucket.org/team/pkg.git")
        #expect(bb.repoURLForClone == "https://bitbucket.org/team/pkg.git")
        #expect(bb.gitRef == nil)
        #expect(bb.pathInRepo == "")
    }
}

// MARK: - SemanticVersion Tests

@Suite("SemanticVersion")
struct SemanticVersionTests {
    @Test("matches version requirements")
    func matchesVersionReq() {
        let version = SemanticVersion("0.13.0")!
        #expect(version.matchesRequirement(">=0.12.0 <0.14.0"))
        #expect(!version.matchesRequirement(">=0.14.0"))
    }

    @Test("version requirements support every comparison operator")
    func allOperators() {
        let version = SemanticVersion("0.13.0")!
        let cases: [(String, Bool)] = [
            (">0.12.0", true),
            (">0.13.0", false),
            ("<0.14.0", true),
            ("<0.13.0", false),
            (">=0.13.0", true),
            (">=0.13.1", false),
            ("<=0.13.0", true),
            ("<=0.12.9", false),
            ("==0.13.0", true),
            ("=0.13.0", true),
            ("=0.13.1", false),
            ("!=0.13.0", false),
            ("!=0.12.0", true),
            ("0.13.0", true),
            ("0.14.0", false),
            (">= 0.12.0", true),
            (">= 0.14.0", false),
            (">=0.12.0 <0.13.0", false),
            (">=0.12.0 !=0.13.0", false),
            (">=", false),
            (">=not-a-version", false),
        ]

        for (req, expected) in cases {
            #expect(version.matchesRequirement(req) == expected, "req: \(req)")
        }
    }
}

// MARK: - Support Tests

@Suite("Support")
struct SupportTests {
    @Test("glob patterns keep `*` within a path segment and let `**` cross them")
    func globStars() {
        let cases: [(String, String, Bool)] = [
            ("*.typ", "a.typ", true),
            ("*.typ", "dir/a.typ", false),
            ("*/x", "a/x", true),
            ("*/x", "a/b/x", false),
            ("**/*.typ", "dir/sub/a.typ", true),
            ("**", "a/b", true),
            ("dir/**", "dir/a/b", true),
            ("a**b", "a/x/b", true),
            ("*", "", true),
            ("a*", "a", true),
            ("", "", true),
            ("", "a", false),
            ("abc", "abd", false),
            ("abc", "ab", false),
        ]

        for (pattern, candidate, expected) in cases {
            #expect(Support.globMatch(pattern: pattern, candidate: candidate) == expected)
        }
    }

    @Test("glob `?` and character classes match one non-separator byte")
    func globClasses() {
        let cases: [(String, String, Bool)] = [
            ("a?c", "abc", true),
            ("a?c", "a/c", false),
            ("a?c", "ac", false),
            ("[abc]x", "bx", true),
            ("[abc]x", "dx", false),
            ("[!abc]x", "dx", true),
            ("[!abc]x", "ax", false),
            ("[abc", "a", false),
            ("[a/]x", "/x", false),
            ("[abc]", "", false),
        ]

        for (pattern, candidate, expected) in cases {
            #expect(Support.globMatch(pattern: pattern, candidate: candidate) == expected)
        }
    }

    @Test("shouldExclude honors globs, directory patterns, and gitignore semantics")
    func shouldExclude() {
        let cases: [(String, Bool, [String], Bool)] = [
            ("a.tmp", false, ["*.tmp"], true),
            ("sub/a.tmp", false, ["*.tmp"], true),
            ("sub/nested/a.tmp", false, ["*.tmp"], true),
            ("sub/a.txt", false, ["*.tmp"], false),
            ("a.tmp", false, ["/*.tmp"], true),
            ("sub/a.tmp", false, ["/*.tmp"], false),
            ("sub/a.tmp", false, ["sub/*.tmp"], true),
            ("nested/sub/a.tmp", false, ["sub/*.tmp"], false),
            ("sub/a.tmp", false, ["**/*.tmp"], true),
            ("build", true, ["build/"], true),
            ("build/x.txt", false, ["build/"], true),
            ("sub/build", true, ["build/"], true),
            ("sub/build/x.txt", false, ["build/"], true),
            ("builder", true, ["build/"], false),
            ("build", false, ["build/"], false),
            ("build", true, ["/build/"], true),
            ("build/x.txt", false, ["/build/"], true),
            ("sub/build", true, ["/build/"], false),
            ("out", true, ["out"], true),
            ("out/sub", true, ["out"], true),
            ("out/sub", false, ["out"], true),
            ("sub/out", true, ["out"], true),
            ("sub/out/file.txt", false, ["out"], true),
            ("a.tmp", false, ["  ", "", "# comment", "*.tmp"], true),
            ("a.txt", false, ["  ", "", "# comment"], false),
        ]

        for (rel, isDir, patterns, expected) in cases {
            #expect(
                Support.shouldExclude(relPath: rel, isDirectory: isDir, patterns: patterns) == expected,
                "rel=\(rel), isDir=\(isDir), patterns=\(patterns)"
            )
        }
    }

    @Test("exclude globs match recursively like gitignore (e.g. *.pdf matches subdirectories)")
    func excludePdfRecursive() {
        let patterns = ["*.pdf"]
        #expect(Support.shouldExclude(relPath: "doc.pdf", isDirectory: false, patterns: patterns))
        #expect(Support.shouldExclude(relPath: "sub/doc.pdf", isDirectory: false, patterns: patterns))
        #expect(Support.shouldExclude(relPath: "nested/deeply/manual.pdf", isDirectory: false, patterns: patterns))
        #expect(!Support.shouldExclude(relPath: "doc.typ", isDirectory: false, patterns: patterns))
        #expect(!Support.shouldExclude(relPath: "sub/doc.typ", isDirectory: false, patterns: patterns))

        let anchored = ["/*.pdf"]
        #expect(Support.shouldExclude(relPath: "doc.pdf", isDirectory: false, patterns: anchored))
        #expect(!Support.shouldExclude(relPath: "sub/doc.pdf", isDirectory: false, patterns: anchored))
    }

    @Test("copyPackageFiles rewrites manifests and imports, copies the rest, and skips exclusions")
    func copyPackageFiles() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-test-copy-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }

        let src = root.appendingPathComponent("src")
        let dst = root.appendingPathComponent("dst")
        try fm.createDirectory(at: src.appendingPathComponent("sub"), withIntermediateDirectories: true)
        try fm.createDirectory(at: src.appendingPathComponent("out"), withIntermediateDirectories: true)

        try "#:schema https://example.com/s.json\n[package]\nname = \"p\"\n"
            .write(to: src.appendingPathComponent("typst.toml"), atomically: true, encoding: .utf8)
        try "#import \"../main.typ\": *\nplain line\n"
            .write(to: src.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)
        try "#import \"../main.typ\": x\n"
            .write(to: src.appendingPathComponent("sub/nested.typ"), atomically: true, encoding: .utf8)
        try Data([0x00, 0x01, UInt8(ascii: "r"), UInt8(ascii: "a"), UInt8(ascii: "w")])
            .write(to: src.appendingPathComponent("data.bin"))
        try "build output"
            .write(to: src.appendingPathComponent("out/skipped.txt"), atomically: true, encoding: .utf8)

        try Support.copyPackageFiles(
            sourceDir: src.path,
            destDir: dst.path,
            excludePatterns: ["out"],
            packageImportBase: "local/p",
            packageVersion: "0.1.0",
            packageEntrypoint: "main.typ"
        )

        let manifest = try String(contentsOf: dst.appendingPathComponent("typst.toml"), encoding: .utf8)
        #expect(manifest == "[package]\nname = \"p\"\n")

        let main = try String(contentsOf: dst.appendingPathComponent("main.typ"), encoding: .utf8)
        #expect(main == "#import \"@local/p:0.1.0\": *\nplain line\n")

        let nested = try String(contentsOf: dst.appendingPathComponent("sub/nested.typ"), encoding: .utf8)
        #expect(nested == "#import \"@local/p:0.1.0\": x\n")

        let data = try Data(contentsOf: dst.appendingPathComponent("data.bin"))
        #expect(data == Data([0x00, 0x01, UInt8(ascii: "r"), UInt8(ascii: "a"), UInt8(ascii: "w")]))

        #expect(!fm.fileExists(atPath: dst.appendingPathComponent("out/skipped.txt").path))
    }

    @Test("isValidPackageName accepts valid package identifiers and rejects invalid ones")
    func packageNameValidation() throws {
        #expect(Support.isValidPackageName("p"))
        #expect(Support.isValidPackageName("example-package"))
        #expect(Support.isValidPackageName("my_pkg"))
        #expect(Support.isValidPackageName("typst123"))
        #expect(Support.isValidPackageName("foo-123-bar"))
        #expect(Support.isValidPackageName("123-foo"))

        #expect(!Support.isValidPackageName(""))
        #expect(!Support.isValidPackageName("."))
        #expect(!Support.isValidPackageName(".."))
        #expect(!Support.isValidPackageName("../foo"))
        #expect(!Support.isValidPackageName("-pkg"))
        #expect(!Support.isValidPackageName("pkg-"))
        #expect(!Support.isValidPackageName("_pkg"))
        #expect(!Support.isValidPackageName("pkg_"))
        #expect(!Support.isValidPackageName("foo--bar"))
        #expect(!Support.isValidPackageName("foo__bar"))
        #expect(!Support.isValidPackageName("foo-_bar"))
        #expect(!Support.isValidPackageName("foo/bar"))
        #expect(!Support.isValidPackageName("foo\\bar"))
        #expect(!Support.isValidPackageName("foo:bar"))
        #expect(!Support.isValidPackageName("foo@bar"))
        #expect(!Support.isValidPackageName("foo bar"))
        #expect(!Support.isValidPackageName("MyPackage"))

        try Support.validatePackageName("my-cool-package", tomlDir: "some/arbitrary/directory-name")
    }
}

// MARK: - TOMLParser Tests

@Suite("TOMLParser")
struct TOMLParserTests {
    @Test("parses typst.toml manifest with package and template sections")
    func parseManifest() throws {
        let toml = """
        #:schema https://example.com/typst.schema.json
        [package]
        name = "my-pkg"
        version = "0.2.1"
        entrypoint = "lib.typ"
        authors = [
            "Alice <alice@example.com>",
            "Bob", # trailing comma + comment
        ]
        license = "MIT"
        description = "A sample Typst package."
        homepage = "https://example.com"
        repository = "https://github.com/example/my-pkg"
        compiler = ">=0.12.0"
        exclude = ["*.pdf", "tests/"]

        [template]
        path = "template"
        entrypoint = "main.typ"
        thumbnail = "thumbnail.png"
        """

        let manifest = try PackageManifest.parse(toml: toml)
        #expect(manifest.package?.name == "my-pkg")
        #expect(manifest.package?.version == "0.2.1")
        #expect(manifest.package?.entrypoint == "lib.typ")
        #expect(manifest.package?.authors == ["Alice <alice@example.com>", "Bob"])
        #expect(manifest.package?.license == "MIT")
        #expect(manifest.package?.description == "A sample Typst package.")
        #expect(manifest.package?.homepage == "https://example.com")
        #expect(manifest.package?.repository == "https://github.com/example/my-pkg")
        #expect(manifest.package?.compiler == ">=0.12.0")
        #expect(manifest.package?.exclude == ["*.pdf", "tests/"])
        #expect(manifest.template?.path == "template")
        #expect(manifest.template?.entrypoint == "main.typ")
        #expect(manifest.template?.thumbnail == "thumbnail.png")
    }
}

// MARK: - Command Tests

@Suite("Commands")
struct CommandTests {
    @Test("a path is inside another only at a component boundary")
    func pathIsSameOrInside() {
        #if os(Windows)
            let sep = "\\"
        #else
            let sep = "/"
        #endif

        #expect(BundleCommand.pathIsSameOrInside("a\(sep)b", "a\(sep)b"))
        #expect(BundleCommand.pathIsSameOrInside("a\(sep)b\(sep)c", "a\(sep)b"))
        #expect(!BundleCommand.pathIsSameOrInside("a\(sep)bc", "a\(sep)b"))
        #expect(!BundleCommand.pathIsSameOrInside("a", "a\(sep)b"))
        #expect(!BundleCommand.pathIsSameOrInside("x\(sep)b", "a\(sep)b"))
    }

    @Test("bundle defaults an omitted manifest to the current directory")
    func bundleDefaults() {
        #expect(BundleCommand.manifestInput(nil) == ".")
        #expect(BundleCommand.manifestInput("package") == "package")
    }

    @Test("bundle resolves the package folder before validating its name")
    func bundleResolvesPackageDir() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-test-dir-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }

        let pkgDir = root.appendingPathComponent("example-package")
        try fm.createDirectory(at: pkgDir, withIntermediateDirectories: true)

        let relativeForm = TypstPaths.joinPath([pkgDir.path, "."])
        let resolved = BundleCommand.resolvePackageDir(relativeForm)
        #expect(URL(fileURLWithPath: resolved).lastPathComponent == "example-package")
    }

    @Test("bundle accepts an omitted manifest without showing help")
    func bundleOmittedManifest() throws {
        let app = try Voila.makeApp()
        let ctx = try app.parseFrom(["bundle"])
        #expect(!ctx.helpRequested)
        #expect(ctx.positional(0) == nil)
        #expect(ctx.stringFlag("namespace") == "local")
    }

    @Test("resolveInstalledPackageDir resolves a bare name to its newest local version")
    func resolveInstalledPackageDir() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-test-info-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }

        for sub in ["local/mypkg/0.1.0", "local/mypkg/0.2.0", "gh-typst/appreciated-letter/0.1.0"] {
            let dir = root.appendingPathComponent(sub)
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            try "".write(to: dir.appendingPathComponent("typst.toml"), atomically: true, encoding: .utf8)
        }

        let bare = InfoCommand.resolveInstalledPackageDir(packagesRoot: root.path, packageName: "mypkg")
        #expect(bare != nil)
        #expect(bare?.contains("0.2.0") == true)

        let namespaced = InfoCommand.resolveInstalledPackageDir(packagesRoot: root.path, packageName: "local/mypkg")
        #expect(namespaced != nil)
        #expect(namespaced?.contains("0.2.0") == true)

        let exact = InfoCommand.resolveInstalledPackageDir(
            packagesRoot: root.path,
            packageName: "gh-typst/appreciated-letter/0.1.0"
        )
        #expect(exact != nil)

        #expect(InfoCommand.resolveInstalledPackageDir(packagesRoot: root.path, packageName: "ghost/0.1.0") == nil)
        #expect(InfoCommand.resolveInstalledPackageDir(packagesRoot: root.path, packageName: "ghost") == nil)
    }
}
