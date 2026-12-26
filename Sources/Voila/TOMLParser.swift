import Foundation

/// Parsed representation of a `typst.toml` package manifest.
public struct PackageManifest: Sendable, Equatable {
    public var package: PackageSection?
    public var template: TemplateSection?

    public init(package: PackageSection? = nil, template: TemplateSection? = nil) {
        self.package = package
        self.template = template
    }

    public static func parse(toml input: String) throws -> PackageManifest {
        let root = try TOMLParser.parse(input)

        let packageSection: PackageSection?
        if case .table(let pkgTable)? = root["package"] {
            packageSection = PackageSection(
                name: pkgTable["name"]?.stringValue,
                version: pkgTable["version"]?.stringValue,
                description: pkgTable["description"]?.stringValue,
                authors: pkgTable["authors"]?.stringArrayValue,
                license: pkgTable["license"]?.stringValue,
                homepage: pkgTable["homepage"]?.stringValue,
                repository: pkgTable["repository"]?.stringValue,
                exclude: pkgTable["exclude"]?.stringArrayValue,
                entrypoint: pkgTable["entrypoint"]?.stringValue,
                compiler: pkgTable["compiler"]?.stringValue
            )
        } else {
            packageSection = nil
        }

        let templateSection: TemplateSection?
        if case .table(let tplTable)? = root["template"] {
            templateSection = TemplateSection(
                path: tplTable["path"]?.stringValue,
                entrypoint: tplTable["entrypoint"]?.stringValue,
                thumbnail: tplTable["thumbnail"]?.stringValue
            )
        } else {
            templateSection = nil
        }

        return PackageManifest(package: packageSection, template: templateSection)
    }
}

public struct PackageSection: Sendable, Equatable {
    public var name: String?
    public var version: String?
    public var description: String?
    public var authors: [String]?
    public var license: String?
    public var homepage: String?
    public var repository: String?
    public var exclude: [String]?
    public var entrypoint: String?
    public var compiler: String?

    public init(
        name: String? = nil,
        version: String? = nil,
        description: String? = nil,
        authors: [String]? = nil,
        license: String? = nil,
        homepage: String? = nil,
        repository: String? = nil,
        exclude: [String]? = nil,
        entrypoint: String? = nil,
        compiler: String? = nil
    ) {
        self.name = name
        self.version = version
        self.description = description
        self.authors = authors
        self.license = license
        self.homepage = homepage
        self.repository = repository
        self.exclude = exclude
        self.entrypoint = entrypoint
        self.compiler = compiler
    }
}

public struct TemplateSection: Sendable, Equatable {
    public var path: String?
    public var entrypoint: String?
    public var thumbnail: String?

    public init(path: String? = nil, entrypoint: String? = nil, thumbnail: String? = nil) {
        self.path = path
        self.entrypoint = entrypoint
        self.thumbnail = thumbnail
    }
}

/// Minimal, spec-faithful TOML value representation for reading `typst.toml` manifests.
public enum TOMLValue: Sendable, Equatable {
    case string(String)
    case int(Int64)
    case float(Double)
    case bool(Bool)
    case array([TOMLValue])
    case table([String: TOMLValue])

    public var stringValue: String? {
        guard case .string(let value) = self else { return nil }
        return value
    }

    public var stringArrayValue: [String]? {
        guard case .array(let items) = self else { return nil }
        return items.compactMap(\.stringValue)
    }
}

public enum TOMLParseError: Error, Equatable, Sendable, CustomStringConvertible {
    case unexpectedCharacter(line: Int, message: String)
    case unterminatedString(line: Int)
    case invalidEscape(line: Int)
    case unexpectedEOF(line: Int)

    public var description: String {
        switch self {
        case .unexpectedCharacter(let line, let message):
            "TOML parse error on line \(line): \(message)"
        case .unterminatedString(let line):
            "TOML parse error on line \(line): unterminated string"
        case .invalidEscape(let line):
            "TOML parse error on line \(line): invalid escape sequence"
        case .unexpectedEOF(let line):
            "TOML parse error on line \(line): unexpected end of file"
        }
    }
}

/// Self-contained TOML 1.0 parser supporting tables, arrays, strings (basic, literal, multiline),
/// inline tables, comments, booleans, and numbers.
public struct TOMLParser {
    private let scalars: [UnicodeScalar]
    private var index: Int = 0
    private var line: Int = 1

    private init(_ input: String) {
        let stripped = input.hasPrefix("\u{FEFF}") ? String(input.dropFirst()) : input
        self.scalars = Array(stripped.unicodeScalars)
    }

