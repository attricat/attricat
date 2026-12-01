//! Explore navigation rules shared by workspace settings and solution packs.

/// The longest Explore navigation section label, in characters.
pub const MAX_EXPLORE_NAVIGATION_SECTION_CHARS: usize = 64;

/// Whether `section` is a label the sidebar can show: not blank, without
/// surrounding whitespace, and at most [`MAX_EXPLORE_NAVIGATION_SECTION_CHARS`].
pub fn is_valid_section_label(section: &str) -> bool {
    !section.is_empty()
        && section.trim() == section
        && section.chars().count() <= MAX_EXPLORE_NAVIGATION_SECTION_CHARS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_labels_are_trimmed_and_bounded() {
        assert!(is_valid_section_label("Sales"));
        assert!(is_valid_section_label(
            &"x".repeat(MAX_EXPLORE_NAVIGATION_SECTION_CHARS)
        ));
        assert!(!is_valid_section_label(""));
        assert!(!is_valid_section_label(" Sales"));
        assert!(!is_valid_section_label(
            &"x".repeat(MAX_EXPLORE_NAVIGATION_SECTION_CHARS + 1)
        ));
    }
}
