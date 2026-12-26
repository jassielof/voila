import Foundation

/// Which of Typst's two package directories to resolve.
public enum TypstPackageDirectory: Sendable, Equatable {
    /// Packages downloaded from Typst Universe (`@preview/...`).
    case cache
    /// Locally installed packages (`@local/...` and other custom namespaces).
    case data

    var overrideVariable: String {
        switch self {
        case .cache: "TYPST_PACKAGE_CACHE_PATH"
        case .data: "TYPST_PACKAGE_PATH"
        }
    }
}

/// Target operating system used for platform-specific Typst directory resolution.
public enum PlatformOS: Sendable, Equatable {
    case windows
    case macOS
    case linux

    public static var current: PlatformOS {
        #if os(Windows)
            .windows
        #elseif os(macOS)
            .macOS
        #else
            .linux
        #endif
    }
}

public enum TypstPathError: Error, Equatable, Sendable {
    case homeDirectoryNotFound
}

/// Resolves Typst's local package data and cache directories across platforms.
///
/// See https://github.com/typst/packages/blob/c137d10e98e1cb686000c6de2ff1de56efcaaac8/README.md
public enum TypstPaths {
    private struct Location {
        let variable: String?
        let homeSuffix: [String]
    }

    /// Returns the directory Typst keeps `package` packages in, i.e. the root that holds `<namespace>/<name>/<version>`.
    ///
    /// The `TYPST_PACKAGE_CACHE_PATH` / `TYPST_PACKAGE_PATH` environment variable wins when set;
    /// otherwise it is `<base>/typst/packages` where `<base>` is the platform's cache or data directory.
    public static func packageDirectory(
        for package: TypstPackageDirectory,
        os: PlatformOS = .current,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) throws(TypstPathError) -> String {
        if let path = nonEmpty(environment[package.overrideVariable]) {
            return path
        }

        let base = try baseDirectory(for: package, os: os, environment: environment)
        return joinPath([base, "typst", "packages"])
    }

    private static func location(for os: PlatformOS, package: TypstPackageDirectory) -> Location {
        switch os {
        case .windows:
            switch package {
            case .data:
                Location(variable: "APPDATA", homeSuffix: ["AppData", "Roaming"])
            case .cache:
                Location(variable: "LOCALAPPDATA", homeSuffix: ["AppData", "Local"])
            }
        case .macOS:
            switch package {
            case .data:
                Location(variable: nil, homeSuffix: ["Library", "Application Support"])
            case .cache:
                Location(variable: nil, homeSuffix: ["Library", "Caches"])
            }
        case .linux:
            switch package {
            case .data:
                Location(variable: "XDG_DATA_HOME", homeSuffix: [".local", "share"])
            case .cache:
                Location(variable: "XDG_CACHE_HOME", homeSuffix: [".cache"])
            }
        }
    }

    private static func baseDirectory(
        for package: TypstPackageDirectory,
        os: PlatformOS,
        environment: [String: String]
    ) throws(TypstPathError) -> String {
        let place = location(for: os, package: package)
        if let variable = place.variable, let path = nonEmpty(environment[variable]) {
            return path
        }

        guard let home = homeDirectory(for: os, environment: environment) else {
            throw .homeDirectoryNotFound
        }

        return joinPath([home] + place.homeSuffix)
    }

    private static func homeDirectory(
        for os: PlatformOS,
        environment: [String: String]
    ) -> String? {
        if os == .windows, let profile = nonEmpty(environment["USERPROFILE"]) {
            return profile
        }
        return nonEmpty(environment["HOME"])
    }

    private static func nonEmpty(_ value: String?) -> String? {
        guard let value, !value.isEmpty else { return nil }
        return value
    }

    static func joinPath(_ parts: [String]) -> String {
        #if os(Windows)
            let sep = "\\"
        #else
            let sep = "/"
        #endif

        var result = ""
        for part in parts where !part.isEmpty {
            if result.isEmpty {
                result = part
            } else if result.hasSuffix("/") || result.hasSuffix("\\") {
                result.append(part)
            } else {
                result.append(sep)
                result.append(part)
            }
        }
        return result
    }
}
