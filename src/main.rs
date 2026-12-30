use std::process::ExitCode;

use vivace::VivaceError;
use voila::error::{TerminalUi, VoilaError};

fn main() -> ExitCode {
    let mut app = voila::make_app();
    match app.execute_process() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if let Some(voila_err) = err.downcast_ref::<VoilaError>() {
                match voila_err {
                    VoilaError::Failure {
                        message,
                        detail,
                        raw_outputs,
                    } => {
                        TerminalUi::print_error(message, detail.as_deref(), raw_outputs);
                    }
                    other => TerminalUi::print_error(&other.to_string(), None, &[]),
                }
            } else if let Some(vivace_err) = err.downcast_ref::<VivaceError>() {
                if !vivace_err.is_parse_error() {
                    TerminalUi::print_error(&format!("CLI error: {vivace_err}"), None, &[]);
                }
            } else {
                TerminalUi::print_error(&err.to_string(), None, &[]);
            }
            ExitCode::FAILURE
        }
    }
}
