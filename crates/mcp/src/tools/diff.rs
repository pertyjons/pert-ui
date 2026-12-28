//! `ui_diff`: what has changed since an earlier look at the same components.

use super::{
    Arguments, Deadline, header,
    inspect::{self, Observation, Seeing, Seen},
    values,
};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::{ComponentInspection, InspectionQuery, Selector};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) const DESCRIPTION: &str = "\
Reports what has changed since an earlier `ui_inspect` or `ui_diff` answer: pass \
its `observation` number as `since`. It looks for the same components with the \
same filters and compares what that answer reported, so ask for `geometry`, \
`items` or `properties` there to have them compared. Each change is `changed`, \
`appeared`, `disappeared`, `replaced` when another component has taken the \
place of one, or `no_longer_matches` when a component is still there but the \
filters leave it out, for example since it was hidden. `fields` tells the old \
and new state. `same` is true when nothing changed. Leave out what changes all \
the time with `ignore` and `ignore_ids`. The answer is an observation too.";

/// The fields that can be left out of a comparison.
const FIELDS: [&str; 21] = [
    "path",
    "key",
    "parent",
    "window",
    "part",
    "name",
    "description",
    "value",
    "disabled",
    "read_only",
    "invalid",
    "warning",
    "required",
    "protected",
    "expanded",
    "actions",
    "items",
    "focused",
    "placement",
    "geometry",
    "properties",
];
/// The most differences told of one component.
const DIFFERENCES: usize = 40;

pub(super) fn schema() -> Value {
    let mut properties = inspect::pages();
    for (name, property) in [
        (
            "since",
            json!({
                "type": "integer",
                "minimum": 1,
                "description": "`observation` of the answer to compare with. The latest \
                                answers are kept."
            }),
        ),
        (
            "ignore",
            json!({
                "type": "array",
                "items": { "type": "string", "enum": FIELDS },
                "description": "Fields not to compare."
            }),
        ),
        (
            "ignore_ids",
            json!({
                "type": "array",
                "items": { "type": "integer", "minimum": 0 },
                "description": "Components to leave out with everything inside them, such as \
                                live meters."
            }),
        ),
    ] {
        properties.insert(name.into(), property);
    }
    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

/// What a comparison leaves out.
#[derive(Default)]
struct Ignored {
    fields: BTreeSet<String>,
    ids: BTreeSet<u64>,
    /// The places of `ids`, which hold what is inside them.
    paths: Vec<Vec<Value>>,
}

impl Ignored {
    fn read(arguments: &mut Arguments) -> Result<Self, ToolError> {
        let invalid = |message: &str| ToolError::InvalidArguments(message.into());
        let mut fields = BTreeSet::new();
        for field in arguments.list("ignore")?.unwrap_or_default() {
            match field.as_str().filter(|field| FIELDS.contains(field)) {
                Some("geometry") => {
                    fields.extend(["bounds", "visible_bounds"].map(str::to_owned));
                }
                Some(field) => {
                    fields.insert(field.to_owned());
                }
                None => return Err(invalid("`ignore` must list fields of `ui_inspect`")),
            }
        }
        let ids = arguments.list("ignore_ids")?.unwrap_or_default();
        let ids: Option<_> = ids.iter().map(Value::as_u64).collect();
        Ok(Self {
            fields,
            ids: ids.ok_or_else(|| invalid("`ignore_ids` must list ids"))?,
            paths: Vec::new(),
        })
    }

    /// Finds out where the ignored components are or were.
    fn locate<'a>(
        &mut self,
        session: &SessionShared,
        seen: impl Iterator<Item = &'a Seen>,
        deadline: Deadline,
    ) -> Result<(), ToolError> {
        let mut unknown = self.ids.clone();
        for seen in seen.filter(|seen| self.ids.contains(&seen.id)) {
            unknown.remove(&seen.id);
            self.paths.extend(path(&seen.value).cloned());
        }
        for id in unknown {
            let query = InspectionQuery::components(Selector::id(id));
            let reply = deadline.reply(&session.host.inspection.query(query)?)?;
            let found = reply.value.components.into_iter();
            let paths = found.filter_map(|record| record.path);
            self.paths
                .extend(paths.map(|path| path.into_iter().map(Value::from).collect()));
        }
        Ok(())
    }

    fn covers(&self, seen: &Seen) -> bool {
        let parent = seen.value["parent"].as_u64();
        self.ids.contains(&seen.id)
            || parent.is_some_and(|parent| self.ids.contains(&parent))
            || path(&seen.value)
                .is_some_and(|path| self.paths.iter().any(|ignored| path.starts_with(ignored)))
    }
}

fn path(record: &Value) -> Option<&Vec<Value>> {
    record["path"].as_array()
}

