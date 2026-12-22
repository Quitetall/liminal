//! Problems as the protocol's diagnostics.

use std::collections::HashMap;
use std::sync::OnceLock;

use liminal_dialect::{Code, Problem, Severity};
use liminal_workspace::{Encoding, LineIndex};
use lsp_types::{CodeDescription, Diagnostic, DiagnosticSeverity, NumberOrString, Uri};

use crate::convert;

/// The problem guide, whose headings say what each code means.
const GUIDE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/guide/problems.md"
));

/// Where the guide is read on the web.
const GUIDE_URL: &str = "https://github.com/Quitetall/liminal/blob/main/docs/guide/problems.md";

/// The anchor of each code's heading in the guide, as GitHub makes it:
/// `### L0301: a broken local link (error)` is `l0301-a-broken-local-link-error`.
fn anchors() -> &'static HashMap<String, String> {
    static ANCHORS: OnceLock<HashMap<String, String>> = OnceLock::new();
    ANCHORS.get_or_init(|| {
        GUIDE
            .lines()
            .filter_map(|line| line.strip_prefix("### "))
            .filter_map(|heading| {
                let (code, _) = heading.split_once(':')?;
                let code = code.trim();
                code.starts_with('L')
                    .then(|| (code.to_owned(), liminal_dialect::html::slug(heading.trim())))
            })
            .collect()
    })
}

/// The address of `code`'s entry in the problem guide.
pub(crate) fn guide_url(code: Code) -> String {
    let code = code.as_str();
    let anchor = anchors()
        .get(code)
        .cloned()
        .unwrap_or_else(|| code.to_lowercase());
    format!("{GUIDE_URL}#{anchor}")
}

fn severity(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Note => DiagnosticSeverity::INFORMATION,
    }
}

/// `problem` as a diagnostic, placed by `lines` (the lines of the text it
/// is in) in `encoding`; at the start of the file when it has no place or
/// its file is not read. Its help, if any, follows the message on a line of
/// its own.
pub(crate) fn diagnostic(
    problem: &Problem,
    lines: Option<&LineIndex>,
    encoding: Encoding,
) -> Diagnostic {
    let range = match (&problem.span, lines) {
        (Some(span), Some(lines)) => convert::range(lines, &span.range, encoding),
        _ => convert::start(),
    };
    let mut message = problem.message.clone();
    if let Some(help) = &problem.help {
        message.push_str("\nhelp: ");
        message.push_str(help);
    }
    Diagnostic {
        range,
        severity: Some(severity(problem.severity)),
        code: Some(NumberOrString::String(problem.code.as_str().to_owned())),
        code_description: guide_url(problem.code)
            .parse::<Uri>()
            .ok()
            .map(|href| CodeDescription { href }),
        source: Some("liminal".to_owned()),
        message,
        related_information: None,
        tags: None,
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_an_entry_in_the_guide() {
        for code in Code::ALL {
            assert!(
                anchors().contains_key(code.as_str()),
                "{code} has no heading in docs/guide/problems.md"
            );
        }
        assert_eq!(
            guide_url(Code::BrokenLink),
            format!("{GUIDE_URL}#l0301-a-broken-local-link-error")
        );
    }
}
