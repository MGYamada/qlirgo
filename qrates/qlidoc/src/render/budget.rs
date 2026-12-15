//! Bound individual page builders and the shared output inventory.

use std::fmt;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{FILE_BYTES, Files, TOTAL_BYTES};

use super::OutputFormat;

pub(super) struct Site {
    pub files: Files,
    page_limit: usize,
    site_limit: usize,
    used: usize,
}

impl Site {
    pub fn new(format: OutputFormat) -> Self {
        // Dual output has two indexes, and ordinary Markdown and dual sites
        // support large reference inventories beyond the deployable subset.
        let (page_limit, site_limit) = match format {
            OutputFormat::Html => (FILE_BYTES as usize, TOTAL_BYTES),
            OutputFormat::Markdown | OutputFormat::Both => (8 << 20, 64 << 20),
        };
        Self {
            files: Files::new(),
            page_limit,
            site_limit,
            used: 0,
        }
    }

    pub fn page(&self, label: &str) -> Page {
        Page {
            label: label.to_owned(),
            limit: self.page_limit.min(self.site_limit - self.used),
            text: String::new(),
        }
    }

    pub fn insert(&mut self, label: String, bytes: Vec<u8>) -> Result<(), Diagnostic> {
        // Count layout and assets too, including pages finished while another
        // builder (such as the index or search page) was still open.
        if bytes.len() > self.page_limit {
            return Err(limit(&label, self.page_limit));
        }
        if bytes.len() > self.site_limit - self.used {
            return Err(Diagnostic::error(
                "limit",
                "tool",
                format!(
                    "Generated site exceeds the {}-byte output limit at {label:?}.",
                    self.site_limit
                ),
            ));
        }
        self.used += bytes.len();
        if self.files.insert(label, bytes).is_some() {
            return Err(super::super::output_error(
                "Repeated documentation output path.",
            ));
        }
        Ok(())
    }
}

fn limit(label: &str, bytes: usize) -> Diagnostic {
    Diagnostic::error(
        "limit",
        "tool",
        format!("Generated page {label:?} exceeds the {bytes}-byte output budget."),
    )
}

pub(super) struct Page {
    label: String,
    limit: usize,
    pub text: String,
}

impl Page {
    pub fn exceeded(&self) -> Diagnostic {
        limit(&self.label, self.limit)
    }

    pub fn push_str(&mut self, text: &str) -> Result<(), Diagnostic> {
        fmt::Write::write_str(self, text).map_err(|_| self.exceeded())
    }

    pub fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> Result<(), Diagnostic> {
        fmt::write(self, args).map_err(|_| self.exceeded())
    }
}

impl fmt::Write for Page {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > self.limit - self.text.len() {
            return Err(fmt::Error);
        }
        self.text.push_str(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendering_accounts_for_late_pages_and_stops_before_appending_over_budget() {
        let mut site = Site::new(OutputFormat::Both);
        site.page_limit = 8;
        site.site_limit = 10;
        let mut index = site.page("index.html");
        write!(index, "12345678").unwrap();
        assert_eq!(index.push_str("x").unwrap_err().id, "limit");
        assert_eq!(index.text, "12345678");
        site.insert("page.md".into(), vec![0; 4]).unwrap();
        assert!(
            site.insert("index.html".into(), index.text.into_bytes())
                .is_err()
        );
        assert_eq!(site.files.len(), 1);
        let mut next = site.page("next.html");
        assert!(write!(next, "1234567").is_err());
        assert!(next.text.is_empty());
    }
}
