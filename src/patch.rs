//! A patch of two mods: the fields that both mods set to different values, and
//! the value that the player chooses for each one.

use crate::service::names::one_line;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// From this many fields on, the player can search in them.
pub const SEARCH_FROM: usize = 20;

/// The most characters of a mod's text that the launcher shows on one line.
const LINE: usize = 300;

/// The names of the games in front of a record.
const GAMES: [&str; 2] = ["k1:", "tsl:"];

/// The names of kjk for a record that one of the mods removes.
const WHOLE: [&str; 2] = ["(row)", "(record)"];

/// What kjk answers to `patch_values`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    mods: Vec<String>,
    patch: Option<String>,
    count: usize,
    untrusted_metadata: Fields,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Fields {
    fields: Vec<Field>,
}

/// A field that both mods set. The mods wrote its texts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Field {
    /// The whole name, such as `tsl:2da/spells/shared/forcepoints`. The
    /// command names the field by it.
    #[serde(rename = "field")]
    pub id: String,
    record: String,
    name: String,
    /// The value of each mod, in the order of [`Choices::mods`]. A mod that
    /// empties the field has none.
    values: [Option<String>; 2],
    /// The mod or the patch whose value the game uses now.
    used: Option<String>,
    /// The mod whose value the patch has that the profile has already.
    taken: Option<String>,
    can_choose: bool,
    why_not: Option<String>,
}

impl Field {
    pub fn name(&self) -> String {
        if self.is_whole() {
            return "Whole record".into();
        }
        one_line(&self.name, LINE)
    }

    /// Whether the two mods differ about the whole record, because one of them
    /// removes it.
    fn is_whole(&self) -> bool {
        !self.can_choose && WHOLE.contains(&self.name.as_str())
    }

    /// The record that the field belongs to, without the name of the game.
    pub fn record(&self) -> String {
        let record = (GAMES.iter()).find_map(|game| self.record.strip_prefix(game));
        one_line(record.unwrap_or(&self.record), LINE)
    }

    /// What the mod at `side` does with the field: its value, or a word of the
    /// launcher.
    pub fn value(&self, side: usize) -> String {
        let [this, other] = [side, 1 - side].map(|side| {
            let value = self.values[side].as_deref().unwrap_or_default();
            one_line(value, LINE)
        });
        // For a whole record, kjk sends a value of the mod that changes it and
        // none of the mod that removes it.
        let word = match (self.is_whole(), this.is_empty(), other.is_empty()) {
            (true, true, false) => "Removed",
            (true, false, _) => "Changed",
            (true, true, true) => "",
            (false, true, _) => "Empty",
            (false, false, _) => return this,
        };
        word.into()
    }

    /// Why the player cannot choose a value, or `None` when they can.
    pub fn why_not(&self) -> Option<&str> {
        let why = self.why_not.as_deref();
        (!self.can_choose).then_some(why.unwrap_or("A patch cannot choose a value here."))
    }

    /// Whether each of `words` is in the name of the field or of its record.
    fn has(&self, words: &[String]) -> bool {
        let name = format!("{}/{}", self.record(), self.name()).to_lowercase();
        words.iter().all(|word| name.contains(word.as_str()))
    }
}

/// The fields of two mods, and the choices of the player.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// The two mods, the one that loads first at the front.
    pub mods: [String; 2],
    pub fields: Vec<Field>,
    /// The patch of the two mods that the profile has already.
    patch: Option<String>,
    /// How many fields the two mods set to different values. kjk sends at most
    /// 500 of them.
    pub count: usize,
    /// The mod that the player chose, for each field that they changed.
    picked: HashMap<String, String>,
}

impl Choices {
    /// Reads kjk's answer to `patch_values`, or returns `None` when it is not
    /// one.
    pub fn read(answer: &Value) -> Option<Choices> {
        let answer = Answer::deserialize(answer).ok()?;
        let mut fields = answer.untrusted_metadata.fields;
        // The fields without a choice are at the end, so that the player has
        // the others together.
        fields.sort_by_key(|field| !field.can_choose);
        Some(Choices {
            mods: answer.mods.try_into().ok()?,
            count: answer.count.max(fields.len()),
            fields,
            patch: answer.patch,
            picked: HashMap::new(),
        })
    }

