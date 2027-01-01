use std::fmt;
use std::path::PathBuf;

/// Parsed representation of a Git repository source (URL or provider alias).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSource {
    pub repo_url_for_clone: String,
    pub git_ref: Option<String>,
    pub path_in_repo: PathBuf,
    pub provider_host: String,
    pub user_or_org: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitSourceError {
    InvalidGitSource,
    UnsupportedGitProvider,
}

impl fmt::Display for GitSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGitSource => write!(f, "invalid Git source"),
            Self::UnsupportedGitProvider => write!(f, "unsupported Git provider"),
        }
    }
}

impl std::error::Error for GitSourceError {}

impl GitSource {
    pub fn parse(input: &str) -> Result<Self, GitSourceError> {
        if let Some(alias) = try_parse_alias_form(input) {
            return Ok(alias);
        }
        parse_git_url(input)
    }

    pub fn provider_prefix(host: &str) -> &str {
        match host {
            "github.com" => "gh",
            "gitlab.com" => "gl",
            "bitbucket.org" => "bb",
            other => other,
        }
    }
}

fn try_parse_alias_form(input: &str) -> Option<GitSource> {
    let parts: Vec<&str> = input.split('/').collect();
    if parts.len() < 3 {
        return None;
    }

    let host = match parts[0].to_ascii_lowercase().as_str() {
        "gh" | "github" => "github.com",
        "gl" | "gitlab" => "gitlab.com",
        "bb" | "bitbucket" => "bitbucket.org",
        _ => return None,
    };

    let user = parts[1];
    let repo = parts[2];
    let path_in_repo = join_segments(&parts[3..]);

    Some(GitSource {
        repo_url_for_clone: format!("https://{host}/{user}/{repo}.git"),
        git_ref: None,
        path_in_repo,
        provider_host: host.to_string(),
        user_or_org: user.to_string(),
    })
}

fn parse_git_url(input: &str) -> Result<GitSource, GitSourceError> {
    let (_, after_scheme) = input
        .split_once("://")
        .ok_or(GitSourceError::InvalidGitSource)?;
    let (raw_host, raw_path) = after_scheme
        .split_once('/')
        .ok_or(GitSourceError::InvalidGitSource)?;

    let host = raw_host.strip_prefix("www.").unwrap_or(raw_host);
    let clean_path = raw_path.split(['?', '#']).next().unwrap_or(raw_path);
    let segments: Vec<&str> = clean_path.split('/').filter(|s| !s.is_empty()).collect();

    if segments.len() < 2 {
        return Err(GitSourceError::InvalidGitSource);
    }

    let user = segments[0];
    let repo = segments[1].strip_suffix(".git").unwrap_or(segments[1]);

    let (git_ref, path_parts) = match host {
        "github.com" => {
            if segments.len() > 3 && matches!(segments[2], "tree" | "blob") {
                (Some(segments[3].to_string()), &segments[4..])
            } else if segments.len() > 2 {
                (None, &segments[2..])
            } else {
                (None, &[][..])
            }
        }
        "gitlab.com" => {
            if segments.len() > 4 && segments[2] == "-" && matches!(segments[3], "tree" | "blob") {
                (Some(segments[4].to_string()), &segments[5..])
            } else if segments.len() > 2 {
                (None, &segments[2..])
            } else {
                (None, &[][..])
            }
        }
        "bitbucket.org" => {
            if segments.len() > 2 {
                (None, &segments[2..])
            } else {
                (None, &[][..])
            }
        }
        _ => return Err(GitSourceError::UnsupportedGitProvider),
    };

    Ok(GitSource {
        repo_url_for_clone: format!("https://{host}/{user}/{repo}.git"),
        git_ref,
        path_in_repo: join_segments(path_parts),
        provider_host: host.to_string(),
        user_or_org: user.to_string(),
    })
}

fn join_segments(segments: &[&str]) -> PathBuf {
    let mut path = PathBuf::new();
    for seg in segments {
        path.push(seg);
    }
    path
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn parses_git_aliases_and_urls() {
        let alias = GitSource::parse("gh/example/demo/templates/report").unwrap();
        assert_eq!(
            alias.repo_url_for_clone,
            "https://github.com/example/demo.git"
        );
        assert_eq!(alias.git_ref, None);
        assert_eq!(
            alias.path_in_repo,
            PathBuf::from("templates").join("report")
        );

        let gh =
            GitSource::parse("https://github.com/example/demo/tree/main/packages/report").unwrap();
        assert_eq!(gh.repo_url_for_clone, "https://github.com/example/demo.git");
        assert_eq!(gh.git_ref.as_deref(), Some("main"));
        assert_eq!(gh.path_in_repo, PathBuf::from("packages").join("report"));

        let gl = GitSource::parse("https://gitlab.com/org/repo/-/tree/v1.0/sub").unwrap();
        assert_eq!(gl.repo_url_for_clone, "https://gitlab.com/org/repo.git");
        assert_eq!(gl.git_ref.as_deref(), Some("v1.0"));
        assert_eq!(gl.path_in_repo, PathBuf::from("sub"));

        let bb = GitSource::parse("https://bitbucket.org/team/pkg.git").unwrap();
        assert_eq!(bb.repo_url_for_clone, "https://bitbucket.org/team/pkg.git");
        assert_eq!(bb.git_ref, None);
    }
}