    public static func parse(_ input: String) throws -> [String: TOMLValue] {
        var parser = TOMLParser(input)
        return try parser.parseDocument()
    }

    private var isAtEnd: Bool { index >= scalars.count }
    private var current: UnicodeScalar? { isAtEnd ? nil : scalars[index] }

    private func peek(_ offset: Int = 1) -> UnicodeScalar? {
        let target = index + offset
        return target < scalars.count ? scalars[target] : nil
    }

    @discardableResult
    private mutating func advance() -> UnicodeScalar {
        let scalar = scalars[index]
        index += 1
        if scalar == "\n" {
            line += 1
        }
        return scalar
    }

    private mutating func skipHorizontalWhitespace() {
        while let ch = current, ch == " " || ch == "\t" {
            advance()
        }
    }

    private mutating func skipWhitespaceAndComments() {
        while let ch = current {
            if ch == " " || ch == "\t" || ch == "\r" || ch == "\n" {
                advance()
            } else if ch == "#" {
                skipComment()
            } else {
                break
            }
        }
    }

    private mutating func skipComment() {
        while let ch = current, ch != "\n" {
            advance()
        }
    }

    private mutating func skipLineEndingOrComment() throws {
        skipHorizontalWhitespace()
        if current == "#" {
            skipComment()
        }
        if current == "\r" {
            advance()
            if current == "\n" { advance() }
        } else if current == "\n" {
            advance()
        } else if !isAtEnd {
            throw TOMLParseError.unexpectedCharacter(
                line: line,
                message: "expected newline or comment, got '\(current!)'"
            )
        }
    }

    private mutating func parseDocument() throws -> [String: TOMLValue] {
        var root: [String: TOMLValue] = [:]
        var currentTablePath: [String] = []
        var isArrayTable = false

        while true {
            skipWhitespaceAndComments()
            guard let ch = current else { break }

            if ch == "[" {
                advance()
                if current == "[" {
                    advance()
                    isArrayTable = true
                } else {
                    isArrayTable = false
                }

                let keyPath = try parseKeyPath()
                skipHorizontalWhitespace()

                guard current == "]" else {
                    throw TOMLParseError.unexpectedCharacter(line: line, message: "expected ']'")
                }
                advance()
                if isArrayTable {
                    guard current == "]" else {
                        throw TOMLParseError.unexpectedCharacter(line: line, message: "expected ']]'")
                    }
                    advance()
                }
                try skipLineEndingOrComment()

                currentTablePath = keyPath
                if isArrayTable {
                    appendArrayTable(at: keyPath, in: &root)
                } else {
                    ensureTable(at: keyPath, in: &root)
                }
            } else {
                let keyPath = try parseKeyPath()
                skipHorizontalWhitespace()
                guard current == "=" else {
                    throw TOMLParseError.unexpectedCharacter(line: line, message: "expected '='")
                }
                advance()
                skipHorizontalWhitespace()
                let value = try parseValue()
                try skipLineEndingOrComment()

                if isArrayTable {
                    setInLastArrayTable(tablePath: currentTablePath, keyPath: keyPath, value: value, in: &root)
                } else {
                    setValue(value, at: currentTablePath + keyPath, in: &root)
                }
            }
        }

        return root
    }

    private mutating func parseKeyPath() throws -> [String] {
        var parts: [String] = []
        while true {
            skipHorizontalWhitespace()
            parts.append(try parseKeySegment())
            skipHorizontalWhitespace()
            if current == "." {
                advance()
                continue
            }
            break
        }
        return parts
    }

    private mutating func parseKeySegment() throws -> String {
        guard let ch = current else {
            throw TOMLParseError.unexpectedEOF(line: line)
        }
        if ch == "\"" {
            return try parseBasicString()
        }
        if ch == "'" {
            return try parseLiteralString()
        }
        var result = ""
        while let c = current, isBareKeyChar(c) {
            result.unicodeScalars.append(c)
            advance()
        }
        guard !result.isEmpty else {
            throw TOMLParseError.unexpectedCharacter(line: line, message: "expected key")
        }
        return result
    }

    private func isBareKeyChar(_ c: UnicodeScalar) -> Bool {
        (c >= "A" && c <= "Z")
            || (c >= "a" && c <= "z")
            || (c >= "0" && c <= "9")
            || c == "_"
            || c == "-"
    }

