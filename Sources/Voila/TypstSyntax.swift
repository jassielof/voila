import CTypstSyntax
import Foundation

public enum TypstSyntaxError: Error, Sendable, CustomStringConvertible {
    case ffiReturnedNull
    case invalidJSON(String)

    public var description: String {
        switch self {
        case .ffiReturnedNull:
            "typst-syntax FFI returned NULL while parsing input."
        case .invalidJSON(let detail):
            "Failed to decode typst-syntax AST JSON: \(detail)"
        }
    }
}

public struct SyntaxParseError: Sendable, Equatable {
    public let start: Int
    public let end: Int
    public let message: String
}

/// Lossless Concrete Syntax Tree node produced by Rust's `typst-syntax`.
public struct SyntaxNode: Sendable, Equatable, Decodable {
    public let kind: String
    public let start: Int
    public let end: Int
    public let text: String?
    public let children: [SyntaxNode]
    public let errorMessage: String?

    enum CodingKeys: String, CodingKey {
        case kind = "k"
        case start = "s"
        case end = "e"
        case text = "t"
        case children = "c"
        case errorMessage = "err"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.kind = try container.decode(String.self, forKey: .kind)
        self.start = try container.decode(Int.self, forKey: .start)
        self.end = try container.decode(Int.self, forKey: .end)
        self.text = try container.decodeIfPresent(String.self, forKey: .text)
        self.children = try container.decodeIfPresent([SyntaxNode].self, forKey: .children) ?? []
        self.errorMessage = try container.decodeIfPresent(String.self, forKey: .errorMessage)
    }

    public var isLeaf: Bool { children.isEmpty }
    public var byteRange: Range<Int> { start..<end }

    /// Extracts the exact source text covered by this node from the original UTF-8 bytes.
    public func sourceSlice(in utf8: [UInt8]) -> String {
        guard start >= 0, end >= start, end <= utf8.count else { return "" }
        return String(decoding: utf8[start..<end], as: UTF8.self)
    }

    /// If this node is a Typst `Str` literal (`"..."`), returns its unescaped string value.
    public func unquotedStringValue() -> String? {
        guard kind == "Str", let raw = text, raw.count >= 2, raw.first == "\"", raw.last == "\"" else {
            return nil
        }
        let inner = raw.dropFirst().dropLast()
        var out = ""
        out.reserveCapacity(inner.count)

        var idx = inner.startIndex
        while idx < inner.endIndex {
            let ch = inner[idx]
            if ch == "\\" {
                let nextIdx = inner.index(after: idx)
                guard nextIdx < inner.endIndex else {
                    out.append("\\")
                    break
                }
                let esc = inner[nextIdx]
                switch esc {
                case "\\": out.append("\\"); idx = inner.index(after: nextIdx)
                case "\"": out.append("\""); idx = inner.index(after: nextIdx)
                case "n": out.append("\n"); idx = inner.index(after: nextIdx)
                case "r": out.append("\r"); idx = inner.index(after: nextIdx)
                case "t": out.append("\t"); idx = inner.index(after: nextIdx)
                case "u":
                    let braceStart = inner.index(after: nextIdx)
                    if braceStart < inner.endIndex, inner[braceStart] == "{",
                       let braceEnd = inner[braceStart...].firstIndex(of: "}")
                    {
                        let hex = inner[inner.index(after: braceStart)..<braceEnd]
                        if let val = UInt32(hex, radix: 16), let scalar = UnicodeScalar(val) {
                            out.unicodeScalars.append(scalar)
                            idx = inner.index(after: braceEnd)
                            continue
                        }
                    }
                    out.append("\\u")
                    idx = inner.index(after: nextIdx)
                default:
                    out.append(esc)
                    idx = inner.index(after: nextIdx)
                }
            } else {
                out.append(ch)
                idx = inner.index(after: idx)
            }
        }
        return out
    }

    /// Collects all syntax error nodes anywhere in this subtree.
    public func collectErrors() -> [SyntaxParseError] {
        var errors: [SyntaxParseError] = []
        collectErrors(into: &errors)
        return errors
    }

    private func collectErrors(into out: inout [SyntaxParseError]) {
        if kind == "Error" {
            out.append(
                SyntaxParseError(
                    start: start,
                    end: end,
                    message: errorMessage ?? "syntax error"
                )
            )
        }
        for child in children {
            child.collectErrors(into: &out)
        }
    }
}

/// Swift interface to Rust's `typst-syntax` lossless parser.
public enum TypstSyntax {
    public static var ffiVersion: String {
        guard let ptr = typst_syntax_ffi_version() else { return "unknown" }
        return String(cString: ptr)
    }

    /// Parses a Typst source string into a lossless `SyntaxNode` CST.
    public static func parse(_ source: String, isCode: Bool = false) throws -> SyntaxNode {
        let utf8 = Array(source.utf8)
        let rawPtr: UnsafeMutablePointer<CChar>? = utf8.withUnsafeBufferPointer { buffer in
            typst_syntax_parse(buffer.baseAddress, buffer.count, isCode)
        }

        guard let rawPtr else {
            throw TypstSyntaxError.ffiReturnedNull
        }
        defer { typst_syntax_free_string(rawPtr) }

        let jsonData = Data(bytes: rawPtr, count: strlen(rawPtr))
        do {
            return try JSONDecoder().decode(SyntaxNode.self, from: jsonData)
        } catch {
            throw TypstSyntaxError.invalidJSON(error.localizedDescription)
        }
    }
}
