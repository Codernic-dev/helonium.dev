// SPDX-License-Identifier: Apache-2.0

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    #[inline]
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    #[inline]
    pub const fn merge(self, other: Span) -> Span {
        let s = if self.start < other.start {
            self.start
        } else {
            other.start
        };
        let e = if self.end > other.end {
            self.end
        } else {
            other.end
        };
        Span { start: s, end: e }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DiagSeverity {
    Error,
    Warning,
    Oracle,
}

impl DiagSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Oracle => "oracle",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestedFix {
    pub message: String,
    pub replacement: String,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Label {
    pub span: Span,
    pub message: String,
    pub is_primary: bool,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: DiagSeverity,
    pub message: String,
    pub labels: Vec<Label>,
    pub help: Option<String>,
    pub expected_type: Option<String>,
    pub found_type: Option<String>,
    pub suggested_fix: Option<SuggestedFix>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        let severity = if code.starts_with('O') {
            DiagSeverity::Oracle
        } else {
            DiagSeverity::Error
        };
        Self {
            code,
            severity,
            message: message.into(),
            labels: vec![Label {
                span,
                message: String::new(),
                is_primary: true,
            }],
            help: None,
            expected_type: None,
            found_type: None,
            suggested_fix: None,
        }
    }

    pub fn with_severity(mut self, severity: DiagSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn with_primary_label(mut self, msg: impl Into<String>) -> Self {
        if let Some(lbl) = self.labels.first_mut() {
            lbl.message = msg.into();
        }
        self
    }

    pub fn with_secondary(mut self, span: Span, msg: impl Into<String>) -> Self {
        self.labels.push(Label {
            span,
            message: msg.into(),
            is_primary: false,
        });
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_expected_found(
        mut self,
        expected: impl Into<String>,
        found: impl Into<String>,
    ) -> Self {
        self.expected_type = Some(expected.into());
        self.found_type = Some(found.into());
        self
    }

    pub fn with_suggested_fix(
        mut self,
        message: impl Into<String>,
        replacement: impl Into<String>,
        span: Span,
    ) -> Self {
        self.suggested_fix = Some(SuggestedFix {
            message: message.into(),
            replacement: replacement.into(),
            span,
        });
        self
    }
}