    private mutating func parseValue() throws -> TOMLValue {
        guard let ch = current else {
            throw TOMLParseError.unexpectedEOF(line: line)
        }

        if ch == "\"" {
            if peek(1) == "\"" && peek(2) == "\"" {
                return .string(try parseMultilineBasicString())
            }
            return .string(try parseBasicString())
        }
        if ch == "'" {
            if peek(1) == "'" && peek(2) == "'" {
                return .string(try parseMultilineLiteralString())
            }
            return .string(try parseLiteralString())
        }
        if ch == "[" {
            return .array(try parseArray())
        }
        if ch == "{" {
            return .table(try parseInlineTable())
        }

        return try parseBareValue()
    }

    private mutating func parseBasicString() throws -> String {
        let startLine = line
        advance() // opening "
        var result = ""
        while let ch = current {
            if ch == "\"" {
                advance()
                return result
            }
            if ch == "\n" || ch == "\r" {
                throw TOMLParseError.unterminatedString(line: startLine)
            }
            if ch == "\\" {
                advance()
                result.append(try parseEscapeSequence())
            } else {
                result.unicodeScalars.append(ch)
                advance()
            }
        }
        throw TOMLParseError.unterminatedString(line: startLine)
    }

    private mutating func parseMultilineBasicString() throws -> String {
        let startLine = line
        advance(); advance(); advance() // opening """
        if current == "\r" && peek(1) == "\n" {
            advance(); advance()
        } else if current == "\n" {
            advance()
        }

        var result = ""
        while let ch = current {
            if ch == "\"" && peek(1) == "\"" && peek(2) == "\"" {
                advance(); advance(); advance()
                // Up to 2 extra quotes are allowed as part of the string content.
                while current == "\"" {
                    result.append("\"")
                    advance()
                }
                return result
            }
            if ch == "\\" {
                advance()
                if current == " " || current == "\t" || current == "\r" || current == "\n" {
                    // Line-ending backslash trims whitespace and newlines.
                    while let ws = current, ws == " " || ws == "\t" || ws == "\r" || ws == "\n" {
                        advance()
                    }
                } else {
                    result.append(try parseEscapeSequence())
                }
            } else {
                result.unicodeScalars.append(ch)
                advance()
            }
        }
        throw TOMLParseError.unterminatedString(line: startLine)
    }

    private mutating func parseLiteralString() throws -> String {
        let startLine = line
        advance() // opening '
        var result = ""
        while let ch = current {
            if ch == "'" {
                advance()
                return result
            }
            if ch == "\n" || ch == "\r" {
                throw TOMLParseError.unterminatedString(line: startLine)
            }
            result.unicodeScalars.append(ch)
            advance()
        }
        throw TOMLParseError.unterminatedString(line: startLine)
    }

    private mutating func parseMultilineLiteralString() throws -> String {
        let startLine = line
        advance(); advance(); advance() // opening '''
        if current == "\r" && peek(1) == "\n" {
            advance(); advance()
        } else if current == "\n" {
            advance()
        }

        var result = ""
        while let ch = current {
            if ch == "'" && peek(1) == "'" && peek(2) == "'" {
                advance(); advance(); advance()
                while current == "'" {
                    result.append("'")
                    advance()
                }
                return result
            }
            result.unicodeScalars.append(ch)
            advance()
        }
        throw TOMLParseError.unterminatedString(line: startLine)
    }

    private mutating func parseEscapeSequence() throws -> String {
        guard let esc = current else {
            throw TOMLParseError.invalidEscape(line: line)
        }
        advance()
        switch esc {
        case "b": return "\u{0008}"
        case "t": return "\t"
        case "n": return "\n"
        case "f": return "\u{000C}"
        case "r": return "\r"
        case "\"": return "\""
        case "\\": return "\\"
        case "u": return try parseUnicodeEscape(digits: 4)
        case "U": return try parseUnicodeEscape(digits: 8)
        default:
            throw TOMLParseError.invalidEscape(line: line)
        }
    }

    private mutating func parseUnicodeEscape(digits: Int) throws -> String {
        var hex = ""
        for _ in 0..<digits {
            guard let ch = current else {
                throw TOMLParseError.invalidEscape(line: line)
            }
            hex.unicodeScalars.append(ch)
            advance()
        }
        guard let value = UInt32(hex, radix: 16), let scalar = UnicodeScalar(value) else {
            throw TOMLParseError.invalidEscape(line: line)
        }
        return String(scalar)
    }

