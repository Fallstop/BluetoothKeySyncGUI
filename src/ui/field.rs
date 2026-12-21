//! Single-line text buffer. Positions count Unicode characters.
use std::ops::Range;

use crate::MAX_UNLOCK_BYTES;
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Field {
    value: Zeroizing<String>,
    pub(super) verbatim: bool,
    // Position and selection are independent, so Shift can extend either end.
    pub(super) anchor: usize,
    pub(super) cursor: usize,
    pub(super) marked: Option<Range<usize>>,
}

impl Field {
    pub(super) fn text(&self) -> &str {
        &self.value
    }
    pub(super) fn len(&self) -> usize {
        self.value.chars().count()
    }

    pub(super) fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub(super) fn position(&mut self, index: usize, extend: bool) {
        self.cursor = index.min(self.len());
        if !extend {
            self.anchor = self.cursor;
        }
        self.marked = None;
    }

    pub(super) fn replace(&mut self, range: Option<Range<usize>>, text: &str, mark: bool) -> bool {
        if text.contains(['\0', '\r', '\n']) || text.len() > MAX_UNLOCK_BYTES {
            return false;
        }
        let range = range.or_else(|| self.marked.clone()).unwrap_or_else(|| self.selection());
        let n = self.len();
        let start = range.start.min(n);
        let end = range.end.clamp(start, n);
        let byte = |index| self.value.char_indices().nth(index).map_or(self.value.len(), |(i, _)| i);
        let (from, to) = (byte(start), byte(end));
        let size = self.value.len() - (to - from) + text.len();
        if size > MAX_UNLOCK_BYTES {
            return false;
        }
        // Replacing the buffer also wipes the previous contents on edits.
        let mut next = Zeroizing::new(String::with_capacity(size));
        next.push_str(&self.value[..from]);
        next.push_str(text);
        next.push_str(&self.value[to..]);
        self.value = next;
        self.verbatim = false;
        self.position(start + text.chars().count(), false);
        if mark && !text.is_empty() {
            self.marked = Some(start..self.cursor);
        }
        true
    }

    pub(super) fn edit_key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        let selected = self.selection();
        match key {
            "a" if ctrl => {
                self.anchor = 0;
                self.position(self.len(), true);
            }
            "c" | "x" if ctrl => {} // Masked input cannot be copied or cut.
            "home" => self.position(0, shift),
            "end" => self.position(self.len(), shift),
            "left" if !shift && !selected.is_empty() => self.position(selected.start, false),
            "right" if !shift && !selected.is_empty() => self.position(selected.end, false),
            "left" => self.position(self.cursor.saturating_sub(1), shift),
            "right" => self.position(self.cursor + 1, shift),
            "backspace" | "delete" => {
                if selected.is_empty() {
                    self.anchor = if key == "backspace" {
                        self.cursor.saturating_sub(1)
                    } else {
                        (self.cursor + 1).min(self.len())
                    };
                }
                self.replace(None, "", false);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn needs_grouping(&self) -> bool {
        crate::session::recovery_shape(&self.value)
    }

    pub(super) fn into_pin(self) -> Zeroizing<String> {
        self.value
    }

    pub(super) fn into_secret(self) -> Zeroizing<String> {
        crate::session::format_unlock(self.value, self.verbatim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_and_ungrouped_recovery_input_are_equivalent() {
        let grouped = ["123456"; 8].join("-");
        for sample in [grouped.clone(), grouped.replace('-', ""), grouped.replace('-', " ")] {
            let mut field = Field::default();
            assert!(field.replace(None, &sample, false));
            assert!(field.into_secret().as_str() == grouped);
        }
    }

    #[test]
    fn passwords_that_look_like_recovery_keys_can_be_used_verbatim() {
        let digits = "012345".repeat(8);
        let mut field = Field::default();
        assert!(field.replace(None, &digits, false));
        assert!(field.needs_grouping());
        field.verbatim = true;
        assert!(field.into_secret().as_str() == digits);
        let spaced = format!(" {digits} ");
        let mut field = Field::default();
        assert!(field.replace(None, &spaced, false));
        assert!(!field.needs_grouping());
        assert!(field.into_secret().as_str() == spaced);
    }

    #[test]
    fn preserve_spaces_and_edit_unicode_by_mask_position() {
        let mut field = Field::default();
        assert!(field.replace(None, " α👍λ ", false));
        assert_eq!(field.len(), 5);
        field.position(3, false);
        field.edit_key("backspace", false, false);
        assert!(field.replace(None, "é", true));
        assert_eq!(field.marked, Some(2..3));
        assert!(field.replace(None, "ö", false));
        assert!(field.into_secret().as_str() == " αöλ ");
    }

    #[test]
    fn invalid_input_never_truncates_a_password() {
        let mut field = Field::default();
        assert!(field.replace(None, "test", false));
        field.edit_key("a", true, false);
        for invalid in ["multiple\nlines", "nul\0", &"x".repeat(MAX_UNLOCK_BYTES + 1)] {
            assert!(!field.replace(None, invalid, false));
            assert_eq!(field.len(), 4);
        }
        assert!(field.replace(None, "new", false));
        assert_eq!(field.len(), 3);
        field.edit_key("a", true, false);
        field.edit_key("delete", false, false);
        assert!(field.value.is_empty());
    }
}