    /// Takes the newer answer `new`, and keeps the player's own choices.
    pub fn renew(&mut self, new: Choices) {
        let picked = std::mem::take(&mut self.picked);
        *self = Choices { picked, ..new };
    }

    /// Which of the two mods has the value that is selected for `field`. At
    /// the start, that is the value that the game uses now.
    pub fn side(&self, field: &Field) -> Option<usize> {
        if !field.can_choose {
            return None;
        }
        let place = |of: &String| self.mods.iter().position(|name| name == of);
        let ways = [
            self.picked.get(&field.id),
            field.used.as_ref(),
            field.taken.as_ref(),
        ];
        ways.into_iter().flatten().find_map(place)
    }

    /// Another mod whose value the game uses for `field`, because it loads
    /// after both mods. A patch does not change that.
    pub fn other<'a>(&self, field: &'a Field) -> Option<&'a str> {
        (field.used.as_deref())
            .filter(|used| !self.mods.iter().any(|name| name == used))
            .filter(|used| self.patch.as_deref() != Some(used))
    }

    /// Selects the value of the mod at `side` for the fields at `places`.
    pub fn pick(&mut self, places: &[usize], side: usize) {
        for at in places {
            let field = self.fields[*at].id.clone();
            self.picked.insert(field, self.mods[side].clone());
        }
    }

    /// The places of the fields that a search for `words` finds.
    pub fn found(&self, words: &str) -> Vec<usize> {
        let words: Vec<String> = (words.split_whitespace())
            .map(|word| word.to_lowercase())
            .collect();
        (self.fields.iter().enumerate())
            .filter(|(_, field)| field.has(&words))
            .map(|(at, _)| at)
            .collect()
    }

    /// Whether every field at `places` that has a choice has the value of the
    /// mod at `side`.
    pub fn all_from(&self, places: &[usize], side: usize) -> bool {
        let mut fields = (places.iter())
            .map(|at| &self.fields[*at])
            .filter(|field| field.can_choose)
            .peekable();
        fields.peek().is_some() && fields.all(|field| self.side(field) == Some(side))
    }

    /// The selected mod of each field, for the command `patch`.
    fn take(&self) -> Map<String, Value> {
        (self.fields.iter())
            .filter_map(|field| {
                let side = self.side(field)?;
                Some((field.id.clone(), json!(self.mods[side])))
            })
            .collect()
    }

    /// The command that makes the patch, or `None` while no field has a
    /// selected value.
    pub fn command(&self) -> Option<Value> {
        let take = self.take();
        (!take.is_empty())
            .then(|| json!({ "cmd": "patch", "mods": self.mods, "take": take, "again": false }))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A field of the record `spells` with the values "10" and "20", and
    /// `more` in place of other texts of kjk.
    pub(crate) fn field(name: &str, more: Value) -> Value {
        let mut field = json!({
            "field": format!("tsl:2da/spells/shared/{name}"),
            "record": "tsl:2da/spells/shared",
            "name": name,
            "values": ["10", "20"],
            "files": ["records/a.rec.toml", "records/b.rec.toml"],
            "used": "bigger-blasters",
            "taken": null,
            "can_choose": true,
            "why_not": null,
        });
        for (key, value) in more.as_object().unwrap() {
            field[key] = value.clone();
        }
        field
    }

    /// kjk's answer with `fields`, which its stand-in also sends.
    pub(crate) fn answer(fields: Vec<Value>) -> Value {
        json!({
            "ok": true,
            "profile": "restored",
            "mods": ["k1cp", "bigger-blasters"],
            "patch": "patch-k1cp-bigger-blasters",
            "count": fields.len(),
            "untrusted_metadata": { "untrusted": true, "fields": fields },
        })
    }

    fn choices(fields: Vec<Value>) -> Choices {
        Choices::read(&answer(fields)).unwrap()
    }

    fn taken(choices: &Choices) -> Value {
        choices.command().map_or(Value::Null, |c| c["take"].clone())
    }

    #[test]
    fn the_selected_value_is_the_one_that_the_game_uses_now() {
        let patch = "patch-k1cp-bigger-blasters";
        for (more, side, other) in [
            (json!({ "used": "k1cp" }), Some(0), None),
            (json!({ "used": "bigger-blasters" }), Some(1), None),
            (json!({ "used": patch, "taken": "k1cp" }), Some(0), None),
            (json!({ "used": patch, "taken": null }), None, None),
            (json!({ "used": "third" }), None, Some("third")),
            (
                json!({ "used": "third", "taken": "k1cp" }),
                Some(0),
                Some("third"),
            ),
            (
                json!({ "used": "bigger-blasters", "can_choose": false }),
                None,
                None,
            ),
        ] {
            let choices = choices(vec![field("cost", more.clone())]);
            let field = &choices.fields[0];
            assert_eq!(choices.side(field), side, "{more}");
            assert_eq!(choices.other(field), other, "{more}");
            let expected = side.map_or(Value::Null, |side| {
                let of = &choices.mods[side];
                json!({ "tsl:2da/spells/shared/cost": of })
            });
            assert_eq!(taken(&choices), expected, "{more}");
        }
    }

    #[test]
    fn the_command_has_every_selected_value_and_leaves_out_the_other_fields() {
        let mut choices = choices(vec![
            field("cost", json!({})),
            field("range", json!({})),
            field("list", json!({ "can_choose": false })),
            field("other", json!({ "used": "third" })),
        ]);
        choices.pick(&[1], 0);
        assert_eq!(
            choices.command(),
            Some(json!({
                "cmd": "patch",
                "mods": ["k1cp", "bigger-blasters"],
                "take": {
                    "tsl:2da/spells/shared/cost": "bigger-blasters",
                    "tsl:2da/spells/shared/range": "k1cp",
                },
                "again": false,
            }))
        );
    }

    #[test]
    fn one_press_takes_every_value_of_a_mod_in_the_fields_that_show() {
        let mut choices = choices(vec![
            field("cost", json!({})),
            field("range", json!({ "used": "third" })),
            field("list", json!({ "can_choose": false })),
        ]);
        let all = choices.found("");
        assert_eq!(all, [0, 1, 2]);
        assert!(!choices.all_from(&all, 1), "one field has no selection");
        choices.pick(&all, 1);
        assert!(choices.all_from(&all, 1));
        let cost = choices.found("cost");
        choices.pick(&cost, 0);
        assert!(choices.all_from(&cost, 0));
        assert!(!choices.all_from(&all, 0) && !choices.all_from(&all, 1));
        assert!(!choices.all_from(&[2], 0), "a field without a choice");
        assert_eq!(
            taken(&choices),
            json!({ "tsl:2da/spells/shared/cost": "k1cp", "tsl:2da/spells/shared/range": "bigger-blasters" })
        );
    }

    #[test]
    fn a_search_finds_a_field_by_its_name_and_by_its_record() {
        let choices = choices(vec![
            field("forcepoints", json!({})),
            field("Range", json!({ "record": "k1:2da/feat/shared" })),
        ]);
        for (words, found) in [
            ("", &[0, 1][..]),
            ("  ", &[0, 1]),
            ("range", &[1]),
            ("SHARED", &[0, 1]),
            ("shared points", &[0]),
            ("spells/shared/force", &[0]),
            ("k1:", &[]),
            ("range forcepoints", &[]),
        ] {
            assert_eq!(choices.found(words), found, "{words:?}");
        }
    }

    #[test]
    fn a_newer_answer_keeps_the_choices_of_the_player() {
        let two = || vec![field("cost", json!({})), field("range", json!({}))];
        let mut choices = choices(two());
        choices.pick(&[0], 0);
        // The two mods load in the other order now.
        let mut new = answer(two());
        new["mods"] = json!(["bigger-blasters", "k1cp"]);
        choices.renew(Choices::read(&new).unwrap());
        assert_eq!(choices.mods, ["bigger-blasters", "k1cp"]);
        assert_eq!(
            taken(&choices),
            json!({ "tsl:2da/spells/shared/cost": "k1cp", "tsl:2da/spells/shared/range": "bigger-blasters" })
        );
        choices.renew(self::choices(vec![field(
            "cost",
            json!({ "can_choose": false }),
        )]));
        assert_eq!(taken(&choices), Value::Null, "the field has no choice now");
    }

    #[test]
    fn the_texts_of_a_mod_stay_on_one_line() {
        let long = "x".repeat(LINE + 1);
        let choices = choices(vec![field(
            "co\u{202e}st\nnow",
            json!({ "record": "k1:2da/a\nb", "values": [long, "\n"] }),
        )]);
        let field = &choices.fields[0];
        assert_eq!(field.name(), "cost now");
        assert_eq!(field.record(), "2da/a b");
        assert_eq!(field.value(0).chars().count(), LINE);
        assert_eq!(field.value(1), "Empty");
        // The command has the name as kjk sent it.
        let id = "tsl:2da/spells/shared/co\u{202e}st\nnow";
        assert_eq!(taken(&choices), json!({ id: "bigger-blasters" }));
    }

    #[test]
    fn a_removed_record_has_words_in_place_of_a_name_and_values() {
        for (name, values, can_choose, shown) in [
            (
                "(row)",
                json!([null, "20"]),
                false,
                ["Whole record", "Removed", "Changed"],
            ),
            (
                "(record)",
                json!(["10", null]),
                false,
                ["Whole record", "Changed", "Removed"],
            ),
            (
                "(row)",
                json!([null, null]),
                false,
                ["Whole record", "", ""],
            ),
            ("(row)", json!(["10", null]), true, ["(row)", "10", "Empty"]),
            ("cost", json!(["10", null]), false, ["cost", "10", "Empty"]),
        ] {
            let more = json!({ "values": values, "can_choose": can_choose });
            let choices = choices(vec![field(name, more)]);
            let field = &choices.fields[0];
            assert_eq!([field.name(), field.value(0), field.value(1)], shown);
        }
    }

    #[test]
    fn the_fields_without_a_choice_are_at_the_end() {
        let no_choice = || json!({ "can_choose": false });
        let choices = choices(vec![
            field("list", no_choice()),
            field("cost", json!({})),
            field("(row)", no_choice()),
            field("range", json!({})),
        ]);
        let names: Vec<String> = choices.fields.iter().map(Field::name).collect();
        assert_eq!(names, ["cost", "range", "list", "Whole record"]);
    }

    #[test]
    fn an_answer_without_two_mods_is_no_answer() {
        for mods in [
            json!([]),
            json!(["k1cp"]),
            json!("k1cp"),
            json!(["a", "b", "c"]),
        ] {
            let mut answer = answer(vec![field("cost", json!({}))]);
            answer["mods"] = mods;
            assert_eq!(Choices::read(&answer), None);
        }
        let mut field = field("cost", json!({}));
        field["values"] = json!(["10"]);
        assert_eq!(Choices::read(&answer(vec![field])), None);
    }

    #[test]
    fn a_field_without_a_choice_always_has_a_reason() {
        for (more, why) in [
            (json!({}), None),
            (
                json!({ "can_choose": false, "why_not": "A list." }),
                Some("A list."),
            ),
            (
                json!({ "can_choose": false }),
                Some("A patch cannot choose a value here."),
            ),
        ] {
            let choices = choices(vec![field("cost", more)]);
            assert_eq!(choices.fields[0].why_not(), why);
        }
    }
}
