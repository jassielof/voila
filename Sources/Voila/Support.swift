import Dispatch
import Foundation
import Synchronization
import Vivid

/// User-facing CLI error with optional detail and subprocess output.
public enum VoilaError: Error, Sendable {
    case failure(message: String, detail: String? = nil, rawOutputs: [String] = [])
    case typstNotFound
    case invalidTypstOutput
    case invalidSemver
}

/// Terminal output helpers styled with `Vivid`, automatically respecting `NO_COLOR` / TTY detection.
public enum TerminalUI {
    public static func writeStdout(_ text: String) {
        Terminal.prepareWindowsConsoleIfNeeded(.stdout)
        if let data = text.data(using: .utf8) {
            FileHandle.standardOutput.write(data)
        }
    }

    public static func writeStderr(_ text: String) {
        Terminal.prepareWindowsConsoleIfNeeded(.stderr)
        if let data = text.data(using: .utf8) {
            FileHandle.standardError.write(data)
        }
    }

    public static func printLine(_ text: String = "") {
        writeStdout(text + "\n")
    }

    public static func printHeading(_ title: String) {
        let profile = Terminal.colorProfile(.stdout)
        let styled = Style().bold().fg(.cyan).render(title, profile: profile)
        writeStdout("\n\(styled)\n")
    }

    public static func printSuccess(_ message: String) {
        let profile = Terminal.colorProfile(.stdout)
        let styled = Style().fg(.green).render(message, profile: profile)
        writeStdout("\(styled)\n")
    }

    public static func printLabel(_ label: String, value: String) {
        let profile = Terminal.colorProfile(.stdout)
        let styledLabel = Style().bold().render("\(label):", profile: profile)
        writeStdout("\(styledLabel) \(value)\n")
    }

    public static func printPackageHeader(_ text: String) {
        let profile = Terminal.colorProfile(.stdout)
        let styled = Style().bold().fg(.brightBlue).render(text, profile: profile)
        writeStdout("  \(styled)\n")
    }

    public static func printMuted(_ text: String) {
        let profile = Terminal.colorProfile(.stdout)
        let styled = Style().dim().render(text, profile: profile)
        writeStdout("\(styled)\n")
    }

    public static func printError(message: String, detail: String? = nil, rawOutputs: [String] = []) {
        Terminal.prepareWindowsConsoleIfNeeded(.stderr)
        let profile = Terminal.colorProfile(.stderr)
        let prefix = Style().bold().fg(.red).render("error:", profile: profile)
        if let detail, !detail.isEmpty {
            writeStderr("\(prefix) \(message) \(detail)\n")
        } else {
            writeStderr("\(prefix) \(message)\n")
        }
        for raw in rawOutputs where !raw.isEmpty {
            if raw.hasSuffix("\n") {
                writeStderr(raw)
            } else {
                writeStderr(raw + "\n")
            }
        }
    }
}

/// Core package, filesystem, globbing, and subprocess utilities ported from `typm`.
public enum Support {
    /// Reads and parses a `typst.toml` manifest from disk.
    public static func readPackageFile(at tomlPath: String) throws -> PackageManifest {
        let content = try String(contentsOfFile: tomlPath, encoding: .utf8)
        return try PackageManifest.parse(toml: content)
    }

    /// Resolves `inputPath` to a `typst.toml` file path (accepting either the file itself or its directory).
    public static func resolveTomlPath(_ inputPath: String) throws -> String {
        if fileExists(inputPath) {
            return inputPath
        }

        if dirExists(inputPath) {
            let candidate = TypstPaths.joinPath([inputPath, "typst.toml"])
            if !fileExists(candidate) {
                throw VoilaError.failure(
                    message: "No typst.toml found in directory:",
                    detail: inputPath
                )
            }
            return candidate
        }

        throw VoilaError.failure(
            message: "Path is neither a file nor a directory:",
            detail: inputPath
        )
    }

    /// Validates that `package.name` and `package.version` are present.
    public static func validatePackageConfig(name: String?, version: String?) throws {
        if name == nil || version == nil {
            throw VoilaError.failure(
                message: "Error: 'package.name' and 'package.version' are required."
            )
        }
    }

