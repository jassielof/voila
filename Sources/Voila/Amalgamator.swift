import Foundation

/// Options controlling Typst file amalgamation.
public struct AmalgamateOptions: Sendable, Equatable {
    /// Project root used to resolve leading-slash paths (e.g. `"/sections/a.typ"`).
    /// Defaults to the entry file's parent directory.
    public var rootDir: String?
    /// Whether to embed assets (`image`, `bibliography`, `json`, `yaml`, `csv`, `toml`, `xml`, `cbor`, `read`).
    public var embedAssets: Bool

    public init(rootDir: String? = nil, embedAssets: Bool = true) {
        self.rootDir = rootDir
        self.embedAssets = embedAssets
    }
}

/// Amalgamates a multi-file Typst project into a single self-contained `.typ` file.
///
/// - Package imports (`@preview/...`, `@local/...`, etc.) are preserved untouched.
/// - Local `#include` directives are recursively inlined in scoped content blocks.
/// - Local `#import` directives are hoisted once in topological order into module dictionaries
///   so shared/diamond imports never cause duplicate declarations.
/// - Static asset references (`image`, `bibliography`, `json`, `yaml`, `csv`, `toml`, `xml`,
///   `cbor`, `read`) are deduplicated and embedded as UTF-8 `bytes(...)` or Z85-decoded `bytes`.
public final class Amalgamator {
    private struct Edit {
        let start: Int
        let end: Int
        let replacement: String
    }

    private struct HoistedModule {
        let varName: String
        let exports: [String]
        let code: String
    }

    private struct EmbeddedAsset {
        let varName: String
        let expression: String
    }

    private enum AssetKind {
        case textBytes
        case binaryBytes
        case utf8String
    }

    private let rootDir: String
    private let options: AmalgamateOptions

    private var needsZ85Helper = false

    // Hoisted local modules, keyed by canonical path.
    private var modulesByPath: [String: HoistedModule] = [:]
    private var moduleOrder: [String] = []
    private var activeImportStack: Set<String> = []

    // Active include stack for cycle detection.
    private var activeIncludeStack: Set<String> = []

    // Deduplicated embedded assets, keyed by "\(canonicalPath)|\(kind)".
    private var assetsByKey: [String: EmbeddedAsset] = [:]
    private var assetOrder: [String] = []

    private init(rootDir: String, options: AmalgamateOptions) {
        self.rootDir = Support.realPath(rootDir)
        self.options = options
    }

    /// Amalgamates the Typst file at `entryFile` and returns the combined Typst source.
    public static func amalgamate(
        entryFile: String,
        options: AmalgamateOptions = AmalgamateOptions()
    ) throws -> String {
        guard Support.fileExists(entryFile) else {
            throw VoilaError.failure(message: "Entry Typst file not found:", detail: entryFile)
        }

        let canonicalEntry = Support.realPath(entryFile)
        let defaultRoot = URL(fileURLWithPath: canonicalEntry).deletingLastPathComponent().path
        let root = options.rootDir ?? defaultRoot

        let engine = Amalgamator(rootDir: root, options: options)
        let body = try engine.processFile(at: canonicalEntry)
        return engine.assembleDocument(body: body)
    }

    // MARK: - Final Assembly

    private func assembleDocument(body: String) -> String {
        var sections: [String] = []

        if needsZ85Helper {
            sections.append(Self.z85HelperSource)
        }

        if !assetOrder.isEmpty {
            let assetLines = assetOrder.compactMap { key -> String? in
                guard let asset = assetsByKey[key] else { return nil }
                return "#let \(asset.varName) = \(asset.expression)"
            }
            sections.append(assetLines.joined(separator: "\n"))
        }

        if !moduleOrder.isEmpty {
            let moduleBlocks = moduleOrder.compactMap { path -> String? in
                guard let mod = modulesByPath[path] else { return nil }
                return "#let \(mod.varName) = {\n\(mod.code)\n}"
            }
            sections.append(moduleBlocks.joined(separator: "\n\n"))
        }

        sections.append(body)
        return sections.joined(separator: "\n\n")
    }

