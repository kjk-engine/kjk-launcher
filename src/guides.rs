//! The pages of kjk's modding guide on GitHub, which the links of Create open.

use crate::config::REPO;

/// The words of each link, and its page in `docs/modding-sdk` of kjk.
pub const GUIDES: [(&str, &str); 5] = [
    ("First mod", "making-a-mod.md"),
    (
        "Records",
        "tier1-spec.md#4-record-patches-recordsrectoml-kotor-1--tsl-only",
    ),
    ("Models and pictures", "models-and-pictures.md"),
    ("Code mods", "tier3-spec.md"),
    ("Packing", "making-a-mod.md#packing-the-mod"),
];

/// Where `page` is for the version `tag` of kjk. GitHub has no tag for a kjk
/// that the player built, or for a folder with a name of its own, so those
/// get the newest page.
pub fn address(page: &str, tag: &str) -> String {
    let source = if is_release(tag) { tag } else { "main" };
    format!("https://github.com/{REPO}/blob/{source}/docs/modding-sdk/{page}")
}

/// Whether `tag` looks like one of kjk's releases, such as `v0.26.0` or
/// `v0.26.0-rc.1`.
fn is_release(tag: &str) -> bool {
    let number = tag.strip_prefix('v').unwrap_or("");
    number.starts_with(|c: char| c.is_ascii_digit())
        && number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guide_is_the_one_of_the_selected_version() {
        for (tag, source) in [
            ("v0.26.0", "v0.26.0"),
            ("v0.26.0-rc.1", "v0.26.0-rc.1"),
            (&crate::own::tag("v0.26.0"), "main"),
            ("nightly", "main"),
            ("v0.26.0 of a friend", "main"),
            ("v0.26.0/../..", "main"),
            ("", "main"),
        ] {
            let page =
                format!("https://github.com/kjk-engine/kjk/blob/{source}/docs/modding-sdk/a.md");
            assert_eq!(address("a.md", tag), page, "{tag}");
        }
    }
}
