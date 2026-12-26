import Foundation

/// Parsed representation of a Git repository source (URL or provider alias).
public struct GitSource: Sendable, Equatable {
    public let repoURLForClone: String
    public let gitRef: String?
    public let pathInRepo: String
    public let providerHost: String
    public let userOrOrg: String

    public init(
        repoURLForClone: String,
        gitRef: String?,
        pathInRepo: String,
        providerHost: String,
        userOrOrg: String
    ) {
        self.repoURLForClone = repoURLForClone
        self.gitRef = gitRef
        self.pathInRepo = pathInRepo
        self.providerHost = providerHost
        self.userOrOrg = userOrOrg
    }

    public static func parse(_ input: String) throws(GitSourceError) -> GitSource {
        if let aliasSource = tryParseAliasForm(input) {
            return aliasSource
        }
        return try parseGitURL(input)
    }

    public static func providerPrefix(forHost host: String) -> String {
        switch host {
        case "github.com": "gh"
        case "gitlab.com": "gl"
        case "bitbucket.org": "bb"
        default: host
        }
    }

    private static func tryParseAliasForm(_ input: String) -> GitSource? {
        let parts = input.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard parts.count >= 3 else { return nil }

        let alias = parts[0].lowercased()
        let user = parts[1]
        let repo = parts[2]

        let host: String
        switch alias {
        case "gh", "github": host = "github.com"
        case "gl", "gitlab": host = "gitlab.com"
        case "bb", "bitbucket": host = "bitbucket.org"
        default: return nil
        }

        let remainder = Array(parts.dropFirst(3))
        return GitSource(
            repoURLForClone: "https://\(host)/\(user)/\(repo).git",
            gitRef: nil,
            pathInRepo: joinPathSegments(remainder),
            providerHost: host,
            userOrOrg: user
        )
    }

    private static func parseGitURL(_ input: String) throws(GitSourceError) -> GitSource {
        guard let schemeRange = input.range(of: "://") else {
            throw .invalidGitSource
        }
        let afterScheme = input[schemeRange.upperBound...]

        guard let slashIndex = afterScheme.firstIndex(of: "/") else {
            throw .invalidGitSource
        }

        var host = String(afterScheme[..<slashIndex])
        if host.hasPrefix("www.") {
            host = String(host.dropFirst(4))
        }

        var path = afterScheme[afterScheme.index(after: slashIndex)...]
        if let cutIndex = path.firstIndex(where: { $0 == "?" || $0 == "#" }) {
            path = path[..<cutIndex]
        }

        let segments = path.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        guard segments.count >= 2 else {
            throw .invalidGitSource
        }

        switch host {
        case "github.com":
            return parseGitHubURL(host: host, segments: segments)
        case "gitlab.com":
            return parseGitLabURL(host: host, segments: segments)
        case "bitbucket.org":
            return parseBitbucketURL(host: host, segments: segments)
        default:
            throw .unsupportedGitProvider
        }
    }

    private static func parseGitHubURL(host: String, segments: [String]) -> GitSource {
        let user = segments[0]
        let repo = trimGitSuffix(segments[1])
        var gitRef: String? = nil
        var pathParts: [String] = []

        if segments.count > 3 && (segments[2] == "tree" || segments[2] == "blob") {
            gitRef = segments[3]
            pathParts = Array(segments.dropFirst(4))
        } else if segments.count > 2 {
            pathParts = Array(segments.dropFirst(2))
        }

        return GitSource(
            repoURLForClone: "https://\(host)/\(user)/\(repo).git",
            gitRef: gitRef,
            pathInRepo: joinPathSegments(pathParts),
            providerHost: host,
            userOrOrg: user
        )
    }

    private static func parseGitLabURL(host: String, segments: [String]) -> GitSource {
        let user = segments[0]
        let repo = trimGitSuffix(segments[1])
        var gitRef: String? = nil
        var pathParts: [String] = []

        if segments.count > 4
            && segments[2] == "-"
            && (segments[3] == "tree" || segments[3] == "blob")
        {
            gitRef = segments[4]
            pathParts = Array(segments.dropFirst(5))
        } else if segments.count > 2 {
            pathParts = Array(segments.dropFirst(2))
        }

        return GitSource(
            repoURLForClone: "https://\(host)/\(user)/\(repo).git",
            gitRef: gitRef,
            pathInRepo: joinPathSegments(pathParts),
            providerHost: host,
            userOrOrg: user
        )
    }

    private static func parseBitbucketURL(host: String, segments: [String]) -> GitSource {
        let user = segments[0]
        let repo = trimGitSuffix(segments[1])
        let pathParts = segments.count > 2 ? Array(segments.dropFirst(2)) : []

        return GitSource(
            repoURLForClone: "https://\(host)/\(user)/\(repo).git",
            gitRef: nil,
            pathInRepo: joinPathSegments(pathParts),
            providerHost: host,
            userOrOrg: user
        )
    }

    private static func joinPathSegments(_ segments: [String]) -> String {
        guard !segments.isEmpty else { return "" }
        #if os(Windows)
            return segments.joined(separator: "\\")
        #else
            return segments.joined(separator: "/")
        #endif
    }

    private static func trimGitSuffix(_ segment: String) -> String {
        if segment.hasSuffix(".git") {
            return String(segment.dropLast(4))
        }
        return segment
    }
}

public enum GitSourceError: Error, Equatable, Sendable {
    case invalidGitSource
    case unsupportedGitProvider
}
