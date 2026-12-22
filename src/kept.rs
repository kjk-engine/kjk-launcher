//! A value that takes some work to find, such as whether a folder exists.
//! It is found once, and again only when its key changes, so that the window
//! does not do the work on every frame.

/// The value found last, with the key it was found for.
pub struct Kept<K, T>(Option<(K, T)>);

impl<K, T> Default for Kept<K, T> {
    fn default() -> Self {
        Kept(None)
    }
}

impl<K: PartialEq, T> Kept<K, T> {
    /// The value for `key`. `find` runs only when the last call had another
    /// key.
    pub fn get(&mut self, key: K, find: impl FnOnce(&K) -> T) -> &T {
        let known = self.0.take().filter(|(last, _)| *last == key);
        let kept = known.unwrap_or_else(|| {
            let value = find(&key);
            (key, value)
        });
        &self.0.insert(kept).1
    }

    /// Whether the value was found already, for a test.
    #[cfg(test)]
    pub fn found(&self) -> bool {
        self.0.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;

    #[test]
    fn the_value_is_found_again_only_for_another_key() {
        let mut kept = Kept::default();
        let mut found = Vec::new();
        for key in [1, 1, 1, 2, 2, 1] {
            let value = *kept.get(key, |key| {
                found.push(*key);
                key * 10
            });
            assert_eq!(value, key * 10);
        }
        assert_eq!(found, [1, 2, 1]);
    }
}
