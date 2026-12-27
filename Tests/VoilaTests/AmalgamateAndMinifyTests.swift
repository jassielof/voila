import Foundation
import Testing
import Vivace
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

@Suite("Amalgamator")
struct AmalgamatorTests {
    /// Minimal valid 1x1 red PNG.
    private static let samplePNG = Data(
        base64Encoded:
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
    )!

    private static let sampleSVG =
        "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='blue'/></svg>"

    private func compileIsolated(_ typstSource: String, sourceLocation: SourceLocation = #_sourceLocation) throws {
        let fm = FileManager.default
        let isolated = fm.temporaryDirectory.appendingPathComponent("voila-compile-\(UUID().uuidString)")
        try fm.createDirectory(at: isolated, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: isolated) }

        let typFile = isolated.appendingPathComponent("standalone.typ")
        let pdfFile = isolated.appendingPathComponent("standalone.pdf")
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

    @Test("recursively inlines includes, preserves scoped bindings, and compiles standalone")
    func recursiveIncludes() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-inc-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }

        try fm.createDirectory(at: root.appendingPathComponent("chapters/sections"), withIntermediateDirectories: true)

        try """
        = Thesis
        #include "chapters/ch1.typ"
        #include "/chapters/ch2.typ"
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        try """
        #let local-title = "Chapter One"
        == #local-title
        #include "sections/sec1.typ"
        """.write(to: root.appendingPathComponent("chapters/ch1.typ"), atomically: true, encoding: .utf8)

        try """
        === Section 1.1
        Nested section body.
        """.write(to: root.appendingPathComponent("chapters/sections/sec1.typ"), atomically: true, encoding: .utf8)

        try """
        #let local-title = "Chapter Two"
        == #local-title
        No collision with chapter one's `local-title`.
        """.write(to: root.appendingPathComponent("chapters/ch2.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)
        #expect(!amalgamated.contains("#include"))
        #expect(amalgamated.contains("Nested section body."))
        #expect(amalgamated.contains("Chapter Two"))

        try compileIsolated(amalgamated)
    }

    @Test("hoists shared and diamond local imports once without duplicate declarations")
    func diamondImports() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-imp-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        try """
        #let pi = 3.14159
        #let square(x) = x * x
        #let label-text = "Common"
        """.write(to: root.appendingPathComponent("common.typ"), atomically: true, encoding: .utf8)

        try """
        #import "common.typ": pi, square as sq
        #let area(r) = pi * sq(r)
        """.write(to: root.appendingPathComponent("a.typ"), atomically: true, encoding: .utf8)

        try """
        #import "common.typ" as c
        #let badge() = [Badge: #c.label-text]
        """.write(to: root.appendingPathComponent("b.typ"), atomically: true, encoding: .utf8)

        try """
        #import "common.typ": *
        #import "a.typ": area
        #import "b.typ"
        Area: #area(2), Square: #square(5), #b.badge()
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)
        // `common.typ` must only be hoisted once even though main.typ, a.typ, and b.typ all import it.
        let occurrences = amalgamated.components(separatedBy: "3.14159").count - 1
        #expect(occurrences == 1)

        try compileIsolated(amalgamated)
    }

    @Test("preserves namespaced package imports, comments, and raw blocks untouched")
    func preservesPackagesAndNonCode() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-pkg-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        try """
        // #include "nonexistent.typ"
        #import "@preview/cetz:0.3.2": canvas
        #import "@local/my-lib:0.1.0": helper
        ```typst
        #include "also-nonexistent.typ"
        #import "nope.typ": *
        ```
        Hello world.
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)
        #expect(amalgamated.contains("#import \"@preview/cetz:0.3.2\": canvas"))
        #expect(amalgamated.contains("#import \"@local/my-lib:0.1.0\": helper"))
        #expect(amalgamated.contains("#include \"also-nonexistent.typ\""))
    }

    @Test("embeds images (PNG Z85 & SVG), bibliography, JSON, YAML, CSV, TOML, XML, and read() assets")
    func embedsAllAssetsAndCompilesStandalone() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-assets-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root.appendingPathComponent("assets"), withIntermediateDirectories: true)

        try Self.samplePNG.write(to: root.appendingPathComponent("assets/pixel.png"))
        try Self.sampleSVG.write(to: root.appendingPathComponent("assets/box.svg"), atomically: true, encoding: .utf8)
        try "@article{doe2025, author={Doe, Jane}, title={Voila Test}, year={2025}}\n"
            .write(to: root.appendingPathComponent("assets/refs.bib"), atomically: true, encoding: .utf8)
        try "{\"count\": 42}"
            .write(to: root.appendingPathComponent("assets/data.json"), atomically: true, encoding: .utf8)
        try "title: Embedded YAML\n"
            .write(to: root.appendingPathComponent("assets/config.yaml"), atomically: true, encoding: .utf8)
        try "k,v\nalpha,10\n"
            .write(to: root.appendingPathComponent("assets/table.csv"), atomically: true, encoding: .utf8)
        try "version = \"1.2.3\"\n"
            .write(to: root.appendingPathComponent("assets/meta.toml"), atomically: true, encoding: .utf8)
        try "<root>hello-xml</root>"
            .write(to: root.appendingPathComponent("assets/info.xml"), atomically: true, encoding: .utf8)
        try "Plain note text."
            .write(to: root.appendingPathComponent("assets/note.txt"), atomically: true, encoding: .utf8)

        try """
        = Asset Test
        #image("assets/pixel.png", width: 10pt)
        #image("assets/pixel.png", width: 20pt)
        #image("assets/box.svg", width: 10pt)

        #let j = json("assets/data.json")
        #let y = yaml("assets/config.yaml")
        #let c = csv("assets/table.csv")
        #let t = toml("assets/meta.toml")
        #let x = xml("assets/info.xml")
        #let note = read("assets/note.txt")

        Values: #j.count | #y.title | #c.at(1).at(1) | #t.version | #x.first().children.first() | #note

        Citation: @doe2025
        #bibliography("assets/refs.bib")
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)

        // PNG referenced twice should only be Z85-embedded once!
        let z85Count = amalgamated.components(separatedBy: "__voila_z85(\"").count - 1
        #expect(z85Count == 1)

        // Compile the single amalgamated string in a completely empty directory (no assets on disk).
        try compileIsolated(amalgamated)

        // Also minify the amalgamated output and verify it still compiles standalone!
        let minified = try Minifier.minify(amalgamated)
        #expect(minified.utf8.count < amalgamated.utf8.count)
        try compileIsolated(minified)
    }

    @Test("Z85 encodes reference vector and decodes >64 KB and unaligned binary assets in Typst")
    func z85LargeAndUnalignedPayloads() throws {
        // ZeroMQ Z85 spec test vector: 0x864FD26FB559F75B -> "HelloWorld"
        let specBytes = Data([0x86, 0x4F, 0xD2, 0x6F, 0xB5, 0x59, 0xF7, 0x5B])
        #expect(Amalgamator.encodeZ85(specBytes) == "HelloWorld")
        #expect(Amalgamator.encodeZ85(Data()) == "")

        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-z85-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        // 65,537 bytes (>64 KB and not a multiple of 4) — would have crashed a Typst `while` loop.
        var bigBytes = Data(count: 65_537)
        for i in 0..<bigBytes.count {
            bigBytes[i] = UInt8((i * 31 + 17) & 0xFF)
        }
        let unalignedBytes = Data([0xDE, 0xAD, 0xBE, 0xEF, 0x42])

        try Data().write(to: root.appendingPathComponent("empty.bin"))
        try unalignedBytes.write(to: root.appendingPathComponent("five.bin"))
        try bigBytes.write(to: root.appendingPathComponent("big.bin"))

        try """
        #let empty = read("empty.bin", encoding: none)
        #let five = read("five.bin", encoding: none)
        #let big = read("big.bin", encoding: none)
        #assert.eq(empty.len(), 0)
        #assert.eq(five.len(), 5)
        #assert.eq(array(five), (222, 173, 190, 239, 66))
        #assert.eq(big.len(), 65537)
        #assert.eq(big.at(0), \(bigBytes[0]))
        #assert.eq(big.at(12345), \(bigBytes[12345]))
        #assert.eq(big.at(65536), \(bigBytes[65536]))
        OK: #big.len()
        """.write(to: root.appendingPathComponent("main.typ"), atomically: true, encoding: .utf8)

        let amalgamated = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("main.typ").path)
        try compileIsolated(amalgamated)

        let minified = try Minifier.minify(amalgamated)
        try compileIsolated(minified)
    }

    @Test("detects cyclic includes and cyclic imports")
    func detectsCycles() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("voila-cycle-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        try "#include \"b.typ\"".write(to: root.appendingPathComponent("a.typ"), atomically: true, encoding: .utf8)
        try "#include \"a.typ\"".write(to: root.appendingPathComponent("b.typ"), atomically: true, encoding: .utf8)

        #expect(throws: VoilaError.self) {
            _ = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("a.typ").path)
        }

        try "#import \"d.typ\": x".write(to: root.appendingPathComponent("c.typ"), atomically: true, encoding: .utf8)
        try "#import \"c.typ\": y".write(to: root.appendingPathComponent("d.typ"), atomically: true, encoding: .utf8)

        #expect(throws: VoilaError.self) {
            _ = try Amalgamator.amalgamate(entryFile: root.appendingPathComponent("c.typ").path)
        }
    }
}

@Suite("Minifier")
struct MinifierTests {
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
    }

    @Test("CLI registers amalgamate and minify commands with expected flags")
    func cliRegistration() throws {
        let app = try Voila.makeApp()

        let amalgCtx = try app.parseFrom(["amalg", "main.typ", "-o", "out.typ", "--no-assets", "-m"])
        #expect(amalgCtx.positional(0) == "main.typ")
        #expect(amalgCtx.stringFlag("output") == "out.typ")
        #expect(amalgCtx.boolFlag("assets") == false)
        #expect(amalgCtx.boolFlag("minify") == true)

        let minCtx = try app.parseFrom(["min", "in.typ", "-o", "out.min.typ"])
        #expect(minCtx.positional(0) == "in.typ")
        #expect(minCtx.stringFlag("output") == "out.min.typ")
    }
}
