use std::fmt;
use std::io::IsTerminal;

use lipgloss::{Color, Style};
use vivace::ColorMode;

/// User-facing CLI error with optional detail and subprocess output.
#[derive(Debug)]
pub enum VoilaError {
    Failure {
        message: String,
        detail: Option<String>,
        raw_outputs: Vec<String>,
    },
    TypstNotFound,
    InvalidTypstOutput,
    InvalidSemver,
}

impl VoilaError {
    pub fn failure(message: impl Into<String>) -> Self {
        Self::Failure {
            message: message.into(),
            detail: None,
            raw_outputs: Vec::new(),
        }
    }

    pub fn with_detail(message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Failure {
            message: message.into(),
            detail: Some(detail.into()),
            raw_outputs: Vec::new(),
        }
    }

    pub fn with_outputs(message: impl Into<String>, raw_outputs: Vec<String>) -> Self {
        Self::Failure {
            message: message.into(),
            detail: None,
            raw_outputs,
        }
    }
}

impl fmt::Display for VoilaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failure {
                message, detail, ..
            } => {
                if let Some(detail) = detail.as_deref().filter(|d| !d.is_empty()) {
                    write!(f, "{message} {detail}")
                } else {
                    write!(f, "{message}")
                }
            }
            Self::TypstNotFound => write!(f, "Failed to run typst."),
            Self::InvalidTypstOutput => write!(f, "Unexpected output from `typst --version`."),
            Self::InvalidSemver => write!(f, "Failed to parse Typst semantic version."),
        }
    }
}

impl std::error::Error for VoilaError {}

/// Terminal output helpers styled with `lipgloss`, honoring `NO_COLOR` and TTY detection.
pub struct TerminalUi;

impl TerminalUi {
    fn style_stdout(style: Style, text: &str) -> String {
        match ColorMode::detect(std::io::stdout().is_terminal()) {
            ColorMode::Plain => text.to_string(),
            ColorMode::Styled => style.render(text),
        }
    }

    fn style_stderr(style: Style, text: &str) -> String {
        match ColorMode::detect(std::io::stderr().is_terminal()) {
            ColorMode::Plain => text.to_string(),
            ColorMode::Styled => style.render(text),
        }
    }

    pub fn print_heading(title: &str) {
        let styled =
            Self::style_stdout(Style::new().bold(true).foreground(Color::from("6")), title);
        println!("\n{styled}");
    }

    pub fn print_success(message: &str) {
        let styled = Self::style_stdout(Style::new().foreground(Color::from("2")), message);
        println!("{styled}");
    }

    pub fn print_label(label: &str, value: &str) {
        let styled = Self::style_stdout(Style::new().bold(true), &format!("{label}:"));
        println!("{styled} {value}");
    }

    pub fn print_package_header(text: &str) {
        let styled =
            Self::style_stdout(Style::new().bold(true).foreground(Color::from("12")), text);
        println!("  {styled}");
    }

    pub fn print_muted(text: &str) {
        let styled = Self::style_stdout(Style::new().faint(true), text);
        println!("{styled}");
    }

    pub fn print_error(message: &str, detail: Option<&str>, raw_outputs: &[String]) {
        let prefix = Self::style_stderr(
            Style::new().bold(true).foreground(Color::from("1")),
            "error:",
        );
        if let Some(detail) = detail.filter(|d| !d.is_empty()) {
            eprintln!("{prefix} {message} {detail}");
        } else {
            eprintln!("{prefix} {message}");
        }
        for raw in raw_outputs.iter().filter(|r| !r.is_empty()) {
            if raw.ends_with('\n') {
                eprint!("{raw}");
            } else {
                eprintln!("{raw}");
            }
        }
    }
}
