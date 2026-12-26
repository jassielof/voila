import Foundation
import Vivace

@main
struct Voila {
    static func makeApp() throws -> App {
        let app = App(
            AppOptions(
                name: "voila",
                displayName: "Voila",
                tagline: "A CLI for managing and bundling Typst packages",
                brief: "Install, bundle, and manage Typst packages and templates.",
                description:
                    "voila resolves packages from Git (GitHub, GitLab, Bitbucket, or a full URL), validates them against their typst.toml manifest, and installs them into Typst's local package data directory so they can be imported by namespace.",
                authorName: .none,
                authorEmail: .none
            )
        )

        let root = app.root
        root.setHelpOnEmptyArgs(true)

        try AmalgamateCommand.register(on: root)
        try BundleCommand.register(on: root)
        try InfoCommand.register(on: root)
        try InstallCommand.register(on: root)
        try ListCommand.register(on: root)
        try MinifyCommand.register(on: root)
        try UpdateCommand.register(on: root)
        try UninstallCommand.register(on: root)

        return app
    }

    static func main() {
        do {
            let app = try makeApp()
            try app.executeProcess()
        } catch let error as VoilaError {
            switch error {
            case .failure(let message, let detail, let rawOutputs):
                TerminalUI.printError(message: message, detail: detail, rawOutputs: rawOutputs)
            case .typstNotFound:
                TerminalUI.printError(message: "Failed to run typst.")
            case .invalidTypstOutput:
                TerminalUI.printError(message: "Unexpected output from `typst --version`.")
            case .invalidSemver:
                TerminalUI.printError(message: "Failed to parse Typst semantic version.")
            }
            exit(1)
        } catch let error as VivaceError {
            if !error.isParseError {
                TerminalUI.printError(message: "CLI configuration error: \(error)")
            }
            exit(1)
        } catch {
            TerminalUI.printError(message: error.localizedDescription)
            exit(1)
        }
    }
}