    /// Standard Z85 alphabet (85 printable ASCII characters, excluding `"` and `\`).
    private static let z85Alphabet = Array(
        "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#".utf8
    )

    /// Encodes arbitrary binary data into Z85 (5 ASCII chars per 4 bytes, zero-padded on the final chunk).
    public static func encodeZ85(_ data: Data) -> String {
        guard !data.isEmpty else { return "" }
        let bytes = Array(data)
        let fullCount = bytes.count
        let paddedCount = ((fullCount + 3) / 4) * 4
        var out: [UInt8] = []
        out.reserveCapacity((paddedCount / 4) * 5)

        var i = 0
        while i < paddedCount {
            let b0 = UInt32(i < fullCount ? bytes[i] : 0)
            let b1 = UInt32(i + 1 < fullCount ? bytes[i + 1] : 0)
            let b2 = UInt32(i + 2 < fullCount ? bytes[i + 2] : 0)
            let b3 = UInt32(i + 3 < fullCount ? bytes[i + 3] : 0)
            var v = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3

            let c4 = Int(v % 85); v /= 85
            let c3 = Int(v % 85); v /= 85
            let c2 = Int(v % 85); v /= 85
            let c1 = Int(v % 85); v /= 85
            let c0 = Int(v)

            out.append(z85Alphabet[c0])
            out.append(z85Alphabet[c1])
            out.append(z85Alphabet[c2])
            out.append(z85Alphabet[c3])
            out.append(z85Alphabet[c4])
            i += 4
        }

        return String(decoding: out, as: UTF8.self)
    }

    /// Fast, branchless pure-Typst Z85 decoder using `array.chunks(5)` and native `int.to-bytes`.
    /// Avoids Typst's 10,000-iteration `while` loop limit and hoists the lookup table once.
    private static let z85HelperSource = """
        #let __voila_z85_lut = {
          let t = (0,) * 128
          for (i, b) in array(bytes("0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#")).enumerate() { t.at(b) = i }
          t
        }
        #let __voila_z85(s, len) = {
          if len == 0 { return bytes(()) }
          let lut = __voila_z85_lut
          array(bytes(s)).chunks(5).map(c => ((((lut.at(c.at(0)) * 85 + lut.at(c.at(1))) * 85 + lut.at(c.at(2))) * 85 + lut.at(c.at(3))) * 85 + lut.at(c.at(4))).to-bytes(endian: "big", size: 4)).join().slice(0, len)
        }
        """

    // MARK: - File Processing

    private func processFile(at canonicalPath: String) throws -> String {
        let source = try String(contentsOfFile: canonicalPath, encoding: .utf8)
        let utf8 = Array(source.utf8)
        let tree = try TypstSyntax.parse(source, isCode: false)
        let currentDir = URL(fileURLWithPath: canonicalPath).deletingLastPathComponent().path

        var edits: [Edit] = []
        var moduleNamespaces: Set<String> = []
        try collectEdits(
            in: tree,
            utf8: utf8,
            currentDir: currentDir,
            inMarkup: true,
            moduleNamespaces: &moduleNamespaces,
            edits: &edits
        )

        return applyEdits(edits, to: utf8)
    }

    // MARK: - CST Traversal & Edit Collection