    /// Reports whether `name` is a valid Typst package identifier
    /// (lowercase alphanumeric characters separated by single hyphens or underscores).
    public static func isValidPackageName(_ name: String) -> Bool {
        guard !name.isEmpty, name != ".", name != ".." else { return false }

        let bytes = Array(name.utf8)
        guard isLowerAlnum(bytes[0]), isLowerAlnum(bytes[bytes.count - 1]) else {
            return false
        }

        var prevWasSeparator = false
        for byte in bytes {
            if isLowerAlnum(byte) {
                prevWasSeparator = false
            } else if byte == UInt8(ascii: "-") || byte == UInt8(ascii: "_") {
                if prevWasSeparator { return false }
                prevWasSeparator = true
            } else {
                return false
            }
        }

        return true
    }

    private static func isLowerAlnum(_ byte: UInt8) -> Bool {
        (byte >= UInt8(ascii: "a") && byte <= UInt8(ascii: "z"))
            || (byte >= UInt8(ascii: "0") && byte <= UInt8(ascii: "9"))
    }

    public static func validatePackageName(_ packageName: String, tomlDir: String) throws {
        _ = tomlDir
        if !isValidPackageName(packageName) {
            throw VoilaError.failure(
                message:
                    "Package name must be a valid identifier (lowercase alphanumeric characters separated by single hyphens or underscores):",
                detail: packageName
            )
        }
    }

