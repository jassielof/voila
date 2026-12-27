import Testing
@testable import Voila

@Suite("TypstSyntax")
struct TypstSyntaxTests {
    @Test("parses markup into lossless CST with exact byte offsets")
    func parseMarkup() throws {
        let source = "= Heading\n#include \"ch1.typ\"\n"
        let root = try TypstSyntax.parse(source)
        #expect(root.kind == "Markup")
        #expect(root.start == 0)
        #expect(root.end == source.utf8.count)
        #expect(root.collectErrors().isEmpty)

        let includeNode = root.children.first { $0.kind == "ModuleInclude" }
        #expect(includeNode != nil)
        let strNode = includeNode?.children.first { $0.kind == "Str" }
        #expect(strNode?.unquotedStringValue() == "ch1.typ")
    }

    @Test("reports syntax errors on malformed input")
    func parseErrors() throws {
        let root = try TypstSyntax.parse("#let x = \"unterminated")
        #expect(!root.collectErrors().isEmpty)
    }
}