    private func collectEdits(
        in node: SyntaxNode,
        utf8: [UInt8],
        currentDir: String,
        inMarkup: Bool,
        moduleNamespaces: inout Set<String>,
        edits: inout [Edit]
    ) throws {
        // Never rewrite inside comments, raw blocks, string literals, or math equations.
        switch node.kind {
        case "LineComment", "BlockComment", "Raw", "Str", "Equation":
            return
        default:
            break
        }

        // Handle markup-level `#include`, `#import`, asset calls, and module-dict method calls.
        if node.kind == "Markup" {
            var i = 0
            while i < node.children.count {
                let child = node.children[i]
                if child.kind == "Hash", i + 1 < node.children.count {
                    let next = node.children[i + 1]
                    if next.kind == "ModuleInclude" {
                        if let edit = try rewriteInclude(
                            node: next,
                            spanStart: child.start,
                            spanEnd: next.end,
                            isMarkupPrefixed: true,
                            currentDir: currentDir
                        ) {
                            edits.append(edit)
                            i += 2
                            continue
                        }
                    } else if next.kind == "ModuleImport" {
                        if let edit = try rewriteImport(
                            node: next,
                            spanStart: child.start,
                            spanEnd: next.end,
                            isMarkupPrefixed: true,
                            currentDir: currentDir,
                            moduleNamespaces: &moduleNamespaces
                        ) {
                            edits.append(edit)
                            i += 2
                            continue
                        }
                    } else if next.kind == "FuncCall" {
                        if options.embedAssets,
                           let edit = try rewriteAssetCall(
                               node: next,
                               utf8: utf8,
                               isMarkupPrefixed: true,
                               hashStart: child.start,
                               currentDir: currentDir
                           )
                        {
                            edits.append(edit)
                            i += 2
                            continue
                        }
                        if let edit = rewriteModuleMethodCall(
                            node: next,
                            utf8: utf8,
                            moduleNamespaces: moduleNamespaces
                        ) {
                            edits.append(edit)
                            // Still visit arguments inside the call for nested assets/calls.
                            if let args = next.children.first(where: { $0.kind == "Args" }) {
                                try collectEdits(
                                    in: args,
                                    utf8: utf8,
                                    currentDir: currentDir,
                                    inMarkup: false,
                                    moduleNamespaces: &moduleNamespaces,
                                    edits: &edits
                                )
                            }
                            i += 2
                            continue
                        }
                    }
                }

                try collectEdits(
                    in: child,
                    utf8: utf8,
                    currentDir: currentDir,
                    inMarkup: true,
                    moduleNamespaces: &moduleNamespaces,
                    edits: &edits
                )
                i += 1
            }
            return
        }

        // Code-mode include / import / asset calls / module-dict method calls.
        if node.kind == "ModuleInclude" {
            if let edit = try rewriteInclude(
                node: node,
                spanStart: node.start,
                spanEnd: node.end,
                isMarkupPrefixed: false,
                currentDir: currentDir
            ) {
                edits.append(edit)
                return
            }
        } else if node.kind == "ModuleImport" {
            if let edit = try rewriteImport(
                node: node,
                spanStart: node.start,
                spanEnd: node.end,
                isMarkupPrefixed: false,
                currentDir: currentDir,
                moduleNamespaces: &moduleNamespaces
            ) {
                edits.append(edit)
                return
            }
        } else if node.kind == "FuncCall" {
            if options.embedAssets,
               let edit = try rewriteAssetCall(
                   node: node,
                   utf8: utf8,
                   isMarkupPrefixed: false,
                   hashStart: nil,
                   currentDir: currentDir
               )
            {
                edits.append(edit)
                return
            }
            if let edit = rewriteModuleMethodCall(
                node: node,
                utf8: utf8,
                moduleNamespaces: moduleNamespaces
            ) {
                edits.append(edit)
                if let args = node.children.first(where: { $0.kind == "Args" }) {
                    try collectEdits(
                        in: args,
                        utf8: utf8,
                        currentDir: currentDir,
                        inMarkup: false,
                        moduleNamespaces: &moduleNamespaces,
                        edits: &edits
                    )
                }
                return
            }
        }

        let childInMarkup = node.kind == "ContentBlock" ? true : inMarkup
        for child in node.children {
            try collectEdits(
                in: child,
                utf8: utf8,
                currentDir: currentDir,
                inMarkup: childInMarkup,
                moduleNamespaces: &moduleNamespaces,
                edits: &edits
            )
        }
    }