    private mutating func parseArray() throws -> [TOMLValue] {
        advance() // opening [
        var items: [TOMLValue] = []
        while true {
            skipWhitespaceAndComments()
            guard let ch = current else {
                throw TOMLParseError.unexpectedEOF(line: line)
            }
            if ch == "]" {
                advance()
                return items
            }
            items.append(try parseValue())
            skipWhitespaceAndComments()
            if current == "," {
                advance()
                continue
            }
            if current == "]" {
                advance()
                return items
            }
            throw TOMLParseError.unexpectedCharacter(line: line, message: "expected ',' or ']' in array")
        }
    }

    private mutating func parseInlineTable() throws -> [String: TOMLValue] {
        advance() // opening {
        var table: [String: TOMLValue] = [:]
        skipHorizontalWhitespace()
        if current == "}" {
            advance()
            return table
        }
        while true {
            skipHorizontalWhitespace()
            let keyPath = try parseKeyPath()
            skipHorizontalWhitespace()
            guard current == "=" else {
                throw TOMLParseError.unexpectedCharacter(line: line, message: "expected '=' in inline table")
            }
            advance()
            skipHorizontalWhitespace()
            let value = try parseValue()
            setValue(value, at: keyPath, in: &table)
            skipHorizontalWhitespace()
            if current == "," {
                advance()
                continue
            }
            if current == "}" {
                advance()
                return table
            }
            throw TOMLParseError.unexpectedCharacter(line: line, message: "expected ',' or '}' in inline table")
        }
    }

    private mutating func parseBareValue() throws -> TOMLValue {
        var raw = ""
        while let ch = current,
              ch != " " && ch != "\t" && ch != "\r" && ch != "\n"
              && ch != "#" && ch != "," && ch != "]" && ch != "}" {
            raw.unicodeScalars.append(ch)
            advance()
        }
        guard !raw.isEmpty else {
            throw TOMLParseError.unexpectedCharacter(line: line, message: "expected value")
        }

        if raw == "true" { return .bool(true) }
        if raw == "false" { return .bool(false) }

        let cleaned = raw.replacingOccurrences(of: "_", with: "")
        if let intVal = Int64(cleaned) {
            return .int(intVal)
        }
        if let floatVal = Double(cleaned) {
            return .float(floatVal)
        }
        // Fallback (e.g. dates/times): preserve as string so unknown fields do not break parsing.
        return .string(raw)
    }

    private func ensureTable(at path: [String], in root: inout [String: TOMLValue]) {
        guard let first = path.first else { return }
        if path.count == 1 {
            if root[first] == nil {
                root[first] = .table([:])
            }
            return
        }
        var child: [String: TOMLValue]
        if case .table(let existing)? = root[first] {
            child = existing
        } else {
            child = [:]
        }
        ensureTable(at: Array(path.dropFirst()), in: &child)
        root[first] = .table(child)
    }

    private func setValue(_ value: TOMLValue, at path: [String], in root: inout [String: TOMLValue]) {
        guard let first = path.first else { return }
        if path.count == 1 {
            root[first] = value
            return
        }
        var child: [String: TOMLValue]
        if case .table(let existing)? = root[first] {
            child = existing
        } else {
            child = [:]
        }
        setValue(value, at: Array(path.dropFirst()), in: &child)
        root[first] = .table(child)
    }

    private func appendArrayTable(at path: [String], in root: inout [String: TOMLValue]) {
        guard let first = path.first else { return }
        if path.count == 1 {
            var arr: [TOMLValue]
            if case .array(let existing)? = root[first] {
                arr = existing
            } else {
                arr = []
            }
            arr.append(.table([:]))
            root[first] = .array(arr)
            return
        }
        var child: [String: TOMLValue]
        if case .table(let existing)? = root[first] {
            child = existing
        } else {
            child = [:]
        }
        appendArrayTable(at: Array(path.dropFirst()), in: &child)
        root[first] = .table(child)
    }

    private func setInLastArrayTable(
        tablePath: [String],
        keyPath: [String],
        value: TOMLValue,
        in root: inout [String: TOMLValue]
    ) {
        guard let first = tablePath.first else { return }
        if tablePath.count == 1 {
            if case .array(var arr)? = root[first], !arr.isEmpty,
               case .table(var lastTable) = arr[arr.count - 1] {
                setValue(value, at: keyPath, in: &lastTable)
                arr[arr.count - 1] = .table(lastTable)
                root[first] = .array(arr)
            }
            return
        }
        if case .table(var child)? = root[first] {
            setInLastArrayTable(
                tablePath: Array(tablePath.dropFirst()),
                keyPath: keyPath,
                value: value,
                in: &child
            )
            root[first] = .table(child)
        }
    }
}