    /// Runs `typst --version` and parses its semantic version.
    public static func getTypstVersion() throws -> SemanticVersion {
        guard let executable = resolveExecutable("typst") else {
            throw VoilaError.failure(
                message: "typst was not found on PATH.",
                detail:
                    "Install Typst and make sure it is available on PATH: https://github.com/typst/typst#installation"
            )
        }

        let result = try runProcess(executable: executable, arguments: ["--version"])
        guard result.exitCode == 0 else {
            throw VoilaError.typstNotFound
        }

        let trimmed = result.stdout.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: " ", omittingEmptySubsequences: false)
        guard parts.count >= 2 else {
            throw VoilaError.invalidTypstOutput
        }
        guard let version = SemanticVersion(String(parts[1])) else {
            throw VoilaError.invalidSemver
        }
        return version
    }

    /// Verifies that the installed Typst compiler satisfies `compilerReq`, if specified.
    public static func checkCompilerVersion(_ compilerReq: String?) throws {
        guard let req = compilerReq else { return }

        let current: SemanticVersion
        do {
            current = try getTypstVersion()
        } catch let error as VoilaError {
            if case .failure = error { throw error }
            throw VoilaError.failure(message: "Failed to determine Typst version.")
        } catch {
            throw VoilaError.failure(message: "Failed to determine Typst version.")
        }

        let currentStr = "\(current.major).\(current.minor).\(current.patch)"
        if !current.matchesRequirement(req) {
            throw VoilaError.failure(
                message: "Package requires Typst version '\(req)', but you have \(currentStr)."
            )
        }

        TerminalUI.printLine(
            "Typst version check passed (required: \(req), current: \(currentStr))."
        )
    }

    /// Compiles a package's `[template]` entrypoint and optional thumbnail if configured.
    public static func buildTemplate(
        tomlDir: String,
        packageName: String,
        template: TemplateSection?
    ) throws {
        _ = packageName
        guard let templateSection = template,
              let templatePath = templateSection.path,
              let templateEntrypoint = templateSection.entrypoint
        else {
            return
        }

        TerminalUI.printLine("Compiling template: \(templatePath)/\(templateEntrypoint)")

        let inputPath = TypstPaths.joinPath([tomlDir, templatePath, templateEntrypoint])
        try runProcessChecked(
            program: "typst",
            arguments: ["compile", "--root", tomlDir, inputPath],
            failureMessage: "Template compilation failed.",
            includeStdoutOnError: true
        )

        if let thumbnailPath = templateSection.thumbnail {
            TerminalUI.printLine("Generating thumbnail: \(thumbnailPath)")
            let outputPath = TypstPaths.joinPath([tomlDir, thumbnailPath])
            try runProcessChecked(
                program: "typst",
                arguments: ["compile", "--root", tomlDir, "--pages", "1", inputPath, outputPath],
                failureMessage: "Thumbnail generation failed.",
                includeStdoutOnError: true
            )
        }
    }

    /// Copies package files from `sourceDir` to `destDir`, honoring `excludePatterns`,
    /// stripping `#:schema` lines from `typst.toml`, and rewriting local entrypoint imports in `.typ` files.
    public static func copyPackageFiles(
        sourceDir: String,
        destDir: String,
        excludePatterns: [String],
        packageImportBase: String,
        packageVersion: String,
        packageEntrypoint: String
    ) throws {
        try FileManager.default.createDirectory(
            atPath: destDir,
            withIntermediateDirectories: true
        )

        let fullPackageImport = "@\(packageImportBase):\(packageVersion)"
        let entrypointName = URL(fileURLWithPath: packageEntrypoint).lastPathComponent

        try copyPackageFilesRecursive(
            sourceDir: sourceDir,
            destDir: destDir,
            relDir: "",
            excludePatterns: excludePatterns,
            entrypointName: entrypointName,
            fullPackageImport: fullPackageImport
        )
    }

    private static func copyPackageFilesRecursive(
        sourceDir: String,
        destDir: String,
        relDir: String,
        excludePatterns: [String],
        entrypointName: String,
        fullPackageImport: String
    ) throws {
        let fm = FileManager.default
        let currentSource = relDir.isEmpty ? sourceDir : TypstPaths.joinPath([sourceDir, relDir])
        let entries = try fm.contentsOfDirectory(atPath: currentSource)

        for name in entries {
            let relPath = relDir.isEmpty ? name : TypstPaths.joinPath([relDir, name])
            let srcPath = TypstPaths.joinPath([sourceDir, relPath])
            let dstPath = TypstPaths.joinPath([destDir, relPath])

            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: srcPath, isDirectory: &isDir) else { continue }

            if shouldExclude(relPath: relPath, isDirectory: isDir.boolValue, patterns: excludePatterns) {
                continue
            }

            if isDir.boolValue {
                try fm.createDirectory(atPath: dstPath, withIntermediateDirectories: true)
                try copyPackageFilesRecursive(
                    sourceDir: sourceDir,
                    destDir: destDir,
                    relDir: relPath,
                    excludePatterns: excludePatterns,
                    entrypointName: entrypointName,
                    fullPackageImport: fullPackageImport
                )
            } else {
                try copyPackageFile(
                    srcPath: srcPath,
                    dstPath: dstPath,
                    name: name,
                    entrypointName: entrypointName,
                    fullPackageImport: fullPackageImport
                )
            }
        }
    }

    private static func copyPackageFile(
        srcPath: String,
        dstPath: String,
        name: String,
        entrypointName: String,
        fullPackageImport: String
    ) throws {
        let fm = FileManager.default
        let parentDir = URL(fileURLWithPath: dstPath).deletingLastPathComponent().path
        try fm.createDirectory(atPath: parentDir, withIntermediateDirectories: true)

        if name == "typst.toml" {
            let content = try String(contentsOfFile: srcPath, encoding: .utf8)
            let stripped = removeSchemaLines(content)
            try stripped.write(toFile: dstPath, atomically: true, encoding: .utf8)
            return
        }

        if name.hasSuffix(".typ") {
            let content = try String(contentsOfFile: srcPath, encoding: .utf8)
            let rewritten = rewriteImports(
                content,
                entrypointName: entrypointName,
                fullPackageImport: fullPackageImport
            )
            try rewritten.write(toFile: dstPath, atomically: true, encoding: .utf8)
            return
        }

        if fm.fileExists(atPath: dstPath) {
            try fm.removeItem(atPath: dstPath)
        }
        try fm.copyItem(atPath: srcPath, toPath: dstPath)
    }

    public static func removeSchemaLines(_ content: String) -> String {
        let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
        var output: [Substring] = []
        output.reserveCapacity(lines.count)

        for line in lines {
            let withoutCR = line.hasSuffix("\r") ? line.dropLast() : line
            let trimmed = withoutCR.drop(while: { $0 == " " || $0 == "\t" })
            if trimmed.hasPrefix("#:schema") {
                continue
            }
            output.append(line)
        }

        return output.joined(separator: "\n")
    }

    public static func rewriteImports(
        _ content: String,
        entrypointName: String,
        fullPackageImport: String
    ) -> String {
        let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
        return lines.map { line in
            rewriteImportLine(
                String(line),
                entrypointName: entrypointName,
                fullPackageImport: fullPackageImport
            )
        }.joined(separator: "\n")
    }

    static func rewriteImportLine(
        _ line: String,
        entrypointName: String,
        fullPackageImport: String
    ) -> String {
        guard let importRange = line.range(of: "#import") else {
            return line
        }

        var cursor = importRange.upperBound
        while cursor < line.endIndex && (line[cursor] == " " || line[cursor] == "\t") {
            cursor = line.index(after: cursor)
        }
        guard cursor < line.endIndex, line[cursor] == "\"" else {
            return line
        }

        let quoteStart = cursor
        let targetStart = line.index(after: quoteStart)
        guard let quoteEnd = line[targetStart...].firstIndex(of: "\"") else {
            return line
        }

        let target = String(line[targetStart..<quoteEnd])
        guard shouldRewriteImport(target, entrypointName: entrypointName) else {
            return line
        }

        return String(line[..<targetStart]) + fullPackageImport + String(line[quoteEnd...])
    }

    static func shouldRewriteImport(_ target: String, entrypointName: String) -> Bool {
        if target.hasPrefix("/") {
            return String(target.dropFirst()) == entrypointName
        }

        var rest = target[...]
        var sawParent = false
        while rest.hasPrefix("../") {
            sawParent = true
            rest = rest.dropFirst(3)
        }

        return sawParent && String(rest) == entrypointName
    }

    // MARK: - Exclusion & Glob Matching (.gitignore semantics)

    public static func shouldExclude(
        relPath: String,
        isDirectory: Bool,
        patterns: [String]
    ) -> Bool {
        let normalizedRel = normalizeToPosix(relPath)

        for pattern in patterns {
            let trimmed = pattern.trimmingCharacters(in: CharacterSet(charactersIn: " \t\r\n"))
            if trimmed.isEmpty || trimmed.hasPrefix("#") {
                continue
            }

            let normalizedPattern = normalizeToPosix(trimmed)
            if pathMatchesPattern(
                normalizedRel: normalizedRel,
                isDirectory: isDirectory,
                pattern: normalizedPattern
            ) {
                return true
            }
        }

        return false
    }

    public static func pathMatchesPattern(
        normalizedRel: String,
        isDirectory: Bool,
        pattern: String
    ) -> Bool {
        guard !pattern.isEmpty else { return false }

        let isDirOnly = pattern.hasSuffix("/")
        let patNoTrailing = isDirOnly ? String(pattern.dropLast()) : pattern
        guard !patNoTrailing.isEmpty else { return false }

        let isAnchored = patNoTrailing.contains("/")
        let pat = patNoTrailing.hasPrefix("/") ? String(patNoTrailing.dropFirst()) : patNoTrailing

        if isAnchored {
            if globMatch(pattern: pat, candidate: normalizedRel) {
                if !isDirOnly || isDirectory { return true }
            }

            // Also matches if any parent directory of normalizedRel matches the pattern.
            var searchStart = normalizedRel.startIndex
            while let slashIdx = normalizedRel[searchStart...].firstIndex(of: "/") {
                let parentPrefix = String(normalizedRel[..<slashIdx])
                if globMatch(pattern: pat, candidate: parentPrefix) {
                    return true
                }
                searchStart = normalizedRel.index(after: slashIdx)
            }

            return false
        } else {
            let basename: String
            if let lastSlash = normalizedRel.lastIndex(of: "/") {
                basename = String(normalizedRel[normalizedRel.index(after: lastSlash)...])
            } else {
                basename = normalizedRel
            }

            if globMatch(pattern: pat, candidate: basename) {
                if !isDirOnly || isDirectory { return true }
            }

            let segments = normalizedRel.split(separator: "/", omittingEmptySubsequences: false)
            if segments.count > 1 {
                for segment in segments.dropLast() {
                    if globMatch(pattern: pat, candidate: String(segment)) {
                        return true
                    }
                }
            }

            return false
        }
    }

    public static func globMatch(pattern: String, candidate: String) -> Bool {
        let pBytes = Array(pattern.utf8)
        let cBytes = Array(candidate.utf8)
        return globMatchInner(pBytes, 0, cBytes, 0)
    }

    private static func globMatchInner(
        _ pattern: [UInt8],
        _ pStart: Int,
        _ candidate: [UInt8],
        _ cStart: Int
    ) -> Bool {
        var pIndex = pStart
        var cIndex = cStart

        while pIndex < pattern.count {
            if pattern[pIndex] == UInt8(ascii: "*") {
                return matchStar(pattern, pIndex, candidate, cIndex)
            }
            guard let consumed = matchToken(pattern, pIndex, candidate, cIndex) else {
                return false
            }
            pIndex += consumed
            cIndex += 1
        }

        return cIndex >= candidate.count
    }

    private static func matchStar(
        _ pattern: [UInt8],
        _ starIndex: Int,
        _ candidate: [UInt8],
        _ cStart: Int
    ) -> Bool {
        let crossesSeparators =
            starIndex + 1 < pattern.count && pattern[starIndex + 1] == UInt8(ascii: "*")

        var rest = starIndex + 1
        while crossesSeparators && rest < pattern.count && pattern[rest] == UInt8(ascii: "*") {
            rest += 1
        }

        var cIndex = cStart
        while true {
            if globMatchInner(pattern, rest, candidate, cIndex) {
                return true
            }
            if cIndex >= candidate.count {
                return false
            }
            if !crossesSeparators && candidate[cIndex] == UInt8(ascii: "/") {
                return false
            }
            cIndex += 1
        }
    }

    private static func matchToken(
        _ pattern: [UInt8],
        _ pIndex: Int,
        _ candidate: [UInt8],
        _ cIndex: Int
    ) -> Int? {
        guard cIndex < candidate.count else { return nil }
        let byte = candidate[cIndex]

        switch pattern[pIndex] {
        case UInt8(ascii: "?"):
            return byte == UInt8(ascii: "/") ? nil : 1
        case UInt8(ascii: "["):
            return matchClassToken(pattern, pIndex, byte)
        default:
            return pattern[pIndex] == byte ? 1 : nil
        }
    }

    private static func matchClassToken(_ pattern: [UInt8], _ pIndex: Int, _ byte: UInt8) -> Int? {
        guard let end = findClassEnd(pattern, pIndex) else { return nil }
        if byte == UInt8(ascii: "/") || !matchClass(Array(pattern[pIndex...end]), byte) {
            return nil
        }
        return end + 1 - pIndex
    }

    private static func findClassEnd(_ pattern: [UInt8], _ index: Int) -> Int? {
        var cursor = index + 1
        if cursor < pattern.count && pattern[cursor] == UInt8(ascii: "!") {
            cursor += 1
        }
        while cursor < pattern.count {
            if pattern[cursor] == UInt8(ascii: "]") {
                return cursor
            }
            cursor += 1
        }
        return nil
    }

    private static func matchClass(_ classPattern: [UInt8], _ byte: UInt8) -> Bool {
        let negated = classPattern.count >= 3 && classPattern[1] == UInt8(ascii: "!")
        var matched = false
        var index = negated ? 2 : 1
        while index + 1 < classPattern.count {
            if classPattern[index] == UInt8(ascii: "]") {
                break
            }
            if classPattern[index] == byte {
                matched = true
                break
            }
            index += 1
        }
        return negated ? !matched : matched
    }

    public static func normalizeToPosix(_ path: String) -> String {
        #if os(Windows)
            return path.replacingOccurrences(of: "\\", with: "/")
        #else
            return path
        #endif
    }

    // MARK: - Git & Discovery

    public static func cloneRepository(source: GitSource, into cloneDir: String) throws {
        var args = ["clone", "--depth", "1"]
        if let gitRef = source.gitRef {
            args.append(contentsOf: ["--branch", gitRef])
        }
        args.append(contentsOf: [source.repoURLForClone, cloneDir])

        try runProcessChecked(
            program: "git",
            arguments: args,
            failureMessage: "Failed to clone repository.",
            includeStdoutOnError: false
        )
    }

    /// Recursively collects all `typst.toml` files under `dirPath`, skipping `.git` directories.
    public static func collectTypstTomlFiles(in dirPath: String) throws -> [String] {
        var results: [String] = []
        try collectTypstTomlFilesRecursive(in: dirPath, out: &results)
        return results
    }

    private static func collectTypstTomlFilesRecursive(
        in dirPath: String,
        out: inout [String]
    ) throws {
        let fm = FileManager.default
        let entries = try fm.contentsOfDirectory(atPath: dirPath).sorted()

        for name in entries {
            let childPath = TypstPaths.joinPath([dirPath, name])
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: childPath, isDirectory: &isDir) else { continue }

            if isDir.boolValue {
                if name == ".git" { continue }
                try collectTypstTomlFilesRecursive(in: childPath, out: &out)
            } else if name == "typst.toml" {
                out.append(childPath)
            }
        }
    }

    public static func relativeParentDir(root: String, filePath: String) -> String {
        let parent = URL(fileURLWithPath: filePath).deletingLastPathComponent().path
        return relativePath(from: root, to: parent)
    }

    public static func relativePath(from base: String, to target: String) -> String {
        let baseURL = URL(fileURLWithPath: base).standardizedFileURL
        let targetURL = URL(fileURLWithPath: target).standardizedFileURL

        let baseComponents = baseURL.pathComponents
        let targetComponents = targetURL.pathComponents

        var common = 0
        while common < baseComponents.count && common < targetComponents.count {
            #if os(Windows)
                let eq = baseComponents[common].caseInsensitiveCompare(targetComponents[common]) == .orderedSame
            #else
                let eq = baseComponents[common] == targetComponents[common]
            #endif
            if !eq { break }
            common += 1
        }

        let upCount = baseComponents.count - common
        let down = Array(targetComponents[common...])
        let parts = Array(repeating: "..", count: upCount) + down

        if parts.isEmpty {
            return ""
        }
        return TypstPaths.joinPath(parts)
    }

    // MARK: - Filesystem Helpers

    public static func fileExists(_ path: String) -> Bool {
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
    }

    public static func dirExists(_ path: String) -> Bool {
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && isDir.boolValue
    }

    public static func realPath(_ path: String) -> String {
        URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path
    }

    public static func createTempDirectory(prefix: String, under baseDir: String = ".voila-tmp") throws -> String {
        let fm = FileManager.default
        try fm.createDirectory(atPath: baseDir, withIntermediateDirectories: true)
        let dirPath = TypstPaths.joinPath([baseDir, "\(prefix)\(UUID().uuidString.lowercased())"])
        try fm.createDirectory(atPath: dirPath, withIntermediateDirectories: true)
        return dirPath
    }

    public static func removeTempDirectory(_ path: String) {
        try? FileManager.default.removeItem(atPath: path)
    }

    public static func promptSelection(maxChoice: Int) throws -> Int {
        TerminalUI.writeStdout("Enter number (1-\(maxChoice)): ")
        guard let line = readLine(strippingNewline: true) else {
            throw VoilaError.failure(message: "Invalid choice.")
        }
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let choice = Int(trimmed), choice >= 1, choice <= maxChoice else {
            throw VoilaError.failure(message: "Invalid choice.")
        }
        return choice
    }

    // MARK: - Subprocess Execution

    struct ProcessResult {
        let exitCode: Int32
        let stdout: String
        let stderr: String
    }

    static func resolveExecutable(_ program: String) -> URL? {
        let fm = FileManager.default
        if program.contains("/") || program.contains("\\") {
            return fm.isExecutableFile(atPath: program) ? URL(fileURLWithPath: program) : nil
        }

        let env = ProcessInfo.processInfo.environment
        #if os(Windows)
            let pathKey = env.keys.first { $0.caseInsensitiveCompare("PATH") == .orderedSame } ?? "PATH"
            let pathValue = env[pathKey] ?? ""
            let pathSep: Character = ";"
            let pathextKey = env.keys.first { $0.caseInsensitiveCompare("PATHEXT") == .orderedSame } ?? "PATHEXT"
            let extensions = (env[pathextKey] ?? ".EXE;.CMD;.BAT;.COM")
                .split(separator: ";")
                .map { String($0).lowercased() }
        #else
            let pathValue = env["PATH"] ?? ""
            let pathSep: Character = ":"
            let extensions = [""]
        #endif

        for dir in pathValue.split(separator: pathSep) where !dir.isEmpty {
            let dirStr = String(dir)
            let direct = TypstPaths.joinPath([dirStr, program])
            if fileExists(direct) && fm.isExecutableFile(atPath: direct) {
                return URL(fileURLWithPath: direct)
            }
            #if os(Windows)
                let lowerProg = program.lowercased()
                let hasExt = extensions.contains { lowerProg.hasSuffix($0) }
                if !hasExt {
                    for ext in extensions {
                        let candidate = TypstPaths.joinPath([dirStr, program + ext])
                        if fileExists(candidate) {
                            return URL(fileURLWithPath: candidate)
                        }
                    }
                }
            #endif
        }

        return nil
    }

    static func runProcess(executable: URL, arguments: [String]) throws -> ProcessResult {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        try process.run()

        // Read both pipes before waiting to prevent deadlocks when output exceeds OS pipe buffer.
        let group = DispatchGroup()
        let stdoutBox = Mutex(Data())
        let stderrBox = Mutex(Data())
        let stdoutHandle = stdoutPipe.fileHandleForReading
        let stderrHandle = stderrPipe.fileHandleForReading

        group.enter()
        DispatchQueue.global().async {
            let data = stdoutHandle.readDataToEndOfFile()
            stdoutBox.withLock { $0 = data }
            group.leave()
        }

        group.enter()
        DispatchQueue.global().async {
            let data = stderrHandle.readDataToEndOfFile()
            stderrBox.withLock { $0 = data }
            group.leave()
        }

        process.waitUntilExit()
        group.wait()

        let stdoutData = stdoutBox.withLock { $0 }
        let stderrData = stderrBox.withLock { $0 }

        return ProcessResult(
            exitCode: process.terminationStatus,
            stdout: String(data: stdoutData, encoding: .utf8) ?? "",
            stderr: String(data: stderrData, encoding: .utf8) ?? ""
        )
    }

    static func runProcessChecked(
        program: String,
        arguments: [String],
        failureMessage: String,
        includeStdoutOnError: Bool
    ) throws {
        guard let executable = resolveExecutable(program) else {
            throw VoilaError.failure(
                message: "'\(program)' was not found on PATH.",
                detail: "Install it and make sure it is available on PATH."
            )
        }

        let result: ProcessResult
        do {
            result = try runProcess(executable: executable, arguments: arguments)
        } catch {
            throw VoilaError.failure(message: "Failed to launch process:", detail: program)
        }

        if result.exitCode != 0 {
            if includeStdoutOnError {
                var raw: [String] = []
                if !result.stdout.isEmpty { raw.append(result.stdout) }
                if !result.stderr.isEmpty { raw.append(result.stderr) }
                throw VoilaError.failure(message: failureMessage, rawOutputs: raw)
            } else {
                if !result.stderr.isEmpty {
                    throw VoilaError.failure(message: failureMessage, rawOutputs: [result.stderr])
                } else {
                    throw VoilaError.failure(message: failureMessage)
                }
            }
        }
    }
}