    /// In Typst, calling a function stored in a dictionary requires `(dict.fn)(args)` rather
    /// than `dict.fn(args)`. Rewrites `mod.fn(...)` -> `(mod.fn)(...)` for rewritten local modules.
    private func rewriteModuleMethodCall(
        node: SyntaxNode,
        utf8: [UInt8],
        moduleNamespaces: Set<String>
    ) -> Edit? {
        guard !moduleNamespaces.isEmpty,
              let fieldAccess = node.children.first(where: { $0.kind == "FieldAccess" }),
              let targetIdent = fieldAccess.children.first(where: { $0.kind == "Ident" })?.text,
              moduleNamespaces.contains(targetIdent)
        else {
            return nil
        }

        let fieldSlice = fieldAccess.sourceSlice(in: utf8)
        return Edit(start: fieldAccess.start, end: fieldAccess.end, replacement: "(\(fieldSlice))")
    }

    // MARK: - Include Rewriting

    private func rewriteInclude(
        node: SyntaxNode,
        spanStart: Int,
        spanEnd: Int,
        isMarkupPrefixed: Bool,
        currentDir: String
    ) throws -> Edit? {
        guard let sourcePath = extractModuleSourcePath(from: node) else {
            return nil
        }

        // Never inline namespaced packages (@preview/..., @local/..., etc.).
        if isPackageSpec(sourcePath) {
            return nil
        }

        let resolved = try resolveTypstPath(sourcePath, relativeTo: currentDir)
        guard !activeIncludeStack.contains(resolved) else {
            throw VoilaError.failure(message: "Cyclic #include detected:", detail: resolved)
        }

        activeIncludeStack.insert(resolved)
        defer { activeIncludeStack.remove(resolved) }

        let inlinedContent = try processFile(at: resolved)
        let prefix = isMarkupPrefixed ? "#" : ""
        let replacement = "\(prefix)[\n\(inlinedContent)\n]"
        return Edit(start: spanStart, end: spanEnd, replacement: replacement)
    }

    // MARK: - Smart Import Rewriting & Module Hoisting

    private func rewriteImport(
        node: SyntaxNode,
        spanStart: Int,
        spanEnd: Int,
        isMarkupPrefixed: Bool,
        currentDir: String,
        moduleNamespaces: inout Set<String>
    ) throws -> Edit? {
        guard let sourcePath = extractModuleSourcePath(from: node) else {
            return nil
        }

        // Never inline namespaced packages (@preview/..., @local/..., etc.).
        if isPackageSpec(sourcePath) {
            return nil
        }

        let resolved = try resolveTypstPath(sourcePath, relativeTo: currentDir)
        let hoisted = try hoistModule(at: resolved)

        let parsed = parseImportClause(node: node, sourcePath: sourcePath)
        if let alias = parsed.aliasName {
            moduleNamespaces.insert(alias)
        } else if !parsed.isWildcard && parsed.items.isEmpty {
            moduleNamespaces.insert(parsed.defaultModuleName)
        }

        let hash = isMarkupPrefixed ? "#" : ""
        let replacement = renderImportBinding(
            parsed: parsed,
            module: hoisted,
            hashPrefix: hash
        )
        return Edit(start: spanStart, end: spanEnd, replacement: replacement)
    }

