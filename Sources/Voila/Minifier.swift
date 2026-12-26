import Foundation

/// Lossless-semantics, CST-driven Typst minifier powered by Rust's `typst-syntax`.
///
/// - Strips all line (`//`) and block (`/* ... */`) comments outside strings and raw blocks.
/// - Preserves `Raw` blocks, `Str` literals, math spacing, paragraph breaks (`\n\n`),
///   and kebab-case identifier / subtraction boundaries (`a - b` vs `a-b`).
/// - Collapses redundant whitespace in markup and code contexts safely.
public enum Minifier {
    private enum Context {
        case markup
        case code
        case tightCode // Inside Args, Params, Array, Dict, Parenthesized, Destructuring, ImportItems
        case math
    }

    private struct Token {
        let kind: String
        let text: String
        let context: Context
    }

    /// Minifies a Typst source string and returns the compacted source.
    public static func minify(_ source: String, isCode: Bool = false) throws -> String {
        let root = try TypstSyntax.parse(source, isCode: isCode)
        var tokens: [Token] = []
        collectTokens(from: root, context: isCode ? .code : .markup, into: &tokens)
        return emit(tokens: tokens)
    }

    private static func collectTokens(
        from node: SyntaxNode,
        context: Context,
        into tokens: inout [Token]
    ) {
        // Verbatim nodes: emit entire subtree as a single unmodifiable token.
        switch node.kind {
        case "Raw", "Str", "Error":
            let text = collectRawText(from: node)
            if !text.isEmpty {
                tokens.append(Token(kind: node.kind, text: text, context: context))
            }
            return
        case "LineComment", "BlockComment":
            return
        default:
            break
        }

        if node.isLeaf {
            if let text = node.text, !text.isEmpty {
                tokens.append(Token(kind: node.kind, text: text, context: context))
            }
            return
        }

        let childContext = nextContext(for: node.kind, current: context)
        for child in node.children {
            collectTokens(from: child, context: childContext, into: &tokens)
        }
    }

    private static func collectRawText(from node: SyntaxNode) -> String {
        if node.isLeaf {
            return node.text ?? ""
        }
        var out = ""
        for child in node.children {
            out.append(collectRawText(from: child))
        }
        return out
    }

    private static func nextContext(for kind: String, current: Context) -> Context {
        switch kind {
        case "Markup", "ContentBlock":
            return .markup
        case "Equation", "Math":
            return .math
        case "Args", "Params", "Array", "Dict", "Parenthesized", "Destructuring", "ImportItems":
            return .tightCode
        case "Code", "CodeBlock", "LetBinding", "SetRule", "ShowRule", "ModuleImport",
             "ModuleInclude", "Conditional", "WhileLoop", "ForLoop", "Closure", "Binary",
             "Unary", "FuncCall", "FieldAccess", "Named", "Keyed", "Contextual",
             "FuncReturn", "LoopBreak", "LoopContinue", "DestructAssignment":
            return .code
        default:
            return current
        }
    }

    private static func emit(tokens: [Token]) -> String {
        var out = ""
        var prevNonSpace: Token? = nil
        var pendingSpace: Token? = nil

        for token in tokens {
            if token.kind == "Space" || token.kind == "Parbreak" {
                pendingSpace = mergeSpace(existing: pendingSpace, incoming: token)
                continue
            }

            if let space = pendingSpace {
                if let rendered = renderSpace(space, prev: prevNonSpace, next: token) {
                    out.append(rendered)
                }
                pendingSpace = nil
            } else if let prev = prevNonSpace {
                // If a removed comment sat between two word-like tokens in code mode,
                // keep a single space so they don't fuse into one identifier.
                if needsSeparator(prev: prev, next: token) {
                    out.append(" ")
                }
            }

            out.append(token.text)
            prevNonSpace = token
        }

        return out.trimmingCharacters(in: CharacterSet(charactersIn: " \t\r\n"))
    }

    private static func mergeSpace(existing: Token?, incoming: Token) -> Token {
        guard let existing else { return incoming }
        if existing.kind == "Parbreak" || incoming.kind == "Parbreak" {
            return Token(kind: "Parbreak", text: "\n\n", context: existing.context)
        }
        let combinedNewlines =
            existing.text.filter({ $0 == "\n" }).count + incoming.text.filter({ $0 == "\n" }).count
        if combinedNewlines >= 2 && (existing.context == .markup || incoming.context == .markup) {
            return Token(kind: "Parbreak", text: "\n\n", context: .markup)
        }
        if combinedNewlines >= 1 {
            return Token(kind: "Space", text: "\n", context: existing.context)
        }
        return existing
    }

    private static func renderSpace(_ space: Token, prev: Token?, next: Token) -> String? {
        guard let prev else { return nil }

        switch space.context {
        case .markup:
            if space.kind == "Parbreak" {
                return "\n\n"
            }
            if space.text.contains("\n") {
                return "\n"
            }
            return " "

        case .math:
            if space.text.contains("\n") {
                return "\n"
            }
            return " "

        case .tightCode:
            if needsSeparator(prev: prev, next: next) {
                return " "
            }
            return nil

        case .code:
            if space.text.contains("\n") {
                // Keep a single newline as statement terminator unless inside a continuation
                // where punctuation makes it unambiguous.
                if isOpeningBracket(prev.kind) || isClosingBracket(next.kind) || prev.kind == "Comma" {
                    return needsSeparator(prev: prev, next: next) ? " " : nil
                }
                return "\n"
            }
            if needsSeparator(prev: prev, next: next) {
                return " "
            }
            return nil
        }
    }

    private static func isOpeningBracket(_ kind: String) -> Bool {
        kind == "LeftParen" || kind == "LeftBrace" || kind == "LeftBracket"
    }

    private static func isClosingBracket(_ kind: String) -> Bool {
        kind == "RightParen" || kind == "RightBrace" || kind == "RightBracket"
    }

    /// Returns true if omitting whitespace between `prev` and `next` in code mode would
    /// alter tokenization (e.g. `let x`, `a - b` vs `a-b`, `1 + 2` vs `not x`).
    private static func needsSeparator(prev: Token, next: Token) -> Bool {
        // Never fuse `-` with an identifier/number/keyword (kebab-case identifiers in Typst!).
        if prev.kind == "Minus" || next.kind == "Minus" {
            if isWordLike(prev) || isWordLike(next) {
                return true
            }
        }

        // Adjacent word-like tokens (keywords, idents, numbers) must stay separated.
        if isWordLike(prev) && isWordLike(next) {
            return true
        }

        // `=` followed by `>` or `=` would change operator meaning.
        if prev.kind == "Eq" && (next.kind == "Eq" || next.kind == "Gt") {
            return true
        }
        // `<` followed by an identifier starts a Typst `<label>` instead of less-than.
        if prev.kind == "Lt" && (next.kind == "Eq" || next.kind == "Lt" || isWordLike(next)) {
            return true
        }
        if prev.kind == "Gt" && (next.kind == "Eq" || next.kind == "Gt") {
            return true
        }

        return false
    }

    private static func isWordLike(_ token: Token) -> Bool {
        guard let first = token.text.unicodeScalars.first,
              let last = token.text.unicodeScalars.last
        else {
            return false
        }
        return isIdentChar(first) || isIdentChar(last)
    }

    private static func isIdentChar(_ scalar: UnicodeScalar) -> Bool {
        CharacterSet.alphanumerics.contains(scalar) || scalar == "_"
    }
}
