use std::cmp::Ordering;

use semver::Version;

const VERSION_OPERATORS: &[&str] = &[">=", "<=", "==", "!=", ">", "<", "="];

/// Evaluates whether `version` satisfies a space-separated Typst compiler requirement
/// string (e.g. `">=0.12.0 <0.14.0"`, `">= 0.12.0"`, or bare `"0.13.0"`).
pub fn matches_version_req(req: &str, version: &Version) -> bool {
    let mut tokens = req.split_whitespace();
    while let Some(token) = tokens.next() {
        let (op, inline_ver) = split_operator(token);
        let version_str = if inline_ver.is_empty() {
            match tokens.next() {
                Some(next) => next,
                None => return false,
            }
        } else {
            inline_ver
        };

        let Ok(required) = Version::parse(version_str) else {
            return false;
        };

        let cmp = compare_core(version, &required);
        if !satisfies(op, cmp) {
            return false;
        }
    }
    true
}

fn split_operator(token: &str) -> (&str, &str) {
    for &op in VERSION_OPERATORS {
        if let Some(rest) = token.strip_prefix(op) {
            return (op, rest);
        }
    }
    (">=", token)
}

fn compare_core(a: &Version, b: &Version) -> Ordering {
    (a.major, a.minor, a.patch).cmp(&(b.major, b.minor, b.patch))
}

fn satisfies(op: &str, cmp: Ordering) -> bool {
    match op {
        ">" => cmp == Ordering::Greater,
        "<" => cmp == Ordering::Less,
        ">=" => cmp != Ordering::Less,
        "<=" => cmp != Ordering::Greater,
        "!=" => cmp != Ordering::Equal,
        _ => cmp == Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use semver::Version;

    use super::*;

    #[test]
    fn version_requirements_support_all_operators() {
        let v = Version::parse("0.13.0").unwrap();
        let cases = [
            (">0.12.0", true),
            (">0.13.0", false),
            ("<0.14.0", true),
            ("<0.13.0", false),
            (">=0.13.0", true),
            (">=0.13.1", false),
            ("<=0.13.0", true),
            ("<=0.12.9", false),
            ("==0.13.0", true),
            ("=0.13.0", true),
            ("=0.13.1", false),
            ("!=0.13.0", false),
            ("!=0.12.0", true),
            ("0.13.0", true),
            ("0.14.0", false),
            (">= 0.12.0", true),
            (">=0.12.0 <0.14.0", true),
            (">=0.12.0 <0.13.0", false),
            (">=", false),
            (">=not-a-version", false),
        ];
        for (req, expected) in cases {
            assert_eq!(matches_version_req(req, &v), expected, "req: {req}");
        }
    }
}