    private func hoistModule(at canonicalPath: String) throws -> HoistedModule {
        if let existing = modulesByPath[canonicalPath] {
            return existing
        }

        guard !activeImportStack.contains(canonicalPath) else {
            throw VoilaError.failure(message: "Cyclic #import detected:", detail: canonicalPath)
        }

        activeImportStack.insert(canonicalPath)
        defer { activeImportStack.remove(canonicalPath) }

        let amalgamatedMarkup = try processFile(at: canonicalPath)
        let moduleTree = try TypstSyntax.parse(amalgamatedMarkup, isCode: false)
        let moduleUtf8 = Array(amalgamatedMarkup.utf8)

        let (codeBody, exports) = convertMarkupModuleToCode(tree: moduleTree, utf8: moduleUtf8)
        let varName = "__voila_mod_\(moduleOrder.count)"

        let exportDict: String
        if exports.isEmpty {
            exportDict = "(:)"
        } else {
            let pairs = exports.map { "\($0): \($0)" }.joined(separator: ", ")
            exportDict = "(\(pairs))"
        }

        let fullCode = codeBody.isEmpty ? "  \(exportDict)" : "\(codeBody)\n  \(exportDict)"
        let hoisted = HoistedModule(varName: varName, exports: exports, code: fullCode)

        modulesByPath[canonicalPath] = hoisted
        moduleOrder.append(canonicalPath)
        return hoisted
    }

    /// Converts a top-level `.typ` module's markup CST into pure Typst code statements
    /// suitable for executing inside `#let __voila_mod_N = { ... }`, while collecting
    /// all top-level exported binding names.
    private func convertMarkupModuleToCode(
        tree: SyntaxNode,
        utf8: [UInt8]
    ) -> (code: String, exports: [String]) {
        var statements: [String] = []
        var exports: [String] = []
        var seenExports: Set<String> = []

        func addExport(_ name: String) {
            guard !name.isEmpty, seenExports.insert(name).inserted else { return }
            exports.append(name)
        }

        var i = 0
        while i < tree.children.count {
            let child = tree.children[i]
            if child.kind == "Hash", i + 1 < tree.children.count {
                let expr = tree.children[i + 1]
                let stmt = expr.sourceSlice(in: utf8).trimmingCharacters(in: .whitespacesAndNewlines)
                if !stmt.isEmpty {
                    statements.append("  \(stmt)")
                }

                // Collect exported identifiers from `let` bindings and re-exported `import` statements.
                if expr.kind == "LetBinding" {
                    for name in extractLetBindingNames(from: expr) {
                        addExport(name)
                    }
                } else if expr.kind == "ModuleImport" {
                    for name in extractImportExportedNames(from: expr) {
                        addExport(name)
                    }
                }

                i += 2
                continue
            }
            i += 1
        }

        return (statements.joined(separator: "\n"), exports)
    }

    private struct ParsedImport {
        var aliasName: String?
        var isWildcard: Bool
        var items: [(original: String, renamed: String?)]
        var defaultModuleName: String
    }

    private func parseImportClause(node: SyntaxNode, sourcePath: String) -> ParsedImport {
        let stem = URL(fileURLWithPath: sourcePath).deletingPathExtension().lastPathComponent
        var result = ParsedImport(
            aliasName: nil,
            isWildcard: false,
            items: [],
            defaultModuleName: stem
        )

        var sawAs = false
        for child in node.children {
            switch child.kind {
            case "As":
                sawAs = true
            case "Ident":
                if sawAs, let name = child.text {
                    result.aliasName = name
                    sawAs = false
                }
            case "Star":
                result.isWildcard = true
            case "ImportItems":
                result.items = extractImportItems(from: child)
            default:
                break
            }
        }

        return result
    }

    private func extractImportItems(from itemsNode: SyntaxNode) -> [(original: String, renamed: String?)] {
        var items: [(String, String?)] = []
        for child in itemsNode.children {
            if child.kind == "ImportItemPath" {
                if let ident = lastIdent(in: child) {
                    items.append((ident, nil))
                }
            } else if child.kind == "RenamedImportItem" {
                var original: String?
                var renamed: String?
                var sawAs = false
                for sub in child.children {
                    if sub.kind == "ImportItemPath" {
                        original = lastIdent(in: sub)
                    } else if sub.kind == "As" {
                        sawAs = true
                    } else if sub.kind == "Ident", sawAs {
                        renamed = sub.text
                    }
                }
                if let original {
                    items.append((original, renamed))
                }
            } else if child.kind == "Ident", let name = child.text {
                items.append((name, nil))
            }
        }
        return items
    }

