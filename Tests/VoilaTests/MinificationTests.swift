import Foundation
import Testing
import Vivace
@testable import Voila

@Suite("Minifier")
struct MinificationTests {
    private func compileIsolated(_ typstSource: String, sourceLocation: SourceLocation = #_sourceLocation) throws {
        let fm = FileManager.default
        let isolated = fm.temporaryDirectory.appendingPathComponent("voila-min-compile-\(UUID().uuidString)")
        try fm.createDirectory(at: isolated, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: isolated) }

        let typFile = isolated.appendingPathComponent("minified.typ")
        let pdfFile = isolated.appendingPathComponent("minified.pdf")
        try typstSource.write(to: typFile, atomically: true, encoding: .utf8)

        guard let typst = Support.resolveExecutable("typst") else {
            return
        }
        let result = try Support.runProcess(
            executable: typst,
            arguments: ["compile", typFile.path, pdfFile.path]
        )
        #expect(
            result.exitCode == 0,
            "typst compile failed:\n\(result.stderr)\n--- SOURCE ---\n\(typstSource)",
            sourceLocation: sourceLocation
        )
        #expect(fm.fileExists(atPath: pdfFile.path), sourceLocation: sourceLocation)
    }

    @Test("strips comments and compacts code while preserving strings, raw blocks, math, and kebab-case")
    func minifyPreservesSemantics() throws {
        let source = """
        // Leading comment
        #let my-val = 10
        #let diff = my-val - 3 /* inline comment */
        #let msg = "keep // this /* too */   spaces"

        = Title

        Paragraph one with   extra   spaces.


        Paragraph two with math $a b + c$ and `raw   // keep`.

        ```typst
        // raw block comment must stay
        #let  x  =  1
        ```

        Result: #diff #msg
        """

        let minified = try Minifier.minify(source)
        #expect(!minified.contains("Leading comment"))
        #expect(!minified.contains("inline comment"))
        #expect(minified.contains("\"keep // this /* too */   spaces\""))
        #expect(minified.contains("`raw   // keep`"))
        #expect(minified.contains("// raw block comment must stay"))
        #expect(minified.contains("$a b + c$"))
        #expect(minified.contains("my-val - 3"))
        #expect(minified.contains("\n\n"))
        #expect(minified.utf8.count < source.utf8.count)

        try compileIsolated(minified)
    }

    @Test("preserves `<` less-than operator before identifiers and compiles minified Z85 output")
    func minifyAmalgamatedWithZ85() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-min-z85-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        try Data([0x01, 0x02, 0x03, 0x04, 0x05]).write(to: root.appendingPathComponent("data.bin"))
        try """
        // Test < operator and Z85 asset after minification
        #let n = 10
        #let i = 0
        #let sum = 0
        #while i < n {
          sum += i
          i += 1
        }
        #let raw = read("data.bin", encoding: none)
        #assert.eq(raw.len(), 5)
        Sum: #sum, Bytes: #raw.len()
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)
        let minified = try Minifier.minify(amalgamated)
        #expect(minified.utf8.count < amalgamated.utf8.count)
        try compileIsolated(minified)
    }

    @Test("CLI registers minify command and flags")
    func cliRegistration() throws {
        let app = try Voila.makeApp()
        let minCtx = try app.parseFrom(["min", "in.typ", "-o", "out.min.typ"])
        #expect(minCtx.positional(0) == "in.typ")
        #expect(minCtx.stringFlag("output") == "out.min.typ")
    }
}
