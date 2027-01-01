use serde::Deserialize;

/// Parsed representation of a `typst.toml` package manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PackageManifest {
    pub package: Option<PackageSection>,
    pub template: Option<TemplateSection>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PackageSection {
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub authors: Option<Vec<String>>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub repository: Option<String>,
    pub exclude: Option<Vec<String>>,
    pub entrypoint: Option<String>,
    pub compiler: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TemplateSection {
    pub path: Option<String>,
    pub entrypoint: Option<String>,
    pub thumbnail: Option<String>,
}

impl PackageManifest {
    pub fn parse(toml_str: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(toml_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest() {
        let manifest = PackageManifest::parse(
            r#"
            [package]
            name = "my-pkg"
            version = "0.2.1"
            authors = ["Alice", "Bob"]
            exclude = ["*.pdf"]
            [template]
            path = "template"
            entrypoint = "main.typ"
            "#,
        )
        .unwrap();
        assert_eq!(
            manifest.package.as_ref().unwrap().name.as_deref(),
            Some("my-pkg")
        );
        assert_eq!(
            manifest.template.as_ref().unwrap().path.as_deref(),
            Some("template")
        );
    }
}