    private func lastIdent(in node: SyntaxNode) -> String? {
        var last: String?
        for child in node.children where child.kind == "Ident" {
            last = child.text
        }
        return last ?? (node.kind == "Ident" ? node.text : nil)
    }

    private func renderImportBinding(
        parsed: ParsedImport,
        module: HoistedModule,
        hashPrefix: String
    ) -> String {
        if parsed.isWildcard {
            guard !module.exports.isEmpty else { return "" }
            let pairs = module.exports.map { "\($0): \($0)" }.joined(separator: ", ")
            return "\(hashPrefix)let (\(pairs)) = \(module.varName)"
        }

        if !parsed.items.isEmpty {
            let entries = parsed.items.map { item -> String in
                let localName = item.renamed ?? item.original
                return "\(item.original): \(localName)"
            }
            let destructure = "\(hashPrefix)let (\(entries.joined(separator: ", "))) = \(module.varName)"
            if let alias = parsed.aliasName {
                return "\(hashPrefix)let \(alias) = \(module.varName); \(destructure)"
            }
            return destructure
        }

        let bindingName = parsed.aliasName ?? parsed.defaultModuleName
        return "\(hashPrefix)let \(bindingName) = \(module.varName)"
    }

    private func extractLetBindingNames(from letNode: SyntaxNode) -> [String] {
        // Skip the `Let` keyword and inspect the binding pattern before `Eq` or `Params`.
        var names: [String] = []
        for child in letNode.children {
            if child.kind == "Eq" { break }
            switch child.kind {
            case "Ident":
                if let name = child.text { names.append(name) }
            case "Closure":
                // `#let f(x) = ...` parses with `Closure` whose first `Ident` is the function name.
                if let firstIdent = child.children.first(where: { $0.kind == "Ident" })?.text {
                    names.append(firstIdent)
                }
            case "Destructuring":
                collectDestructuringNames(from: child, into: &names)
            default:
                break
            }
        }
        return names
    }

    private func collectDestructuringNames(from node: SyntaxNode, into names: inout [String]) {
        for child in node.children {
            switch child.kind {
            case "Ident":
                if let name = child.text { names.append(name) }
            case "Named":
                // In `(key: alias)`, the bound identifier is the value (last `Ident`), not the key.
                let idents = child.children.filter { $0.kind == "Ident" }
                if let bound = idents.last?.text {
                    names.append(bound)
                }
            case "Destructuring":
                collectDestructuringNames(from: child, into: &names)
            default:
                break
            }
        }
    }

    private func extractImportExportedNames(from importNode: SyntaxNode) -> [String] {
        var names: [String] = []
        var sawAs = false
        var hasItems = false
        for child in importNode.children {
            switch child.kind {
            case "As":
                sawAs = true
            case "Ident":
                if sawAs, let name = child.text {
                    names.append(name)
                    sawAs = false
                }
            case "ImportItems":
                hasItems = true
                for item in extractImportItems(from: child) {
                    names.append(item.renamed ?? item.original)
                }
            default:
                break
            }
        }
        if !hasItems && names.isEmpty, let path = extractModuleSourcePath(from: importNode) {
            if !isPackageSpec(path) {
                let stem = URL(fileURLWithPath: path).deletingPathExtension().lastPathComponent
                if !stem.isEmpty { names.append(stem) }
            }
        }
        return names
    }

    // MARK: - Asset Serialization & Embedding

    private static let textByteAssetFunctions: Set<String> = [
        "json", "yaml", "csv", "toml", "xml",
    ]

