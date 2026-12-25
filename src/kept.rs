//! A value that takes some work to find, such as whether a folder exists.
//! It is found once, and again only when its key changes, so that the window
//! does not do the work on every frame. [`Later`] finds it on another thread.

use eframe::egui;
use std::sync::mpsc;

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

/// As [`Kept`], but another thread finds the value, because a slow drive can
/// take seconds to answer. The window draws the value found last until then.
pub struct Later<K, T> {
    found: Option<(K, T)>,
    /// The key that the other thread works for, and where the value comes.
    asked: Option<(K, mpsc::Receiver<T>)>,
}

impl<K, T> Default for Later<K, T> {
    fn default() -> Self {
        Later {
            found: None,
            asked: None,
        }
    }
}

impl<K: Clone + PartialEq + Send + 'static, T: Send + 'static> Later<K, T> {
    /// The value found last, with the key it was found for. This can be
    /// another key than `key`, and it is `None` before the first value.
    /// `find` runs on another thread when `key` is a new one, and the window
    /// draws again when the value is there.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        key: K,
        find: impl FnOnce(&K) -> T + Send + 'static,
    ) -> Option<&(K, T)> {
        if let Some((asked, answer)) = self.asked.take() {
            match answer.try_recv() {
                Ok(value) => self.found = Some((asked, value)),
                Err(_) => self.asked = Some((asked, answer)),
            }
        }
        let found = self.found.as_ref().is_some_and(|(last, _)| *last == key);
        let asked = self.asked.as_ref().is_some_and(|(last, _)| *last == key);
        if !found && !asked {
            let (tell, answer) = mpsc::channel();
            self.asked = Some((key.clone(), answer));
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tell.send(find(&key));
                ctx.request_repaint();
            });
        }
        self.found.as_ref()
    }

    /// The value found last, without a new look.
    pub fn last(&self) -> Option<&T> {
        self.found.as_ref().map(|(_, value)| value)
    }

    /// Whether a value was found or asked for already, for a test.
    #[cfg(test)]
    pub fn looked(&self) -> bool {
        self.found.is_some() || self.asked.is_some()
    }
}

impl<K: Clone + PartialEq + Send + 'static, T: Send + 'static> Later<(K, u64), T> {
    /// The value for `key`, which another thread finds again for each `visit`
    /// of the player. The value of the last visit shows until then. It is
    /// `None` until there is one for this `key`.
    pub fn on_visit(
        &mut self,
        ctx: &egui::Context,
        key: K,
        visit: u64,
        find: impl FnOnce(&K) -> T + Send + 'static,
    ) -> Option<&T> {
        let found = self.get(ctx, (key.clone(), visit), move |(key, _)| find(key));
        let same = found.filter(|((of, _), _)| *of == key);
        same.map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::{egui, Kept, Later};
    use std::sync::mpsc;
    use std::time::Duration;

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

    #[test]
    fn another_thread_finds_the_value_and_the_last_one_shows_until_then() {
        let ctx = egui::Context::default();
        let mut later = Later::default();
        let mut last = None;
        for key in [1, 2] {
            // The value comes when the test sends it.
            let (send, value) = mpsc::channel();
            let mut value = Some(value);
            let mut get = |later: &mut Later<i32, i32>| {
                let value = value.take();
                let find = move |_: &i32| value.expect("one look").recv().unwrap();
                later.get(&ctx, key, find).copied()
            };
            assert_eq!(get(&mut later), last);
            // A second frame starts no second look.
            assert_eq!(get(&mut later), last);
            send.send(key * 10).unwrap();
            last = Some((key, key * 10));
            for _ in 0..1000 {
                if get(&mut later) == last {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(get(&mut later), last);
        }
    }

    #[test]
    fn a_new_visit_shows_the_last_value_and_a_new_key_shows_none() {
        let ctx = egui::Context::default();
        let mut later = Later::default();
        let mut look = |key: i32, visit| later.on_visit(&ctx, key, visit, |key| key * 10).copied();
        for key in [1, 2] {
            assert_eq!(look(key, 1), None);
            for _ in 0..1000 {
                if look(key, 1).is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(look(key, 1), Some(key * 10));
            assert_eq!(look(key, 2), Some(key * 10));
        }
    }
}
