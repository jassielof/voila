import Foundation

/// A Semantic Versioning 2.0.0 version (`MAJOR.MINOR.PATCH[-PRERELEASE][+BUILD]`).
public struct SemanticVersion: Equatable, Hashable, Comparable, Sendable, CustomStringConvertible {
    public let major: Int
    public let minor: Int
    public let patch: Int
    public let preRelease: String?
    public let build: String?

    public init(
        major: Int,
        minor: Int,
        patch: Int,
        preRelease: String? = nil,
        build: String? = nil
    ) {
        self.major = major
        self.minor = minor
        self.patch = patch
        self.preRelease = preRelease
        self.build = build
    }

    public init?(_ raw: String) {
        guard !raw.isEmpty else { return nil }

        let buildSplit = raw.split(separator: "+", maxSplits: 1, omittingEmptySubsequences: false)
        let beforeBuild = buildSplit[0]
        let buildPart: String? = buildSplit.count == 2 ? String(buildSplit[1]) : nil
        if let buildPart, buildPart.isEmpty {
            return nil
        }

        let preSplit = beforeBuild.split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
        let corePart = preSplit[0]
        let prePart: String? = preSplit.count == 2 ? String(preSplit[1]) : nil
        if let prePart, prePart.isEmpty {
            return nil
        }

        let coreComponents = corePart.split(separator: ".", omittingEmptySubsequences: false)
        guard coreComponents.count == 3 else { return nil }

        guard
            let major = Self.parseNumericIdentifier(coreComponents[0]),
            let minor = Self.parseNumericIdentifier(coreComponents[1]),
            let patch = Self.parseNumericIdentifier(coreComponents[2])
        else {
            return nil
        }

        self.major = major
        self.minor = minor
        self.patch = patch
        self.preRelease = prePart
        self.build = buildPart
    }

    public var description: String {
        var result = "\(major).\(minor).\(patch)"
        if let preRelease {
            result += "-\(preRelease)"
        }
        if let build {
            result += "+\(build)"
        }
        return result
    }

    public static func == (lhs: SemanticVersion, rhs: SemanticVersion) -> Bool {
        lhs.major == rhs.major
            && lhs.minor == rhs.minor
            && lhs.patch == rhs.patch
            && lhs.preRelease == rhs.preRelease
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(major)
        hasher.combine(minor)
        hasher.combine(patch)
        hasher.combine(preRelease)
    }

    public static func < (lhs: SemanticVersion, rhs: SemanticVersion) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        if lhs.patch != rhs.patch { return lhs.patch < rhs.patch }

        switch (lhs.preRelease, rhs.preRelease) {
        case (nil, nil):
            return false
        case (.some, nil):
            return true
        case (nil, .some):
            return false
        case (.some(let lPre), .some(let rPre)):
            let lParts = lPre.split(separator: ".", omittingEmptySubsequences: false)
            let rParts = rPre.split(separator: ".", omittingEmptySubsequences: false)
            for (l, r) in zip(lParts, rParts) {
                if l == r { continue }
                let lNum = Int(l)
                let rNum = Int(r)
                switch (lNum, rNum) {
                case (.some(let ln), .some(let rn)):
                    return ln < rn
                case (.some, nil):
                    return true
                case (nil, .some):
                    return false
                case (nil, nil):
                    return l < r
                }
            }
            return lParts.count < rParts.count
        }
    }

    /// Evaluates whether this version satisfies a space-separated requirement string
    /// (e.g. `">=0.12.0 <0.14.0"`, `">= 0.12.0"`, or bare `"0.13.0"`).
    public func matchesRequirement(_ requirement: String) -> Bool {
        let tokens = requirement.split(whereSeparator: {
            $0 == " " || $0 == "\t" || $0 == "\r" || $0 == "\n"
        })

        var index = 0
        while index < tokens.count {
            let token = String(tokens[index])
            index += 1

            let (op, inlineVersion) = Self.splitOperator(token)
            let versionStr: String
            if inlineVersion.isEmpty {
                guard index < tokens.count else { return false }
                versionStr = String(tokens[index])
                index += 1
            } else {
                versionStr = inlineVersion
            }

            guard let required = SemanticVersion(versionStr) else {
                return false
            }

            let cmp = Self.compareCore(self, required)
            if !Self.satisfies(operator: op, comparison: cmp) {
                return false
            }
        }

        return true
    }

    private static let versionOperators = [">=", "<=", "==", "!=", ">", "<", "="]

    private static func splitOperator(_ token: String) -> (String, String) {
        for candidate in versionOperators {
            if token.hasPrefix(candidate) {
                return (candidate, String(token.dropFirst(candidate.count)))
            }
        }
        return (">=", token)
    }

    private static func compareCore(_ a: SemanticVersion, _ b: SemanticVersion) -> Int {
        if a.major != b.major { return a.major < b.major ? -1 : 1 }
        if a.minor != b.minor { return a.minor < b.minor ? -1 : 1 }
        if a.patch != b.patch { return a.patch < b.patch ? -1 : 1 }
        return 0
    }

    private static func satisfies(operator op: String, comparison cmp: Int) -> Bool {
        switch op {
        case ">": cmp > 0
        case "<": cmp < 0
        case ">=": cmp >= 0
        case "<=": cmp <= 0
        case "!=": cmp != 0
        default: cmp == 0
        }
    }

    private static func parseNumericIdentifier(_ part: Substring) -> Int? {
        guard !part.isEmpty else { return nil }
        guard part.allSatisfy({ $0 >= "0" && $0 <= "9" }) else { return nil }
        if part.count > 1 && part.first == "0" {
            return nil
        }
        return Int(part)
    }
}
