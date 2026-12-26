//! Only allow-listed codes and counters cross the diagnostics boundary.
//! Never forward an OS error string, file path, session id or record.
use serde::Serialize;
use std::io;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Issue {
    Missing,
    Denied,
    Busy,
    Full,
    Damaged,
    Unsupported,
    Unavailable,
}

impl From<&io::Error> for Issue {
    fn from(error: &io::Error) -> Self {
        use io::ErrorKind::*;
        match error.kind() {
            NotFound => Self::Missing,
            StorageFull | QuotaExceeded => Self::Full,
            _ if matches!(error.raw_os_error(), Some(39 | 112)) && cfg!(windows) => Self::Full,
            InvalidData | UnexpectedEof => Self::Damaged,
            Unsupported => Self::Unsupported,
            _ if matches!(error.raw_os_error(), Some(32 | 33)) && cfg!(windows) => Self::Busy,
            PermissionDenied | ReadOnlyFilesystem => Self::Denied,
            _ => Self::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Records {
    pub malformed: usize,
    pub unknown: usize,
    pub oversized: usize,
    pub unfinished: usize,
}

impl Records {
    pub fn add(&mut self, other: Self) {
        self.malformed += other.malformed;
        self.unknown += other.unknown;
        self.oversized += other.oversized;
        self.unfinished += other.unfinished;
    }

    pub fn has_errors(self) -> bool {
        // The size limit is a reader policy, not evidence of invalid JSON.
        // Keep the skip count in diagnostics without raising a persistent alert.
        self.malformed != 0 || self.unknown != 0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub directory: Option<Issue>,
    pub index: Option<Issue>,
    pub logs: usize,
    pub unreadable: usize,
    pub unnamed: usize,
    pub records: Records,
}