/// Where a component is, whichever component that is. Two can share a place.
fn place(seen: &Seen) -> String {
    let record = &seen.value;
    let at = match path(record) {
        Some(path) => json!(path),
        None => json!([record["parent"], record["key"]]),
    };
    json!([record["window"], at, record["part"], record["role"]]).to_string()
}

/// The differences between two records as `{ field: { from, to } }`.
fn differences(old: &Seen, new: &Seen, ignored: &BTreeSet<String>) -> Map<String, Value> {
    let mut found = Differences::default();
    let (Value::Object(from), Value::Object(to)) = (&old.value, &new.value) else {
        return Map::new();
    };
    let names: BTreeSet<_> = from.keys().chain(to.keys()).collect();
    for name in names {
        let skipped = match name.as_str() {
            "id" => true,
            // The parent of a replaced component was often replaced as well.
            "parent" => old.id != new.id,
            name => ignored.contains(name),
        };
        if skipped {
            continue;
        }
        let (from, to) = (from.get(name), to.get(name));
        // Large fields are compared part by part.
        if matches!(name.as_str(), "items" | "properties")
            && let (Some(from), Some(to)) = (from, to)
        {
            found.compare(name, from, to);
        } else if from != to {
            found.add(name, from, to);
        }
    }
    // What was cut can differ where the reported part does not.
    for (name, whole) in &new.cut {
        let before = old.cut.iter().find(|(cut, _)| cut == name);
        let differs = before.is_none_or(|(_, before)| before != whole);
        if differs && !ignored.contains(*name) && !found.names(name) {
            let unseen = json!({ "differs_beyond_what_is_reported": true });
            found.fields.insert((*name).into(), unseen);
        }
    }
    found.finish()
}

#[derive(Default)]
struct Differences {
    fields: Map<String, Value>,
    /// How many are not told.
    more: usize,
}

impl Differences {
    fn add(&mut self, name: &str, from: Option<&Value>, to: Option<&Value>) {
        if self.fields.len() < DIFFERENCES {
            self.fields
                .insert(name.into(), json!({ "from": from, "to": to }));
        } else {
            self.more += 1;
        }
    }

    fn compare(&mut self, name: &str, from: &Value, to: &Value) {
        match (from, to) {
            (Value::Object(old), Value::Object(new)) => {
                let keys: BTreeSet<_> = old.keys().chain(new.keys()).collect();
                for key in keys {
                    let name = format!("{name}.{key}");
                    match (old.get(key), new.get(key)) {
                        (Some(from), Some(to)) => self.compare(&name, from, to),
                        (from, to) => self.add(&name, from, to),
                    }
                }
            }
            (Value::Array(old), Value::Array(new)) if old.len() == new.len() => {
                for (index, (from, to)) in old.iter().zip(new).enumerate() {
                    self.compare(&format!("{name}.{index}"), from, to);
                }
            }
            // Entries have no identity, so pairing them would be a guess.
            (Value::Array(old), Value::Array(new)) => {
                let (from, to) = (json!(old.len()), json!(new.len()));
                self.add(&format!("{name}.length"), Some(&from), Some(&to));
            }
            _ if from != to => self.add(name, Some(from), Some(to)),
            _ => {}
        }
    }

    /// Whether a difference in the field `name` is told.
    fn names(&self, name: &str) -> bool {
        let mut fields = self.fields.keys();
        fields.any(|field| field.split('.').next() == Some(name))
    }

    fn finish(mut self) -> Map<String, Value> {
        if self.more > 0 {
            self.fields.insert("more".into(), self.more.into());
        }
        self.fields
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Changed,
    Appeared,
    Disappeared,
    Replaced,
    NoLongerMatches,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Appeared => "appeared",
            Self::Disappeared => "disappeared",
            Self::Replaced => "replaced",
            Self::NoLongerMatches => "no_longer_matches",
        }
    }
}

/// One entry of the answer, about a component that is or was there.
fn entry(kind: Kind, seen: &Seen, more: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut entry = Map::new();
    entry.insert("change".into(), kind.name().into());
    entry.insert("id".into(), seen.id.into());
    for name in ["path", "key", "role", "name"] {
        if let Some(value) = seen.value.get(name) {
            entry.insert(name.into(), value.clone());
        }
    }
    for (name, value) in more {
        entry.insert(name.into(), value);
    }
    entry.into()
}

