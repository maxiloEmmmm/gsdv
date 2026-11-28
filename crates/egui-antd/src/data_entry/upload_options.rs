/// Admission rules shared by the native drop target and the host's picker.
#[derive(Clone, Copy, Debug, Default)]
pub struct UploadOptions<'a> {
    /// Whether one selection may admit several files.
    pub multiple: bool,
    /// Comma-separated extensions, MIME types, or MIME families. Empty accepts any type.
    pub accept: &'a str,
    /// Maximum queue length. A limit of one replaces existing files on the next accepted selection.
    pub max_count: Option<usize>,
}

/// Accepted picker formats and software-side filtering policy for Upload intake.
#[derive(Clone, Copy, Debug, Default)]
pub struct UploadAccept<'a> {
    /// Formats advertised to the host's picker, such as `image/*,.pdf`.
    pub format: &'a str,
    /// Rule applied to files selected, pasted or dropped.
    pub filter: UploadAcceptFilter<'a>,
}

/// Select which filter evaluates the available file metadata.
#[derive(Clone, Copy, Default)]
pub enum UploadAcceptFilter<'a> {
    /// Match the configured extensions and MIME types.
    #[default]
    Format,
    /// Delegate filtering to the picker and accept files delivered by the host.
    Native,
    /// Match using the caller's filename and MIME rule.
    Custom(&'a dyn Fn(&str, Option<&str>) -> bool),
}

impl std::fmt::Debug for UploadAcceptFilter<'_> {
    /// Describe the filter mode. Example: a closure is printed as `Custom`.
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::Format => "Format",
            Self::Native => "Native",
            Self::Custom(_) => "Custom",
        })
    }
}

/// File metadata and the host's file handle.
#[derive(Clone, Debug)]
pub struct IncomingUpload<T> {
    /// File name used to match extension rules.
    pub name: String,
    /// MIME type when known by the host.
    pub mime_type: Option<String>,
    /// Original handle used by the caller to perform the transfer.
    pub value: T,
}

/// Outcome of checking a picker or drop selection.
#[derive(Clone, Debug)]
pub struct UploadSelection<T> {
    /// Files admitted in the order selected.
    pub accepted: Vec<IncomingUpload<T>>,
    /// Files the selection rules rejected.
    pub rejected: Vec<UploadRejection>,
    /// Whether to remove existing queue entries when adding the accepted file.
    pub replace_existing: bool,
}

/// A rejected file and the condition that blocked it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadRejection {
    /// User-visible file name.
    pub name: String,
    /// Rule that rejected this file.
    pub reason: UploadRejectionReason,
}

/// Why the intake rules rejected a candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadRejectionReason {
    /// Neither the file name nor supplied MIME type matches an accepted format.
    FileType,
    /// Only one file can be selected at a time.
    MultipleDisabled,
    /// The file exceeds the configured queue length.
    MaxCount,
}

impl UploadOptions<'_> {
    /// Filter a batch without reading file contents. Example: a .png filter accepts "art.PNG".
    pub fn select<T>(
        self,
        existing_count: usize,
        files: impl IntoIterator<Item = IncomingUpload<T>>,
    ) -> UploadSelection<T> {
        self.select_with_accept(
            existing_count,
            files,
            UploadAccept {
                format: self.accept,
                ..UploadAccept::default()
            },
        )
    }

    /// Apply an AcceptObject policy before selection limits. Example: accept only names prefixed with `report-`.
    pub fn select_with_accept<T>(
        self,
        existing_count: usize,
        files: impl IntoIterator<Item = IncomingUpload<T>>,
        accept: UploadAccept<'_>,
    ) -> UploadSelection<T> {
        let mut accepted = Vec::new();
        let mut rejected = Vec::new();
        for file in files {
            let accepted_type = match accept.filter {
                UploadAcceptFilter::Format => UploadOptions {
                    accept: accept.format,
                    ..self
                }
                .accepts(&file.name, file.mime_type.as_deref()),
                UploadAcceptFilter::Native => true,
                UploadAcceptFilter::Custom(filter) => filter(&file.name, file.mime_type.as_deref()),
            };
            let reason = if !accepted_type {
                Some(UploadRejectionReason::FileType)
            } else if !self.multiple && !accepted.is_empty() {
                Some(UploadRejectionReason::MultipleDisabled)
            } else {
                None
            };
            if let Some(reason) = reason {
                rejected.push(UploadRejection {
                    name: file.name,
                    reason,
                });
            } else {
                accepted.push(file);
            }
        }
        let replace_existing =
            self.max_count == Some(1) && existing_count > 0 && !accepted.is_empty();
        let extra = match self.max_count {
            // Ant Design keeps the last file from a multi-file selection for maxCount=1.
            Some(1) if accepted.len() > 1 => {
                let latest = accepted.pop().expect("nonempty file selection");
                std::mem::replace(&mut accepted, vec![latest])
            }
            Some(1) | None => Vec::new(),
            Some(maximum) => {
                accepted.split_off(accepted.len().min(maximum.saturating_sub(existing_count)))
            }
        };
        rejected.extend(extra.into_iter().map(|file| UploadRejection {
            name: file.name,
            reason: UploadRejectionReason::MaxCount,
        }));
        UploadSelection {
            accepted,
            rejected,
            replace_existing,
        }
    }

    /// Check file metadata against the accepted formats. Example: image/* matches image/jpeg.
    pub fn accepts(self, name: &str, mime_type: Option<&str>) -> bool {
        let name = name.to_ascii_lowercase();
        let mime_type = mime_type.map(|mime| {
            mime.split(';')
                .next()
                .unwrap_or(mime)
                .trim()
                .to_ascii_lowercase()
        });
        let mut rules = self
            .accept
            .split(',')
            .map(str::trim)
            .filter(|rule| !rule.is_empty())
            .peekable();
        if rules.peek().is_none() {
            return true;
        }
        rules.any(|rule| {
            let rule = rule.to_ascii_lowercase();
            if rule.starts_with('.') {
                name.ends_with(&rule)
            } else if let Some(family) = rule.strip_suffix("/*") {
                mime_type
                    .as_deref()
                    .and_then(|mime| mime.split_once('/'))
                    .is_some_and(|(kind, _)| kind == family)
            } else {
                mime_type.as_deref() == Some(rule.as_str())
            }
        })
    }
}