    private func rewriteAssetCall(
        node: SyntaxNode,
        utf8: [UInt8],
        isMarkupPrefixed: Bool,
        hashStart: Int?,
        currentDir: String
    ) throws -> Edit? {
        guard let callee = node.children.first(where: { $0.kind == "Ident" })?.text,
              let argsNode = node.children.first(where: { $0.kind == "Args" })
        else {
            return nil
        }

        // Find the first positional argument (ignore parentheses, commas, whitespace, named args).
        let positionalArgs = extractPositionalArgs(from: argsNode)
        guard let firstArg = positionalArgs.first else {
            return nil
        }

        if callee == "image" {
            guard let path = firstArg.unquotedStringValue(), !isPackageSpec(path) else {
                return nil
            }
            let resolved = try resolveTypstPath(path, relativeTo: currentDir)
            let ext = URL(fileURLWithPath: resolved).pathExtension.lowercased()
            let kind: AssetKind = (ext == "svg") ? .textBytes : .binaryBytes
            let varName = try embedAsset(at: resolved, kind: kind)
            return Edit(start: firstArg.start, end: firstArg.end, replacement: varName)
        }

        if callee == "bibliography" {
            if let path = firstArg.unquotedStringValue(), !isPackageSpec(path) {
                let resolved = try resolveTypstPath(path, relativeTo: currentDir)
                let varName = try embedAsset(at: resolved, kind: .textBytes)
                return Edit(start: firstArg.start, end: firstArg.end, replacement: varName)
            }
            // Handle `bibliography(("a.bib", "b.bib"))`.
            if firstArg.kind == "Array" {
                let strNodes = firstArg.children.filter { $0.kind == "Str" }
                if !strNodes.isEmpty {
                    var embeddedVars: [String] = []
                    for strNode in strNodes {
                        guard let path = strNode.unquotedStringValue(), !isPackageSpec(path) else {
                            return nil
                        }
                        let resolved = try resolveTypstPath(path, relativeTo: currentDir)
                        embeddedVars.append(try embedAsset(at: resolved, kind: .textBytes))
                    }
                    let arrayReplacement = "(\(embeddedVars.joined(separator: ", ")))"
                    return Edit(start: firstArg.start, end: firstArg.end, replacement: arrayReplacement)
                }
            }
            return nil
        }

        if Self.textByteAssetFunctions.contains(callee) {
            guard let path = firstArg.unquotedStringValue(), !isPackageSpec(path) else {
                return nil
            }
            let resolved = try resolveTypstPath(path, relativeTo: currentDir)
            let varName = try embedAsset(at: resolved, kind: .textBytes)
            return Edit(start: firstArg.start, end: firstArg.end, replacement: varName)
        }

        if callee == "cbor" {
            guard let path = firstArg.unquotedStringValue(), !isPackageSpec(path) else {
                return nil
            }
            let resolved = try resolveTypstPath(path, relativeTo: currentDir)
            let varName = try embedAsset(at: resolved, kind: .binaryBytes)
            return Edit(start: firstArg.start, end: firstArg.end, replacement: varName)
        }

        if callee == "read" {
            guard let path = firstArg.unquotedStringValue(), !isPackageSpec(path) else {
                return nil
            }
            let resolved = try resolveTypstPath(path, relativeTo: currentDir)
            let isBinary = hasNamedArg(argsNode, name: "encoding", valueKind: "None")
            let varName = try embedAsset(at: resolved, kind: isBinary ? .binaryBytes : .utf8String)
            // Replace the entire `read(...)` call with the embedded asset variable!
            let fullStart = isMarkupPrefixed ? (hashStart ?? node.start) : node.start
            let replacement = isMarkupPrefixed ? "#\(varName)" : varName
            return Edit(start: fullStart, end: node.end, replacement: replacement)
        }

        return nil
    }