/// The changes from `old` to `new`, and what is left of `old`: components that
/// `new` has neither kept nor replaced.
fn compare<'a>(
    old: &[&'a Seen],
    new: &[&Seen],
    ignored: &BTreeSet<String>,
) -> (Vec<(Kind, Value)>, Vec<&'a Seen>) {
    let before: BTreeMap<_, _> = old.iter().map(|seen| (seen.id, *seen)).collect();
    let now: BTreeSet<_> = new.iter().map(|seen| seen.id).collect();
    // The components that are gone, by a place that only one of them had.
    let mut places: BTreeMap<String, Option<&'a Seen>> = BTreeMap::new();
    for seen in old.iter().filter(|seen| !now.contains(&seen.id)) {
        let shared = places.insert(place(seen), Some(seen)).is_some();
        if shared {
            places.insert(place(seen), None);
        }
    }
    let mut taken: BTreeMap<String, usize> = BTreeMap::new();
    for seen in new.iter().filter(|seen| !before.contains_key(&seen.id)) {
        *taken.entry(place(seen)).or_default() += 1;
    }
    let mut replaced = BTreeSet::new();
    let mut changes = Vec::new();
    for seen in new {
        if let Some(before) = before.get(&seen.id) {
            let fields = differences(before, seen, ignored);
            if !fields.is_empty() {
                let more = [("fields", fields.into())];
                changes.push((Kind::Changed, entry(Kind::Changed, seen, more)));
            }
            continue;
        }
        let place = place(seen);
        let was = places.get(&place).copied().flatten();
        match was.filter(|_| taken.get(&place) == Some(&1)) {
            Some(was) => {
                replaced.insert(was.id);
                let fields = differences(was, seen, ignored).into();
                let more = [("was", was.id.into()), ("fields", fields)];
                changes.push((Kind::Replaced, entry(Kind::Replaced, seen, more)));
            }
            None => {
                let more = [("component", seen.value.clone())];
                changes.push((Kind::Appeared, entry(Kind::Appeared, seen, more)));
            }
        }
    }
    let gone = old.iter().copied();
    let gone = gone.filter(|seen| !now.contains(&seen.id) && !replaced.contains(&seen.id));
    (changes, gone.collect())
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
) -> Result<ToolOutput, ToolError> {
    let limit = inspect::read_limit(&mut arguments)?;
    if let Some(page) = inspect::later_page(session, &mut arguments, limit)? {
        arguments.finish()?;
        return Ok(page);
    }
    let since = arguments
        .number("since")?
        .ok_or_else(|| ToolError::InvalidArguments("`since` is missing".into()))?;
    let mut ignored = Ignored::read(&mut arguments)?;
    arguments.finish()?;
    let baseline = session.kept(since).ok_or(ToolError::ExpiredObservation)?;
    let seeing: &Arc<Seeing> = &baseline.seeing;
    if !baseline.complete {
        return Err(ToolError::IncompleteObservation);
    }

    let reply = inspect::look(session, seeing, deadline)?;
    let mut header = header(session, &reply);
    let (at, seen, matched) = reply.value;
    if seen.len() < matched {
        return Err(ToolError::IncompleteObservation);
    }
    ignored.locate(session, baseline.seen.iter().chain(&seen), deadline)?;
    let counted = |seen: &&Seen| !ignored.covers(seen);
    let old: Vec<_> = baseline.seen.iter().filter(counted).collect();
    let new: Vec<_> = seen.iter().filter(counted).collect();
    let (mut changes, gone) = compare(&old, &new, &ignored.fields);
    if !gone.is_empty() {
        // Whether they are still mounted, wherever that is.
        let reply = deadline.reply(&session.host.inspection.snapshot()?)?;
        let mounted: BTreeMap<u64, &ComponentInspection> = reply
            .value
            .components
            .iter()
            .map(|record| (record.id, record))
            .collect();
        for was in gone {
            changes.push(match mounted.get(&was.id) {
                None => (Kind::Disappeared, entry(Kind::Disappeared, was, [])),
                Some(record) => {
                    let now = seeing.see(record);
                    let fields = differences(was, &now, &ignored.fields).into();
                    let more = [("fields", fields)];
                    let entry = entry(Kind::NoLongerMatches, &now, more);
                    (Kind::NoLongerMatches, entry)
                }
            });
        }
    }

    let mut counts = BTreeMap::new();
    for (kind, _) in &changes {
        *counts.entry(kind.name()).or_insert(0_usize) += 1;
    }
    header.insert("runtime_ms".into(), values::milliseconds(at));
    header.insert("since".into(), since.into());
    header.insert("matched".into(), matched.into());
    header.insert("same".into(), changes.is_empty().into());
    header.insert("counts".into(), json!(counts));
    let observation = Observation {
        id: header["observation"].as_u64().unwrap_or_default(),
        header,
        seeing: seeing.clone(),
        seen,
        complete: true,
        changes: Some(changes.into_iter().map(|(_, entry)| entry).collect()),
    };
    let page = observation.page(0, limit);
    session.keep(Arc::new(observation));
    Ok(page)
}

#[cfg(test)]
mod tests;
