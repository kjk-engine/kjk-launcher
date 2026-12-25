//! How a size in bytes is written for the player.

/// "14.6 GB", "250 MB", "12 KB" or "1 KB": gigabytes with one decimal
/// from 1 GB up, megabytes from 1 MB up, kilobytes below that, and "1 KB"
/// for anything under 1 KB. A kilobyte is 1,000 bytes, a megabyte
/// 1,000,000 bytes and a gigabyte 1,000,000,000 bytes.
pub fn size(bytes: u64) -> String {
    let kilobytes = (bytes as f64 / 1e3).round() as u64;
    let megabytes = (bytes as f64 / 1e6).round() as u64;
    if kilobytes < 1000 {
        format!("{} KB", kilobytes.max(1))
    } else if megabytes < 1000 {
        format!("{megabytes} MB")
    } else {
        format!("{:.1} GB", bytes as f64 / 1e9)
    }
}

#[cfg(test)]
mod tests {
    use super::size;

    #[test]
    fn sizes_in_kilobytes_megabytes_and_gigabytes() {
        let cases = [
            (0, "1 KB"),
            (300, "1 KB"),
            (999, "1 KB"),
            (12_000, "12 KB"),
            (12_400, "12 KB"),
            (999_400, "999 KB"),
            (999_600, "1 MB"),
            (1_000_000, "1 MB"),
            (250_400_000, "250 MB"),
            (999_400_000, "999 MB"),
            (999_600_000, "1.0 GB"),
            (14_640_000_000, "14.6 GB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(size(bytes), expected, "{bytes}");
        }
    }
}