    private func embedAsset(at canonicalPath: String, kind: AssetKind) throws -> String {
        let key = "\(canonicalPath)|\(kind)"
        if let existing = assetsByKey[key] {
            return existing.varName
        }

        let data = try Data(contentsOf: URL(fileURLWithPath: canonicalPath))
        let varName = "__voila_asset_\(assetOrder.count)"
        let expression: String

        switch kind {
        case .utf8String:
            guard let text = String(data: data, encoding: .utf8) else {
                throw VoilaError.failure(
                    message: "Asset is not valid UTF-8:",
                    detail: canonicalPath
                )
            }
            expression = escapeTypstString(text)
        case .textBytes:
            if let text = String(data: data, encoding: .utf8) {
                expression = "bytes(\(escapeTypstString(text)))"
            } else {
                needsZ85Helper = true
                expression = "__voila_z85(\"\(Self.encodeZ85(data))\", \(data.count))"
            }
        case .binaryBytes:
            needsZ85Helper = true
            expression = "__voila_z85(\"\(Self.encodeZ85(data))\", \(data.count))"
        }

        let asset = EmbeddedAsset(varName: varName, expression: expression)
        assetsByKey[key] = asset
        assetOrder.append(key)
        return varName
    }

    private func extractPositionalArgs(from argsNode: SyntaxNode) -> [SyntaxNode] {
        var result: [SyntaxNode] = []
        for child in argsNode.children {
            switch child.kind {
            case "LeftParen", "RightParen", "Comma", "Space", "LineComment", "BlockComment", "Named", "Spread":
                continue
            default:
                result.append(child)
            }
        }
        return result
    }

    private func hasNamedArg(_ argsNode: SyntaxNode, name: String, valueKind: String) -> Bool {
        for child in argsNode.children where child.kind == "Named" {
            let ident = child.children.first(where: { $0.kind == "Ident" })?.text
            if ident == name, child.children.contains(where: { $0.kind == valueKind }) {
                return true
            }
        }
        return false
    }

    // MARK: - Helpers

    private func extractModuleSourcePath(from node: SyntaxNode) -> String? {
        for child in node.children {
            if child.kind == "Str" {
                return child.unquotedStringValue()
            }
        }
        return nil
    }

    private func isPackageSpec(_ path: String) -> Bool {
        path.hasPrefix("@")
    }

    private func resolveTypstPath(_ rawPath: String, relativeTo currentDir: String) throws -> String {
        let candidate: String
        if rawPath.hasPrefix("/") {
            let trimmed = String(rawPath.dropFirst())
            candidate = TypstPaths.joinPath([rootDir, trimmed])
        } else {
            candidate = TypstPaths.joinPath([currentDir, rawPath])
        }

        let resolved = Support.realPath(candidate)
        guard Support.fileExists(resolved) else {
            throw VoilaError.failure(
                message: "Referenced file not found:",
                detail: "\(rawPath) (resolved to \(resolved))"
            )
        }
        return resolved
    }

    private func applyEdits(_ edits: [Edit], to utf8: [UInt8]) -> String {
        guard !edits.isEmpty else {
            return String(decoding: utf8, as: UTF8.self)
        }

        let sorted = edits.sorted { $0.start < $1.start }
        var out = Data()
        out.reserveCapacity(utf8.count)

        var cursor = 0
        for edit in sorted {
            guard edit.start >= cursor, edit.end <= utf8.count else { continue }
            if edit.start > cursor {
                out.append(contentsOf: utf8[cursor..<edit.start])
            }
            out.append(contentsOf: edit.replacement.utf8)
            cursor = edit.end
        }
        if cursor < utf8.count {
            out.append(contentsOf: utf8[cursor..<utf8.count])
        }

        return String(decoding: out, as: UTF8.self)
    }

    private func escapeTypstString(_ text: String) -> String {
        var out = "\""
        out.reserveCapacity(text.count + 8)
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\\": out.append("\\\\")
            case "\"": out.append("\\\"")
            case "\n": out.append("\\n")
            case "\r": out.append("\\r")
            case "\t": out.append("\\t")
            default:
                if scalar.value < 0x20 {
                    out.append("\\u{\(String(scalar.value, radix: 16))}")
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        out.append("\"")
        return out
    }
}
