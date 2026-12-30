//! Versions of what is known about a video, and which one everything reads.
//!
//! The first is always the analysis done here, `ANALYSED`: it is worked out from
//! the saved tracks and is never stored as a file. The others are files in the
//! shared JSON format brought in from elsewhere, kept as they were given. One is
//! chosen at a time. While an imported one is chosen the match, who is who, the
//! player positions and so the statistics are all read from that file; with the
//! analysis chosen nothing here changes anything.
//!
//! With more than the analysis to go on there is one more to choose, `ALL`: every
//! version put together, the surest record taken where they differ (`combine`).
//!
//! The choice can be made for the whole match or a step at a time (`STEPS`):
//! the court from one version, the ball from another, and so on. Choosing a
//! version for a step takes what that version found; it doesn't run the steps
//! after it again.
//!
//! A step can also be read as custom, `manual:<version>`: that version with the
//! user's changes to it. A change made while a step is read from a version
//! turns the step to custom on top of that version. The plain version is always
//! as it was found; for the analysis, that is without the user's names and
//! corrections.
//!
//! Keyframes for the ball and players (`keyframes`) are such changes. They are
//! laid over what is shown and measured, and never put into what is found.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vball_core::ball::{BALL_POOL, PLAYER_MODEL};
use vball_core::rules::{Evidence, Rules, decide};
use vball_events::game::{Edit, Game, Rally};
use vball_events::touch::{Action, Player, Side, Touch};
use vball_geometry::Camera;
use vball_geometry::entry::CourtEntry;
use vball_identity::{Example, Person};
use vball_store::Library;

pub use crate::external::External;
use crate::combine::{Parts, Removed, align, combine, compose};
use crate::external::{PersonRow, PlayerRow, RallyRow, Source};
use crate::identify::Summary;
use crate::keyframes::{Key, Keyframes, PersonKeys, put, take};
use crate::manual::{Change, Layer, What, anchors, apply, person_at};

/// The analysis done here, which is always the first version.
pub const ANALYSED: &str = "analysed";

/// Every version put together. Offered once a file has been brought in.
pub const ALL: &str = "all";

/// What `active` says when the steps don't all come from one version.
pub const MIXED: &str = "mixed";

/// Before a version's id: that version with the user's changes to it.
pub const MANUAL: &str = "manual:";

/// Where a step's records come from when it is the analysis without the user's
/// changes, and there are changes to leave out.
const UNTOUCHED: &str = "untouched";

/// The layout of the list of versions. Before 2 the analysis always had the
/// user's changes in it.
const SCHEMA: u32 = 2;

/// The keyframes of one thing, made while its step was read from one version.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Track {
    base: String,
    /// Whose box; `None` for the ball.
    who: Option<Whose>,
    keys: Vec<Key>,
}

impl Track {
    fn step(&self) -> &'static str {
        if self.who.is_some() { "people" } else { "ball" }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Whose {
    /// Their number when the keyframes began, and the state of who is who then.
    person: u16,
    numbered: u64,
    /// Places they were seen, which find them again however they are numbered.
    seen: Vec<Example>,
}

/// The version a choice is made from.
fn base(choice: &str) -> &str {
    choice.strip_prefix(MANUAL).unwrap_or(choice)
}

/// The parts of a match that can each come from a different version.
pub const STEPS: [&str; 5] = ["court", "people", "ball", "rallies", "actions"];

/// The most a person's moment may be from an action and still be that person's.
const NEAR_MS: i64 = 250;

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Stored {
    id: String,
    label: String,
    added_ms: i64,
    /// What it holds, in a line.
    summary: String,
}

#[derive(Serialize, Deserialize, Debug)]
struct Index {
    active: String,
    /// The number the next version brought in will have.
    next: u32,
    versions: Vec<Stored>,
    /// The version each step comes from, kept only while they differ.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    steps: BTreeMap<String, String>,
    /// The user's changes to versions other than the analysis.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    manual: Vec<Layer>,
    /// The steps whose holes are filled in between sightings.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    interpolate: BTreeSet<String>,
    /// Whether players are drawn gliding between sightings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    smooth: bool,
    /// Whether players who aren't seen are placed where they probably are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    predict: bool,
    /// Keyframes, a list for each thing and version they were made on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<Track>,
    #[serde(default)]
    schema: u32,
}

impl Index {
    fn choice(&self, step: &str) -> &str {
        self.steps.get(step).map_or(&self.active, String::as_str)
    }

    /// Sets each step's version, saying it as one choice where they agree.
    fn choose(&mut self, steps: BTreeMap<String, String>) {
        let first = steps.values().next().cloned().unwrap_or_else(|| ANALYSED.into());
        if steps.values().all(|v| *v == first) {
            self.active = first;
            self.steps.clear();
        } else {
            self.active = MIXED.into();
            self.steps = steps;
        }
    }

    fn each_step(&self) -> BTreeMap<String, String> {
        STEPS.iter().map(|&s| (s.to_string(), self.choice(s).to_string())).collect()
    }

    fn knows(&self, version: &str) -> bool {
        match version {
            ANALYSED => true,
            ALL => !self.versions.is_empty(),
            _ => match version.strip_prefix(MANUAL) {
                Some(of) => !of.starts_with(MANUAL) && self.knows(of),
                None => self.versions.iter().any(|v| v.id == version),
            },
        }
    }

    fn layer(&self, step: &str, of: &str) -> Option<&Layer> {
        self.manual.iter().find(|l| l.step == step && l.base == of)
    }

    fn layer_mut(&mut self, step: &str, of: &str) -> &mut Layer {
        let at = self.manual.iter().position(|l| l.step == step && l.base == of);
        let at = at.unwrap_or_else(|| {
            self.manual.push(Layer { step: step.into(), base: of.into(), changes: Vec::new() });
            self.manual.len() - 1
        });
        &mut self.manual[at]
    }

    /// The version a change to a step is to be laid over, or `None` if the step
    /// is read from the analysis, which keeps its own changes.
    fn changes_go_to(&self, step: &str) -> Option<String> {
        Some(base(self.choice(step)).to_string()).filter(|of| of != ANALYSED)
    }

    /// Reads a step from its version with the changes, or without them.
    fn read_as(&mut self, step: &str, choice: String) {
        let mut steps = self.each_step();
        steps.insert(step.to_string(), choice);
        self.choose(steps);
    }

    /// Drops layers that no longer hold anything.
    fn tidy(&mut self) {
        self.manual.retain(|l| !l.changes.is_empty());
    }

    /// Every step as custom on the version `of` it, or on the one it is read
    /// from now.
    fn all_custom(&self, of: Option<&str>) -> BTreeMap<String, String> {
        STEPS
            .iter()
            .map(|&s| {
                let under = of.unwrap_or_else(|| base(self.choice(s)));
                (s.to_string(), format!("{MANUAL}{under}"))
            })
            .collect()
    }
}

impl Default for Index {
    fn default() -> Index {
        Index {
            active: ANALYSED.into(),
            next: 1,
            versions: Vec::new(),
            steps: BTreeMap::new(),
            manual: Vec::new(),
            interpolate: BTreeSet::new(),
            smooth: false,
            predict: false,
            keys: Vec::new(),
            schema: 0,
        }
    }
}

fn index(library: &Library, id: i64) -> Result<Index> {
    let mut index: Index = match library.external_index(id)? {
        Some(text) => serde_json::from_str(&text).context("the list of versions is unreadable")?,
        None => Index::default(),
    };
    // Changes made before there was a custom choice stay on screen: the steps
    // they are in are custom.
    if index.schema < SCHEMA {
        let changed = local_changes(library, id)?;
        let mut steps = index.each_step();
        for (step, choice) in &mut steps {
            if choice == ANALYSED && changed.get(step.as_str()).is_some_and(|&n| n > 0) {
                *choice = format!("{MANUAL}{ANALYSED}");
            }
        }
        index.choose(steps);
        index.schema = SCHEMA;
    }
    Ok(index)
}

fn save(library: &Library, id: i64, index: &Index) -> Result<()> {
    library.save_external_index(id, &serde_json::to_string_pretty(index)?)
}

fn file_of(version: &str) -> String {
    format!("{version}.json")
}

/// One version, as the screen lists them.
#[derive(Serialize, TS, Clone, Debug)]
pub struct VersionInfo {
    pub id: String,
    pub label: String,
    /// `analysed` for the analysis done here, `imported` for a file, `combined`
    /// for all of them together.
    pub source: String,
    #[ts(type = "number")]
    pub added_ms: i64,
    pub summary: String,
    /// The one everything is read from.
    pub active: bool,
    /// What made an imported file, as it says itself.
    pub tool: Option<String>,
    /// For an imported file, how much it has for each step. A step it has
    /// nothing for is left out.
    pub has: BTreeMap<String, String>,
}

/// What a file holds for each step.
fn has(x: &External) -> BTreeMap<String, String> {
    let camera = x.court.as_ref().is_some_and(|c| c.camera.is_some());
    [
        ("court", usize::from(camera), "court"),
        ("people", x.people.len(), "people"),
        ("ball", x.ball.len(), "ball sightings"),
        ("rallies", x.rallies.len(), "rallies"),
        ("actions", x.actions.len(), "actions"),
    ]
    .into_iter()
    .filter(|&(_, n, _)| n > 0)
    .map(|(step, n, what)| (step.to_string(), if step == "court" { "a court".to_string() } else { format!("{n} {what}") }))
    .collect()
}

pub fn list(library: &Library, id: i64) -> Result<Vec<VersionInfo>> {
    let index = index(library, id)?;
    let plain = |id: &str, label: &str, source: &str, summary: String| VersionInfo {
        id: id.into(),
        label: label.into(),
        source: source.into(),
        added_ms: 0,
        summary,
        active: index.active == id,
        tool: None,
        has: BTreeMap::new(),
    };
    let mut out = vec![plain(
        ANALYSED,
        "Local optimised flow",
        "analysed",
        "Worked out on this computer from the video".into(),
    )];
    for v in &index.versions {
        let file = imported(library, id, &v.id)?;
        out.push(VersionInfo {
            added_ms: v.added_ms,
            tool: file.as_ref().and_then(|x| x.tool.clone()),
            has: file.as_ref().map(|x| has(x)).unwrap_or_default(),
            ..plain(&v.id, &v.label, "imported", v.summary.clone())
        });
    }
    if !index.versions.is_empty() {
        out.push(plain(
            ALL,
            "Favour high confidence",
            "combined",
            format!(
                "The local flow and {} imported, together. Where they differ the higher confidence is taken; your corrections always stand",
                index.versions.len()
            ),
        ));
    }
    Ok(out)
}

/// One step of the pipeline and where it comes from, as the screen lists them.
#[derive(Serialize, TS, Clone, Debug)]
pub struct StepInfo {
    pub id: String,
    pub name: String,
    /// The version it comes from.
    pub choice: String,
    /// What the local flow does it with.
    pub local: String,
    /// What favouring high confidence means for it.
    pub surest: String,
    /// How many changes the user has made on top of each version.
    pub custom: BTreeMap<String, u32>,
    /// Whether the analysis can be shown without the user's changes. Where
    /// there are names or corrections it is worked out again for that, which
    /// needs a confirmed court; keyframes are simply left off.
    pub plain: bool,
    /// Whether holes between sightings are filled in; `None` for a step with
    /// nothing to fill.
    pub interpolate: Option<bool>,
    /// Whether players glide between sightings; `None` for every other step.
    pub smooth: Option<bool>,
    /// Whether unseen players are guessed at; `None` for every other step.
    pub predict: Option<bool>,
}

/// A model's name as its authors write it.
fn model(name: &str) -> &str {
    match name {
        "rfdetr-large" => "RF-DETR Large",
        "vballnet-v4c" => "VballNet V4c",
        "vballnet-gridv3" => "VballNet GridV3",
        "ravel-vb-013" => "RAVEL VB-013",
        "wasb" => "WASB",
        other => other,
    }
}

/// How many changes the user has made to the analysis, step by step. The court
/// isn't one: the analysis is built from it.
fn local_changes(library: &Library, id: i64) -> Result<BTreeMap<&'static str, u32>> {
    let edits = crate::events::edits(library, id)?;
    let of_rallies = edits.iter().filter(|e| step_of(e) == "rallies").count();
    Ok([
        ("people", library.notes(id)?.len() as u32),
        ("rallies", of_rallies as u32),
        ("actions", (edits.len() - of_rallies) as u32),
    ]
    .into())
}

/// The step a correction is about.
fn step_of(edit: &Edit) -> &'static str {
    match edit {
        Edit::Rally { .. } | Edit::Span { .. } | Edit::Period { .. } => "rallies",
        Edit::Touch { .. } | Edit::NewTouch { .. } => "actions",
    }
}

pub fn steps(library: &Library, id: i64) -> Result<Vec<StepInfo>> {
    let index = index(library, id)?;
    let changed = local_changes(library, id)?;
    let plain = can_leave_out(library, id)?;
    let people = model(PLAYER_MODEL);
    let ball: Vec<&str> = BALL_POOL.iter().map(|m| model(m)).collect();
    let told = [
        (
            "Court",
            format!("Court lines searched for and confirmed by you (no trained model; {people} finds where people stand)"),
            "Courts carry no confidence: the local one if confirmed, else a file's",
        ),
        (
            "People and teams",
            format!("{people}, 12 times a second; told apart by clothing colour and height (no trained model)"),
            "Names and teams by confidence; everyone's boxes together",
        ),
        (
            "Ball",
            format!("{}, kept where two agree", ball.join(" + ")),
            "Sightings carry no confidence: local where it saw the ball, files fill the gaps",
        ),
        (
            "Rallies and score",
            "Built-in rally finder (a small network); score and sets by the rules".to_string(),
            "The surer account of each stretch of play",
        ),
        (
            "Actions",
            "Rules on the ball's path and who could reach it (no trained model)".to_string(),
            "The surer label for each touch",
        ),
    ];
    Ok(STEPS
        .iter()
        .zip(told)
        .map(|(&step, (name, local, surest))| StepInfo {
            id: step.into(),
            name: name.into(),
            choice: index.choice(step).into(),
            local,
            surest: surest.into(),
            custom: {
                let layered = index.manual.iter().filter(|l| l.step == step).map(|l| (l.base.clone(), l.count() as u32));
                let local = changed.get(step).map(|&n| (ANALYSED.to_string(), n));
                let keyed = index.keys.iter().filter(|t| t.step() == step).map(|t| (t.base.clone(), t.keys.len() as u32));
                let mut counts: BTreeMap<String, u32> = BTreeMap::new();
                for (of, n) in layered.chain(local).chain(keyed).filter(|&(_, n)| n > 0) {
                    *counts.entry(of).or_default() += n;
                }
                counts
            },
            plain: plain || changed.get(step).is_none_or(|&n| n == 0),
            interpolate: FILLED.contains(&step).then(|| index.interpolate.contains(step)),
            smooth: (step == "people").then_some(index.smooth),
            predict: (step == "people").then_some(index.predict),
        })
        .collect())
}

/// The steps that can have their holes filled in.
const FILLED: [&str; 2] = ["people", "ball"];

pub fn interpolating(library: &Library, id: i64, step: &str) -> Result<bool> {
    Ok(index(library, id)?.interpolate.contains(step))
}

/// Whether to glide players between sightings, and to guess at the unseen.
pub fn moving(library: &Library, id: i64) -> Result<(bool, bool)> {
    let index = index(library, id)?;
    Ok((index.smooth, index.predict))
}

/// Turns "smooth" or "predict" on or off for a match.
pub fn set_moving(library: &Library, id: i64, what: &str, on: bool) -> Result<()> {
    let mut index = index(library, id)?;
    match what {
        "smooth" => index.smooth = on,
        "predict" => index.predict = on,
        _ => anyhow::bail!("there is no setting called {what}"),
    }
    save(library, id, &index)
}

pub fn set_interpolation(library: &Library, id: i64, step: &str, on: bool) -> Result<()> {
    anyhow::ensure!(FILLED.contains(&step), "there is nothing to fill in for {step}");
    let mut index = index(library, id)?;
    if on {
        index.interpolate.insert(step.to_string());
    } else {
        index.interpolate.remove(step);
    }
    save(library, id, &index)
}

/// The version each step comes from.
pub fn choices(library: &Library, id: i64) -> Result<BTreeMap<String, String>> {
    Ok(index(library, id)?.each_step())
}

/// Keeps a file as a new version. It isn't chosen: choosing is a separate step.
pub fn add(library: &Library, id: i64, label: &str, text: &str, summary: &str) -> Result<String> {
    let mut index = index(library, id)?;
    let version = format!("import-{}", index.next);
    index.next += 1;
    library.save_external_file(id, &file_of(&version), text)?;
    index.versions.push(Stored {
        id: version.clone(),
        label: label.to_string(),
        added_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
        summary: summary.to_string(),
    });
    save(library, id, &index)?;
    Ok(version)
}

/// Chooses the version everything is read from.
pub fn activate(library: &Library, id: i64, version: &str) -> Result<()> {
    let mut index = index(library, id)?;
    if version != "manual" && !index.knows(version) {
        bail!("there is no version called {version}");
    }
    match version.strip_prefix(MANUAL) {
        Some(of) => {
            let steps = index.all_custom(Some(of));
            index.choose(steps);
        }
        // Custom, each step on top of what it is read from now.
        None if version == "manual" => {
            let steps = index.all_custom(None);
            index.choose(steps);
        }
        None => {
            index.active = version.to_string();
            index.steps.clear();
        }
    }
    save(library, id, &index)
}

/// Chooses the version one step is read from, leaving the others.
pub fn choose_step(library: &Library, id: i64, step: &str, version: &str) -> Result<()> {
    let mut index = index(library, id)?;
    if !STEPS.contains(&step) {
        bail!("there is no step called {step}");
    }
    if !index.knows(version) {
        bail!("there is no version called {version}");
    }
    index.read_as(step, version.to_string());
    save(library, id, &index)
}

/// Deletes a version that was brought in. If it was chosen, the analysis is.
pub fn remove(library: &Library, id: i64, version: &str) -> Result<()> {
    if version == ANALYSED || version == ALL {
        bail!("only a version that was brought in can be deleted");
    }
    let mut index = index(library, id)?;
    // Custom changes are discarded by themselves; the version they were on stays.
    if let Some(of) = version.strip_prefix(MANUAL) {
        index.manual.retain(|l| l.base != of);
        index.keys.retain(|t| t.base != of);
        let mut steps = index.each_step();
        for choice in steps.values_mut().filter(|c| c.as_str() == version) {
            *choice = of.to_string();
        }
        index.choose(steps);
        return save(library, id, &index);
    }
    let changed = local_changes(library, id)?;
    let mut steps = index.each_step();
    index.versions.retain(|v| v.id != version);
    // What was changed in a version goes with it.
    let left = !index.versions.is_empty();
    index.manual.retain(|l| l.base != version && (left || l.base != ALL));
    index.keys.retain(|t| t.base != version && (left || t.base != ALL));
    for (step, choice) in &mut steps {
        if !index.knows(choice) {
            // Back to the analysis, with what was changed in it.
            let custom = changed.get(step.as_str()).is_some_and(|&n| n > 0);
            *choice = if custom { format!("{MANUAL}{ANALYSED}") } else { ANALYSED.into() };
        }
    }
    index.choose(steps);
    library.drop_external_file(id, &file_of(version))?;
    cache().lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| k.2 != version || k.1 != id);
    save(library, id, &index)
}

/// A file as read, with what our own people were when it was put in their terms.
type Cache = Mutex<HashMap<(PathBuf, i64, String), (u64, Arc<External>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The file in use, or `None` while the analysis is. A version's file is never
/// changed once it is kept, so a copy read once stays right.
pub fn active(library: &Library, id: i64) -> Result<Option<Arc<External>>> {
    let index = index(library, id)?;
    let sources = sources(library, id, &index)?;
    let laid = STEPS
        .iter()
        .any(|&s| index.choice(s).strip_prefix(MANUAL).is_some_and(|of| index.layer(s, of).is_some_and(|l| l.count() > 0)));
    let first = sources["court"];
    if laid || sources.values().any(|&s| s != first) {
        return mixed(library, id, &index, &sources).map(Some);
    }
    match first {
        // The analysis as saved, which everything reads for itself.
        ANALYSED => Ok(None),
        ALL => combined(library, id, &index).map(Some),
        UNTOUCHED => plain_local(library, id),
        version => imported(library, id, version),
    }
}

/// Where each step's records come from: a version, the analysis as saved, or
/// the analysis without the user's changes.
fn sources<'a>(library: &Library, id: i64, index: &'a Index) -> Result<BTreeMap<&'static str, &'a str>> {
    let changed = local_changes(library, id)?;
    let possible = can_leave_out(library, id)?;
    Ok(STEPS
        .iter()
        .map(|&s| {
            let choice = index.choice(s);
            let plain = possible && choice == ANALYSED && changed.get(s).is_some_and(|&n| n > 0);
            (s, if plain { UNTOUCHED } else { base(choice) })
        })
        .collect())
}

fn can_leave_out(library: &Library, id: i64) -> Result<bool> {
    Ok(crate::identify::camera(library, id)?.is_some()
        && !library.segments(id)?.is_empty()
        && !crate::identify::unfinished(library, id)?)
}

/// The analysis without the user's changes. Working it out takes some seconds,
/// so it is kept until the tracks or the court change.
fn plain_local(library: &Library, id: i64) -> Result<Option<Arc<External>>> {
    static HELD: OnceLock<Combined> = OnceLock::new();
    let mut held = HELD.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let key = (library.dir().to_path_buf(), id);
    let mut hash = DefaultHasher::new();
    library.court(id)?.hash(&mut hash);
    library.segments(id)?.len().hash(&mut hash);
    library.identity_version(id).hash(&mut hash);
    let stamp = hash.finish();
    if let Some((had, found)) = held.get(&key)
        && *had == stamp
    {
        return Ok(Some(found.clone()));
    }
    // With no court there is only what was saved to show.
    let found = match crate::external::untouched(library, id)? {
        Some(x) => Some(x),
        None => local(library, id)?,
    }
    .map(Arc::new);
    if let Some(x) = &found {
        if held.len() >= 4 {
            held.clear();
        }
        held.insert(key, (stamp, x.clone()));
    }
    Ok(found)
}

/// A file that was brought in, or `None` if it is gone.
fn imported(library: &Library, id: i64, version: &str) -> Result<Option<Arc<External>>> {
    let key = (library.dir().to_path_buf(), id, version.to_string());
    // Naming someone, or working out who is who again, changes the answer.
    let stamp = library.identity_version(id);
    if let Some((had, found)) = cache().lock().unwrap_or_else(|e| e.into_inner()).get(&key)
        && *had == stamp
    {
        return Ok(Some(found.clone()));
    }
    // A file taken away by hand leaves the analysis in use.
    let Some(text) = library.external_file(id, &file_of(version))? else {
        return Ok(None);
    };
    let mut found: External = serde_json::from_str(&text).context("the chosen version is unreadable")?;
    if let Some(ours) = baseline(library, id)? {
        found = align(&ours, &found);
    }
    let found = Arc::new(found);
    let mut held = cache().lock().unwrap_or_else(|e| e.into_inner());
    if held.len() >= 4 {
        held.clear();
    }
    held.insert(key, (stamp, found.clone()));
    Ok(Some(found))
}

/// Who is who as worked out and named here, and where each of them was: what a
/// file's people are matched to. `None` until the video has been analysed.
pub(crate) fn baseline(library: &Library, id: i64) -> Result<Option<External>> {
    let Some(summary) = crate::identify::summary(library, id)? else {
        return Ok(None);
    };
    // Everyone is listed, so that a file's own numbers keep clear of theirs.
    let people = summary
        .people
        .iter()
        .map(|p| PersonRow {
            id: u32::from(p.id),
            name: p.name.clone(),
            team: (p.team != 0).then_some(p.team),
            confidence: None,
            source: None,
        })
        .collect();
    let playing: BTreeSet<u16> = summary
        .people
        .iter()
        .filter(|p| p.name.is_some() || (p.player && p.team != 0))
        .map(|p| p.id)
        .collect();
    let mut players = Vec::new();
    for segment in library.segments(id)? {
        let tracks = library.read_segment(id, segment.n)?;
        let who = library.identity_segment(id, segment.n)?;
        for (i, p) in tracks.people.iter().enumerate() {
            let person = who.get(i).map_or(0, |w| w.0);
            if playing.contains(&person) {
                players.push(PlayerRow {
                    t_ms: tracks.times_ms[p.frame as usize],
                    id: Some(u32::from(person)),
                    bbox: Some([p.x1, p.y1, p.x2, p.y2]),
                    at_m: None,
                    keypoints: None,
                    keypoints_m: None,
                });
            }
        }
    }
    Ok(Some(External { people, players, ..Default::default() }))
}

/// Changes when anything the combined version is made from does, but for the
/// list of versions, which is looked at apart. Not with keyframes, which are
/// laid over it afterwards.
fn made_from(library: &Library, id: i64) -> Result<u64> {
    let mut hash = DefaultHasher::new();
    library.game_saved(id).hash(&mut hash);
    library.identity_version(id).hash(&mut hash);
    library.court(id)?.hash(&mut hash);
    library.segments(id)?.len().hash(&mut hash);
    Ok(hash.finish())
}

type Combined = Mutex<HashMap<(PathBuf, i64), (u64, Arc<External>)>>;

/// Every version put together. Putting the analysis in takes a few seconds, so
/// the answer is kept until something it came from changes, and only one is
/// worked out at a time.
fn combined(library: &Library, id: i64, index: &Index) -> Result<Arc<External>> {
    static HELD: OnceLock<Combined> = OnceLock::new();
    let mut held = HELD.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let key = (library.dir().to_path_buf(), id);
    let stamp = |library: &Library| -> Result<u64> {
        let mut hash = DefaultHasher::new();
        made_from(library, id)?.hash(&mut hash);
        index.versions.iter().for_each(|v| v.id.hash(&mut hash));
        Ok(hash.finish())
    };
    if let Some((had, found)) = held.get(&key)
        && *had == stamp(library)?
    {
        return Ok(found.clone());
    }

    // The analysis first, where there is one, then the newest file first.
    let mut all: Vec<Arc<External>> = Vec::new();
    let mut removed = Removed::default();
    if let Some(ours) = local(library, id)? {
        all.push(Arc::new(ours));
        removed = taken_away(library, id)?;
    }
    for v in index.versions.iter().rev() {
        all.extend(imported(library, id, &v.id)?);
    }
    let versions: Vec<&External> = all.iter().map(Arc::as_ref).collect();
    let found = Arc::new(combine(&versions, &removed));
    if held.len() >= 4 {
        held.clear();
    }
    // Read again: exporting may have saved the match for the first time.
    held.insert(key, (stamp(library)?, found.clone()));
    Ok(found)
}

/// What the local flow has, ready to put with other versions.
fn local(library: &Library, id: i64) -> Result<Option<External>> {
    let mut ours = crate::external::ours(library, id)?;
    // A name here is one the user gave.
    for p in ours.iter_mut().flat_map(|x| &mut x.people).filter(|p| p.name.is_some()) {
        p.source = Some(Source::Manual);
    }
    Ok(ours)
}

/// Each step from the version chosen for it. Kept, like the combined one, until
/// something it came from changes (the choice counts).
fn mixed(library: &Library, id: i64, index: &Index, sources: &BTreeMap<&str, &str>) -> Result<Arc<External>> {
    static HELD: OnceLock<Combined> = OnceLock::new();
    let mut held = HELD.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let key = (library.dir().to_path_buf(), id);
    let stamp = |library: &Library| -> Result<u64> {
        let mut hash = DefaultHasher::new();
        made_from(library, id)?.hash(&mut hash);
        // Not the filling in, which changes nothing that is put together here.
        serde_json::to_string(&(&index.active, &index.steps, &index.manual, &index.versions))?.hash(&mut hash);
        sources.hash(&mut hash);
        Ok(hash.finish())
    };
    if let Some((had, found)) = held.get(&key)
        && *had == stamp(library)?
    {
        return Ok(found.clone());
    }

    // Each version read once, however many steps come from it.
    let mut read: BTreeMap<&str, Arc<External>> = BTreeMap::new();
    for step in STEPS {
        let version = sources[step];
        if read.contains_key(version) {
            continue;
        }
        let found = match version {
            ANALYSED => local(library, id)?.map(Arc::new),
            UNTOUCHED => plain_local(library, id)?,
            ALL => Some(combined(library, id, index)?),
            other => imported(library, id, other)?,
        };
        read.insert(version, found.unwrap_or_default());
    }
    let from = |step: &str| read[sources[step]].as_ref();
    let mut found = compose(&Parts {
        court: from("court"),
        people: from("people"),
        ball: from("ball"),
        rallies: from("rallies"),
        actions: from("actions"),
    });
    // People are put on the chosen court, not the one they came with.
    let video = library.get(id)?.video;
    if let Some(camera) = camera_of(&found, f64::from(video.width), f64::from(video.height)) {
        let other = sources["court"] != sources["people"];
        for p in found.players.iter_mut().filter(|p| other || p.at_m.is_none()) {
            p.at_m = p.bbox.and_then(|b| on_floor(&camera, b)).or(p.at_m.filter(|_| !other));
        }
    }
    // Rallies the user struck out of the analysis stay listed, struck out.
    if sources["rallies"] == ANALYSED
        && let Some(game) = crate::events::saved_tracked(library, id)?
    {
        for r in game.rallies.iter().filter(|r| r.void) {
            let at = found.rallies.partition_point(|x| x.from_ms < r.from_ms);
            found.rallies.insert(
                at,
                RallyRow {
                    from_ms: r.from_ms,
                    to_ms: r.to_ms,
                    served: Some(r.served),
                    won: Some(r.won),
                    confidence: Some(r.won_sure),
                    source: Some(Source::Manual),
                    why: None,
                    sure: Some(r.sure),
                },
            );
            found.voided.push(r.from_ms);
        }
    }
    // What was changed by hand, over the top: the court first, as it moves
    // people, then who they are, which the rest is said in terms of.
    for step in ["court", "people", "rallies", "actions"] {
        if let Some(of) = index.choice(step).strip_prefix(MANUAL)
            && let Some(layer) = index.layer(step, of)
        {
            apply(&mut found, layer, video.width, video.height);
        }
    }
    let found = Arc::new(found);
    if held.len() >= 4 {
        held.clear();
    }
    // Read again: exporting may have saved the match for the first time.
    held.insert(key, (stamp(library)?, found.clone()));
    Ok(found)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Keeps a change in the adjustment of `of`, and reads the step with it.
fn keep(library: &Library, id: i64, mut index: Index, step: &str, of: &str, what: What) -> Result<()> {
    index.layer_mut(step, of).changes.push(Change { made_ms: now_ms(), what });
    index.read_as(step, format!("{MANUAL}{of}"));
    save(library, id, &index)
}

/// Whether a correction would be one to the analysis, which needs its court.
pub fn goes_to_analysis(library: &Library, id: i64, edit: &Edit) -> Result<bool> {
    Ok(index(library, id)?.changes_go_to(step_of(edit)).is_none())
}

/// Whether what would be taken back next is in the analysis.
pub fn takes_back_from_analysis(library: &Library, id: i64) -> Result<bool> {
    let index = index(library, id)?;
    let laid = ["rallies", "actions"]
        .iter()
        .filter_map(|&s| Some(index.layer(s, index.choice(s).strip_prefix(MANUAL)?)?.changes.last()?.made_ms))
        .max();
    let local = newest_local(library, id, &index)?;
    Ok(local.is_some_and(|(_, at)| laid.is_none_or(|made| at > made)))
}

/// Records a correction to a rally or a touch, wherever its step is read from.
/// Returns whether it was one to the analysis, which then has to be put
/// together again.
pub fn correct(library: &Library, id: i64, edit: &Edit) -> Result<bool> {
    let index = index(library, id)?;
    let step = step_of(edit);
    if let Some(of) = index.changes_go_to(step) {
        keep(library, id, index, step, &of, What::Match(edit.clone()))?;
        return Ok(false);
    }
    // When it was made says which to take back first.
    let mut record = serde_json::to_value(edit)?;
    record["made_ms"] = now_ms().into();
    library.add_edit(id, &record.to_string())?;
    mark_custom(library, id, index, step)?;
    Ok(true)
}

/// Turns a step of the analysis to custom, after a change to it.
fn mark_custom(library: &Library, id: i64, mut index: Index, step: &str) -> Result<()> {
    index.read_as(step, format!("{MANUAL}{ANALYSED}"));
    save(library, id, &index)
}

/// Whether the step is read with the changes kept in the analysis.
fn shows_local_changes(index: &Index, step: &str) -> bool {
    index.choice(step).strip_prefix(MANUAL) == Some(ANALYSED)
}

/// The newest correction to the analysis that shows as things are read now: how
/// many newer ones don't, and when it was made.
fn newest_local(library: &Library, id: i64, index: &Index) -> Result<Option<(usize, i64)>> {
    for (newer, text) in library.edits(id)?.iter().rev().enumerate() {
        let record: serde_json::Value = serde_json::from_str(text).context("a saved correction is unreadable")?;
        let made = record["made_ms"].as_i64().unwrap_or(0);
        let edit: Edit = serde_json::from_value(record).context("a saved correction is unreadable")?;
        if shows_local_changes(index, step_of(&edit)) {
            return Ok(Some((newer, made)));
        }
    }
    Ok(None)
}

/// Corrections to rallies and touches that can be taken back, as things are read
/// now.
pub fn undoable(library: &Library, id: i64) -> Result<usize> {
    let index = index(library, id)?;
    let edits = crate::events::edits(library, id)?;
    let local = edits.iter().filter(|e| shows_local_changes(&index, step_of(e))).count();
    let laid: usize = ["rallies", "actions"]
        .iter()
        .filter_map(|&s| index.layer(s, index.choice(s).strip_prefix(MANUAL)?))
        .map(Layer::count)
        .sum();
    Ok(local + laid)
}

/// Takes back the newest correction there is to take back. Returns whether it
/// was one to the analysis.
pub fn take_back(library: &Library, id: i64) -> Result<bool> {
    let mut index = index(library, id)?;
    let laid = ["rallies", "actions"]
        .iter()
        .filter_map(|&s| {
            let of = index.choice(s).strip_prefix(MANUAL)?.to_string();
            let made = index.layer(s, &of)?.changes.last()?.made_ms;
            Some((made, s, of))
        })
        .max_by_key(|&(made, ..)| made);
    let local = newest_local(library, id, &index)?;
    if let Some((made, step, of)) = laid
        && local.is_none_or(|(_, at)| made >= at)
    {
        index.layer_mut(step, &of).changes.pop();
        index.tidy();
        save(library, id, &index)?;
        return Ok(false);
    }
    match local {
        Some((newer, _)) => library.undo_edit(id, newer),
        None => Ok(false),
    }
}

/// Whether a step is read from the analysis as it is saved, with the user's
/// changes if it has any, rather than from what `active` gives. For people, that
/// is also under the analysis's own numbering of them.
pub fn is_own(library: &Library, id: i64, step: &str) -> Result<bool> {
    let index = index(library, id)?;
    Ok(sources(library, id, &index)?[step] == ANALYSED)
}

/// The numbers under which the people on screen are known where a change to
/// them is kept. They differ only when the analysis is shown without the user's
/// changes, which puts people together differently. Ask before changing any.
pub fn own_numbers(library: &Library, id: i64, people: &[u16]) -> Result<Vec<u16>> {
    let index = index(library, id)?;
    if sources(library, id, &index)?["people"] != UNTOUCHED {
        return Ok(people.to_vec());
    }
    let shown = active(library, id)?.context("the chosen version is gone")?;
    people
        .iter()
        .map(|&p| Ok(crate::identify::saved_person_at(library, id, &anchors(&shown, u32::from(p)))?.unwrap_or(p)))
        .collect()
}

/// Records what the user says about one person: what they are called and whether
/// they play. Saying neither takes back what was said. `person` is as
/// `own_numbers` gives it. Returns whether it was said of the analysis, which
/// then has to be put together again.
pub fn say_about(library: &mut Library, id: i64, person: u16, name: Option<&str>, playing: Option<bool>, team: Option<u8>) -> Result<bool> {
    let mut index = index(library, id)?;
    let Some(of) = index.changes_go_to("people") else {
        crate::identify::say_about(library, id, person, name, playing, team)?;
        mark_custom(library, id, index, "people")?;
        return Ok(true);
    };
    let shown = active(library, id)?.context("the chosen version is gone")?;
    let person = u32::from(person);
    let name = name.map(str::trim);
    if name == Some("") || (name.is_none() && playing.is_none() && team.is_none()) {
        let changes = &mut index.layer_mut("people", &of).changes;
        let had = changes.len();
        changes.retain(|c| match &c.what {
            // Clearing a name leaves the team someone was moved to.
            What::Person { anchors, name: said, team: moved, .. } => (name == Some("") && said.is_none() && moved.is_some()) || person_at(&shown, anchors) != Some(person),
            _ => true,
        });
        // With nothing of the user's to take back, the name is the version's
        // own, and clearing it is itself a change.
        let theirs = had == changes.len() && name == Some("") && shown.people.iter().any(|p| p.id == person && p.name.is_some());
        if !theirs {
            index.tidy();
            save(library, id, &index)?;
            return Ok(false);
        }
    }
    let what = What::Person { anchors: anchors(&shown, person), name: name.map(Into::into), playing, team };
    keep(library, id, index, "people", &of, what)?;
    Ok(false)
}

/// The number someone's keyframes are for, as who is who now stands.
fn number_of(library: &Library, id: i64, index: &Index, of: &str, who: &Whose) -> Result<u16> {
    let numbered = library.identity_version(id);
    if who.numbered == numbered || who.seen.is_empty() {
        return Ok(who.person);
    }
    static HELD: OnceLock<Mutex<HashMap<(PathBuf, i64, u64), u16>>> = OnceLock::new();
    let mut hash = DefaultHasher::new();
    (of, numbered, serde_json::to_string(&who.seen)?).hash(&mut hash);
    let key = (library.dir().to_path_buf(), id, hash.finish());
    let held = HELD.get_or_init(Default::default);
    if let Some(&person) = held.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(person);
    }
    let found = match of {
        // Being analysed again, so nobody has a number yet.
        ANALYSED if numbered == 0 => None,
        ANALYSED => crate::identify::saved_person_at(library, id, &who.seen)?,
        ALL => person_at(combined(library, id, index)?.as_ref(), &who.seen).map(person_of),
        version => imported(library, id, version)?.and_then(|x| person_at(&x, &who.seen)).map(person_of),
    };
    let person = found.unwrap_or(who.person);
    held.lock().unwrap_or_else(|e| e.into_inner()).insert(key, person);
    Ok(person)
}

/// Where someone's keyframes, or the ball's, are in the list, on the version `of`.
fn track_of(library: &Library, id: i64, index: &Index, of: &str, person: Option<u16>) -> Result<Option<usize>> {
    for (i, t) in index.keys.iter().enumerate().filter(|(_, t)| t.base == of) {
        match (&t.who, person) {
            (None, None) => return Ok(Some(i)),
            (Some(who), Some(p)) if number_of(library, id, index, of, who)? == p => return Ok(Some(i)),
            _ => {}
        }
    }
    Ok(None)
}

/// The keyframes in use: those made on the version a step is read from, while it
/// is read as custom.
pub fn keyframes(library: &Library, id: i64) -> Result<Keyframes> {
    let index = index(library, id)?;
    let mut out = Keyframes::default();
    for track in &index.keys {
        if index.choice(track.step()).strip_prefix(MANUAL) != Some(track.base.as_str()) {
            continue;
        }
        let Some(who) = &track.who else {
            out.ball = track.keys.clone();
            continue;
        };
        let person = number_of(library, id, &index, &track.base, who)?;
        // Two who were once taken for different people may now be one.
        match out.people.iter_mut().find(|p| p.person == person) {
            Some(p) => track.keys.iter().for_each(|k| put(&mut p.keys, k.clone())),
            None => out.people.push(PersonKeys { person, keys: track.keys.clone() }),
        }
    }
    Ok(out)
}

/// The step and the number a keyframe is kept under, for the ball or for a
/// player by the number they are shown under.
fn keyed(library: &Library, id: i64, person: Option<u16>) -> Result<(&'static str, Option<u16>)> {
    Ok(match person {
        // They differ when the analysis is shown without the user's changes.
        Some(p) => ("people", Some(own_numbers(library, id, &[p])?[0])),
        None => ("ball", None),
    })
}

/// Sets a keyframe, in place of any at the same picture, and reads the step
/// with it.
pub fn set_key(library: &Library, id: i64, person: Option<u16>, key: Key) -> Result<()> {
    let places = if person.is_some() { 4 } else { 2 };
    anyhow::ensure!(key.at.len() == places && key.at.iter().all(|v| v.is_finite()), "that isn't a place in the picture");
    let (step, person) = keyed(library, id, person)?;
    let mut index = index(library, id)?;
    let of = base(index.choice(step)).to_string();
    match track_of(library, id, &index, &of, person)? {
        Some(at) => put(&mut index.keys[at].keys, key),
        None => {
            let who = match person {
                Some(person) => Some(Whose {
                    person,
                    numbered: library.identity_version(id),
                    seen: match of.as_str() {
                        ANALYSED => crate::identify::places_of(library, id, person)?,
                        ALL => anchors(combined(library, id, &index)?.as_ref(), u32::from(person)),
                        version => imported(library, id, version)?.map(|x| anchors(&x, u32::from(person))).unwrap_or_default(),
                    },
                }),
                None => None,
            };
            index.keys.push(Track { base: of.clone(), who, keys: vec![key] });
        }
    }
    index.read_as(step, format!("{MANUAL}{of}"));
    save(library, id, &index)
}

/// Removes the keyframe at a picture, or with no time all of them.
pub fn remove_key(library: &Library, id: i64, person: Option<u16>, t_ms: Option<i64>) -> Result<()> {
    let (step, person) = keyed(library, id, person)?;
    let mut index = index(library, id)?;
    let of = base(index.choice(step)).to_string();
    let Some(at) = track_of(library, id, &index, &of, person)? else {
        return Ok(());
    };
    match t_ms {
        Some(t) => take(&mut index.keys[at].keys, t),
        None => index.keys[at].keys.clear(),
    }
    index.keys.retain(|t| !t.keys.is_empty());
    save(library, id, &index)
}

/// The times of a video's pictures.
pub fn picture_times(library: &Library, id: i64) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    for segment in library.segments(id)? {
        out.extend(library.read_segment(id, segment.n)?.times_ms);
    }
    Ok(out)
}

/// A version with the keyframes in use laid over it, as it is saved to a file.
pub fn with_keyframes(library: &Library, id: i64, mut x: External) -> Result<External> {
    let keys = keyframes(library, id)?;
    if !keys.is_empty() {
        let video = library.get(id)?.video;
        let camera = match camera_of(&x, video.width.into(), video.height.into()) {
            Some(camera) => Some(camera),
            None => crate::identify::camera(library, id)?,
        };
        keys.over_match(&mut x, &picture_times(library, id)?, camera.as_ref());
    }
    Ok(x)
}

/// What the court screen starts from while the court is read from a version
/// other than the analysis: what was last placed on it here, or else its own
/// points. `None` if the analysis is where the court is read from.
pub fn court_to_adjust(library: &Library, id: i64) -> Result<Option<Option<CourtEntry>>> {
    let index = index(library, id)?;
    let Some(of) = index.changes_go_to("court") else {
        return Ok(None);
    };
    if let Some(entry) = index.layer("court", &of).and_then(Layer::draft) {
        return Ok(Some(Some(entry.clone())));
    }
    let label = index.versions.iter().find(|v| v.id == of).map_or("the chosen version", |v| &v.label);
    let theirs = active(library, id)?.and_then(|x| {
        let court = x.court.as_ref()?;
        // Fractions of the picture, so they hold for a picture of any size.
        let points: BTreeMap<String, [f64; 2]> = court
            .points
            .iter()
            .filter(|(name, _)| vball_core::court::landmark(name).is_some())
            .map(|(name, at)| (name.clone(), *at))
            .collect();
        (!points.is_empty()).then(|| CourtEntry {
            points,
            net_height: court.net_height_m.unwrap_or(vball_core::court::NET_HEIGHT_MEN),
            placed_by: format!("{}: check it", label.replace(".vball-external-2", "")),
            confirmed: false,
            fit: None,
        })
    });
    Ok(Some(theirs))
}

/// Keeps a court placed while it is read from a version other than the
/// analysis. The step reads it once it is confirmed. Returns false if the
/// analysis is where it belongs.
pub fn adjust_court(library: &Library, id: i64, entry: &CourtEntry) -> Result<bool> {
    let mut index = index(library, id)?;
    let Some(of) = index.changes_go_to("court") else {
        return Ok(false);
    };
    let layer = index.layer_mut("court", &of);
    // Only the confirmed one in use and the one being placed are kept.
    let held = (!entry.confirmed).then(|| layer.court().cloned()).flatten();
    layer.changes = held
        .into_iter()
        .chain([entry.clone()])
        .map(|e| Change { made_ms: now_ms(), what: What::Court(e) })
        .collect();
    if entry.confirmed {
        index.read_as("court", format!("{MANUAL}{of}"));
    }
    save(library, id, &index)?;
    Ok(true)
}

/// Where the feet of a box are on the court, in metres.
fn on_floor(camera: &Camera, bbox: [f32; 4]) -> Option<[f32; 2]> {
    let foot = [
        f64::from(bbox[0] + bbox[2]) / 2.0 * camera.width,
        f64::from(bbox[3]) * camera.height,
    ];
    camera.floor_point(foot).map(|[x, y]| [x as f32, y as f32])
}

/// A version's ball and boxes placed on the pictures of one segment, to draw
/// over the video.
#[derive(Debug, Default, PartialEq)]
pub struct Seen {
    /// The picture's number, `x`, `y`, and whether it was filled in across a
    /// gap longer than the version usually leaves.
    pub balls: Vec<(usize, f32, f32, bool)>,
    /// The picture's number, the box and the person or 0.
    pub boxes: Vec<(usize, [f32; 4], u16)>,
    /// How long a box stays up: a file may look for people less often than the
    /// local flow does.
    pub box_hold_ms: u32,
}

/// The usual time from one of a version's pictures to its next.
fn usual_gap(times: impl Iterator<Item = i64>) -> i64 {
    let mut gaps = Vec::new();
    let mut before = None;
    for t in times {
        if let Some(had) = before
            && t > had
        {
            gaps.push(t - had);
        }
        before = Some(t);
    }
    gaps.sort_unstable();
    gaps.get(gaps.len() / 2).copied().unwrap_or(0)
}

/// What `x` saw at the pictures taken at `times`. A record with no picture
/// within 40 ms of it is left out. The ball is filled in between sightings up to
/// `FILL_MS` apart, as files often look at fewer pictures than the video has.
pub fn seen_at(x: &External, times: &[i64]) -> Seen {
    const NEAR: i64 = 40;
    const FILL_MS: i64 = 200;
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
        return Seen::default();
    };
    let picture = |t: i64| {
        let i = times.partition_point(|&at| at < t);
        [i.checked_sub(1), (i < times.len()).then_some(i)]
            .into_iter()
            .flatten()
            .min_by_key(|&i| (times[i] - t).abs())
            .filter(|&i| (times[i] - t).abs() <= NEAR)
    };
    let usual = usual_gap(x.ball.iter().map(|b| b.t_ms));
    let from = x.ball.partition_point(|b| b.t_ms < first - NEAR);
    let mut balls: Vec<(usize, f32, f32, bool)> = Vec::new();
    let mut before: Option<(usize, i64, f32, f32)> = None;
    for b in x.ball[from..].iter().take_while(|b| b.t_ms <= last + NEAR) {
        let Some(i) = picture(b.t_ms) else { continue };
        if balls.last().is_some_and(|had| had.0 == i) {
            continue;
        }
        if let Some((from, at_ms, x0, y0)) = before
            && b.t_ms - at_ms <= FILL_MS
        {
            let filled = (b.t_ms - at_ms) * 2 > usual * 3;
            for between in from + 1..i {
                let along = (times[between] - times[from]) as f32 / (times[i] - times[from]).max(1) as f32;
                balls.push((between, x0 + (b.x - x0) * along, y0 + (b.y - y0) * along, filled));
            }
        }
        balls.push((i, b.x, b.y, false));
        before = Some((i, b.t_ms, b.x, b.y));
    }
    let from = x.players.partition_point(|p| p.t_ms < first - NEAR);
    let boxes = x.players[from..]
        .iter()
        .take_while(|p| p.t_ms <= last + NEAR)
        .filter_map(|p| Some((picture(p.t_ms)?, p.bbox?, p.id.map_or(0, person_of))))
        .collect();
    let box_hold_ms = (usual_gap(x.players.iter().map(|p| p.t_ms)) + 20).clamp(100, 1000) as u32;
    Seen { balls, boxes, box_hold_ms }
}

/// What the user has deleted from the analysis, which no other version brings back.
fn taken_away(library: &Library, id: i64) -> Result<Removed> {
    let rallies = crate::events::saved_tracked(library, id)?
        .map(|g| g.rallies.iter().filter(|r| r.void).map(|r| (r.from_ms, r.to_ms)).collect())
        .unwrap_or_default();
    let touches = crate::events::edits(library, id)?
        .into_iter()
        .filter_map(|e| match e {
            Edit::Touch { at_ms, gone: Some(true), .. } => Some(at_ms),
            _ => None,
        })
        .collect();
    let mut not_playing = Vec::new();
    for note in library.notes(id)?.into_iter().filter(|n| n.player == Some(false)) {
        let seen: Vec<Example> = serde_json::from_str(&note.anchors).context("a saved note is unreadable")?;
        not_playing.extend(seen.into_iter().map(|e| (e.t_ms, e.bbox)));
    }
    Ok(Removed { rallies, touches, not_playing })
}

/// Where a person stood nearest `t_ms`.
fn stood(x: &External, t_ms: i64, person: u32) -> Option<[f32; 2]> {
    let from = x.players.partition_point(|p| p.t_ms < t_ms - NEAR_MS);
    x.players[from..]
        .iter()
        .take_while(|p| p.t_ms <= t_ms + NEAR_MS)
        .filter(|p| p.id == Some(person))
        .filter_map(|p| Some((p.t_ms, p.at_m?)))
        .min_by_key(|&(t, _)| (t - t_ms).abs())
        .map(|(_, at)| at)
}

pub(crate) fn person_of(id: u32) -> u16 {
    u16::try_from(id).unwrap_or(0)
}

/// Gives each touch with no place of its own the side the order of play implies.
/// A serve, attack or block sends the ball to the other side; a reception, dig or
/// set keeps it on the same one. Known sides are kept as they are.
fn fill_sides(touches: &mut [Touch]) {
    let sends_over = |a: Action| matches!(a, Action::Serve | Action::Attack | Action::Block);
    // Forward from what is known, then backward for any at the start.
    for i in 1..touches.len() {
        if touches[i].side.is_none()
            && let Some(before) = touches[i - 1].side
        {
            touches[i].side = Some(if sends_over(touches[i - 1].action) { before.other() } else { before });
        }
    }
    for i in (0..touches.len().saturating_sub(1)).rev() {
        if touches[i].side.is_none()
            && let Some(after) = touches[i + 1].side
        {
            touches[i].side = Some(if sends_over(touches[i].action) { after.other() } else { after });
        }
    }
}

/// The match a file describes: its rallies, who served and won, the set, score
/// and rotation, and the touches. How sure the file was of each is kept, and a
/// rally it says was made by hand counts as checked.
pub fn game_of(x: &External) -> Game {
    let team_of: HashMap<u32, u8> = x.people.iter().filter_map(|p| Some((p.id, p.team?))).collect();
    let ones = |t: Option<u8>| t.filter(|t| (1..=2).contains(t));
    let evidence: Vec<Evidence> = x
        .rallies
        .iter()
        .map(|r| Evidence {
            team_one_served: None,
            served: ones(r.served),
            won: ones(r.won),
            ended_well_for: None,
            void: x.voided.contains(&r.from_ms),
        })
        .collect();
    let decided = decide(&evidence, &Rules::default());
    let rallies = x
        .rallies
        .iter()
        .zip(decided)
        .map(|(r, d)| {
            let first = x.actions.partition_point(|a| a.t_ms < r.from_ms);
            let mut touches: Vec<Touch> = Vec::new();
            for a in x.actions[first..].iter().take_while(|a| a.t_ms < r.to_ms) {
                let at = a.player.and_then(|p| stood(x, a.t_ms, p));
                let near_ball = {
                    let i = x.ball.partition_point(|b| b.t_ms < a.t_ms);
                    [i.checked_sub(1), Some(i)]
                        .into_iter()
                        .flatten()
                        .filter_map(|i| x.ball.get(i))
                        .min_by_key(|b| (b.t_ms - a.t_ms).abs())
                        .filter(|b| (b.t_ms - a.t_ms).abs() <= 200)
                };
                touches.push(Touch {
                    t_ms: a.t_ms,
                    x: near_ball.map_or(0.5, |b| b.x),
                    y: near_ball.map_or(0.5, |b| b.y),
                    person: a.player.map_or(0, person_of),
                    side: at.map(|at| if at[1] < 9.0 { Side::Near } else { Side::Far }),
                    from: at,
                    action: a.done(),
                    sure: a.confidence.unwrap_or(1.0),
                    flight: None,
                    reach: [None, None],
                    depth: [None, None],
                    serving: false,
                });
            }
            fill_sides(&mut touches);
            // Which team mostly stood at the near end through the rally.
            let mut near = [0u32; 2];
            let seen = x.players.partition_point(|p| p.t_ms < r.from_ms);
            for p in x.players[seen..].iter().take_while(|p| p.t_ms < r.to_ms) {
                if let (Some(team @ 1..=2), Some(at)) = (p.id.and_then(|i| team_of.get(&i).copied()), p.at_m) {
                    near[usize::from((at[1] < 9.0) == (team == 1))] += 1;
                }
            }
            let near_team = match near[1].cmp(&near[0]) {
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Less => 2,
                std::cmp::Ordering::Equal => 0,
            };
            let serve = touches.iter().find(|t| t.action == Action::Serve);
            Rally {
                from_ms: r.from_ms,
                to_ms: r.to_ms,
                sure: r.sure.or(r.confidence).unwrap_or(1.0),
                void: x.voided.contains(&r.from_ms),
                served: d.served,
                won: d.won,
                won_sure: r.confidence.unwrap_or(d.sure),
                set: d.set,
                score: d.score,
                rotation: d.rotation,
                server: serve.map_or(0, |t| t.person),
                near_team,
                near_serve: match serve.and_then(|t| t.side) {
                    Some(Side::Near) => 1.0,
                    Some(Side::Far) => 0.0,
                    None => 0.5,
                },
                checked: r.source == Some(Source::Manual),
                touches,
                why: r.why.unwrap_or_default(),
                why_sure: r.why.is_some(),
                why_said: r.why.is_some(),
            }
        })
        .collect::<Vec<_>>();
    let mut game = Game { rallies, ..Game::default() };
    vball_events::why::explain(&mut game.rallies);
    game
}

/// Everyone near the court, picture by picture, as the statistics and the replay
/// read them. A row with no place on the court is placed by its feet if the
/// camera is known, and left out if not.
pub fn players_of(x: &External, camera: Option<&Camera>) -> Vec<Player> {
    x.players
        .iter()
        .filter_map(|p| {
            let bbox = p.bbox?;
            let at = match p.at_m {
                Some(at) => at,
                None => {
                    let c = camera?;
                    let foot = [
                        f64::from(bbox[0] + bbox[2]) / 2.0 * c.width,
                        f64::from(bbox[3]) * c.height,
                    ];
                    let [x, y] = c.floor_point(foot)?;
                    [x as f32, y as f32]
                }
            };
            ((-3.0..12.0).contains(&at[0]) && (-6.0..24.0).contains(&at[1])).then(|| Player {
                t_ms: p.t_ms,
                bbox,
                person: p.id.map_or(0, person_of),
                at,
            })
        })
        .collect()
}

/// Who is who, as the file says. Everyone in a file is a player; someone with no
/// team is listed but not counted as playing.
pub fn summary_of(x: &External) -> Summary {
    let mut seconds: BTreeMap<u32, BTreeSet<i64>> = BTreeMap::new();
    for p in &x.players {
        if let Some(id) = p.id {
            seconds.entry(id).or_default().insert(p.t_ms / 1000);
        }
    }
    Summary {
        people: x
            .people
            .iter()
            .map(|p| Person {
                id: person_of(p.id),
                name: p.name.clone().filter(|n| !n.trim().is_empty()),
                seconds: seconds.get(&p.id).map_or(0, BTreeSet::len) as f32,
                on_court: 1.0,
                player: p.team.is_some(),
                team: p.team.unwrap_or(0),
                examples: {
                    let all = anchors(x, p.id);
                    let step = all.len().div_ceil(3).max(1);
                    all.into_iter().step_by(step).collect()
                },
            })
            .collect(),
    }
}

/// The camera a file gives, for a picture of the size given.
pub fn camera_of(x: &External, width: f64, height: f64) -> Option<Camera> {
    let c = x.court.as_ref()?.camera.as_ref()?;
    let (width, height) = x.picture.as_ref().map_or((width, height), |p| (f64::from(p.width), f64::from(p.height)));
    Some(Camera {
        rotation: c.rotation,
        translation: c.translation,
        focal_px: c.focal_px,
        k1: 0.0,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::{ActionRow, Move, PersonRow, PlayerRow};

    fn act(t_ms: i64, action: Move, player: Option<u32>) -> ActionRow {
        ActionRow { t_ms, action, player, confidence: None, source: None, free: false }
    }

    fn person(id: u32, name: Option<&str>, team: Option<u8>) -> PersonRow {
        PersonRow { id, name: name.map(Into::into), team, confidence: None, source: None }
    }

    fn rally(from_ms: i64, to_ms: i64, served: u8, won: u8) -> RallyRow {
        RallyRow { from_ms, to_ms, served: Some(served), won: Some(won), confidence: None, source: None, why: None, sure: None }
    }

    fn row(t_ms: i64, id: u32, at: [f32; 2]) -> PlayerRow {
        PlayerRow {
            t_ms,
            id: Some(id),
            bbox: Some([0.4, 0.4, 0.45, 0.6]),
            at_m: Some(at),
            keypoints: None,
            keypoints_m: None,
        }
    }

    /// Two rallies; team 1 (person 1) stands at the near end throughout.
    fn file() -> External {
        let mut x = External {
            format: crate::external::FORMAT.into(),
            people: vec![person(1, Some("Ana"), Some(1)), person(2, None, Some(2)), person(3, None, None)],
            rallies: vec![rally(1000, 9000, 1, 1), rally(11_000, 19_000, 1, 2)],
            actions: vec![
                act(1500, Move::Serve, Some(1)),
                act(3000, Move::Receive, Some(2)),
                act(4000, Move::Set, Some(2)),
                act(5000, Move::Attack, Some(2)),
                act(6000, Move::Dig, Some(1)),
                act(11_500, Move::Serve, Some(1)),
                act(30_000, Move::Block, None),
            ],
            ..Default::default()
        };
        for t in (0..20_000).step_by(100) {
            x.players.push(row(t, 1, [4.5, 3.0]));
            x.players.push(row(t, 2, [4.5, 15.0]));
        }
        x
    }

    #[test]
    fn a_file_becomes_a_match_with_a_score_and_sets() {
        let g = game_of(&file());
        assert_eq!(g.rallies.len(), 2);
        assert_eq!((g.rallies[0].served, g.rallies[0].won, g.rallies[0].score), (1, 1, [1, 0]));
        assert_eq!((g.rallies[1].won, g.rallies[1].score), (2, [1, 1]));
        assert!(g.rallies.iter().all(|r| r.set == 1));
        // Team 1 stands at the near end.
        assert_eq!(g.rallies[0].near_team, 1);
    }

    #[test]
    fn free_balls_and_doubtful_rallies_stay_so_beside_another_version() {
        let mut x = file();
        x.actions[3].set(Action::FreeBall);
        (x.rallies[0].sure, x.rallies[0].confidence) = (Some(0.4), Some(0.9));
        let told = |x: &External| {
            let r = &game_of(x).rallies[0];
            (r.touches[3].action, r.sure, r.won_sure)
        };
        assert_eq!(told(&x), (Action::FreeBall, 0.4, 0.9));
        // A file holds an attack and one figure for the rally.
        let read: External = serde_json::from_str(&serde_json::to_string(&x).unwrap()).unwrap();
        assert_eq!(told(&read), (Action::Attack, 0.9, 0.9));
    }

    #[test]
    fn touches_keep_their_actions_and_players_and_are_placed() {
        let g = game_of(&file());
        let first = &g.rallies[0].touches;
        let kinds: Vec<_> = first.iter().map(|t| t.action).collect();
        // Each action comes through as itself.
        assert_eq!(kinds, [Action::Serve, Action::Reception, Action::Set, Action::Attack, Action::Dig]);
        assert_eq!(first[0].person, 1);
        assert_eq!(first[0].side, Some(Side::Near));
        assert_eq!(first[1].side, Some(Side::Far));
        assert_eq!(first[1].from, Some([4.5, 15.0]));
        assert_eq!(g.rallies[0].server, 1);
        assert_eq!(g.rallies[0].near_serve, 1.0);
        // An action outside every rally is left out.
        assert_eq!(g.rallies.iter().map(|r| r.touches.len()).sum::<usize>(), 6);
    }

    #[test]
    fn a_touch_with_nobody_named_takes_its_side_from_the_order_of_play() {
        let mut x = file();
        // Nobody is named for the set and the spike; the receive before them is on the far side.
        x.actions[2].player = None;
        x.actions[3].player = None;
        let kinds = game_of(&x).rallies[0].touches.iter().map(|t| t.side).collect::<Vec<_>>();
        use Side::*;
        // serve (near), reception (far), set (far), attack (far), dig (near)
        assert_eq!(kinds, [Some(Near), Some(Far), Some(Far), Some(Far), Some(Near)]);
        // And a touch at the very start is placed from the one after it.
        let mut x = file();
        x.actions[0].player = None;
        assert_eq!(game_of(&x).rallies[0].touches[0].side, Some(Near));
    }

    #[test]
    fn people_and_positions_come_from_the_file() {
        let x = file();
        let who = summary_of(&x).people;
        assert_eq!(who.len(), 3);
        assert_eq!((who[0].name.as_deref(), who[0].team, who[0].player), (Some("Ana"), 1, true));
        // Someone with no team is listed but isn't playing.
        assert_eq!((who[2].team, who[2].player), (0, false));
        assert_eq!(who[0].seconds, 20.0);
        let placed = players_of(&x, None);
        assert_eq!(placed.len(), x.players.len());
        assert_eq!(placed[0].person, 1);
    }

    #[test]
    fn steps_are_chosen_one_at_a_time_and_said_as_one_when_they_agree() {
        let mut index = Index::default();
        let stored = Stored { id: "import-1".into(), label: "theirs".into(), added_ms: 0, summary: String::new() };
        index.versions.push(stored);
        let mut steps = index.each_step();
        steps.insert("ball".into(), "import-1".into());
        index.choose(steps);
        assert_eq!((index.active.as_str(), index.choice("ball"), index.choice("court")), (MIXED, "import-1", ANALYSED));
        let mut steps = index.each_step();
        steps.insert("ball".into(), ANALYSED.into());
        index.choose(steps);
        assert_eq!(index.active, ANALYSED);
        assert!(index.steps.is_empty());
    }

    #[test]
    fn what_a_version_saw_is_put_on_the_nearest_picture() {
        let ball = |t_ms, x| crate::external::BallSeen { t_ms, x, y: 0.5, pos_m: None };
        let mut x = file();
        x.ball = vec![ball(1000, 0.1), ball(1100, 0.3), ball(1150, 0.9)];
        let seen = seen_at(&x, &[1000, 1050, 1100, 1200]);
        // Filled in between the two sightings; the one 50 ms from any picture is left out.
        assert_eq!(seen.balls.iter().map(|b| (b.0, b.3)).collect::<Vec<_>>(), [(0, false), (1, false), (2, false)]);
        assert!((seen.balls[1].1 - 0.2).abs() < 1e-6);
        // Two people in each of the three pictures their rows fall on.
        assert_eq!(seen.boxes.iter().map(|b| (b.0, b.2)).collect::<Vec<_>>(), [(0, 1), (0, 2), (2, 1), (2, 2), (3, 1), (3, 2)]);
        // The file looks every 100 ms.
        assert_eq!(seen.box_hold_ms, 120);
    }

    #[test]
    fn a_change_to_an_imported_version_is_an_adjustment_that_leaves_it_as_it_was() {
        let dir = std::env::temp_dir().join(format!("vball-manual-{}-{}", std::process::id(), now_ms()));
        let mut library = Library::open(&dir).unwrap();
        let video = vball_store::NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = library.add(&dir.join("match.mp4"), &video).unwrap();
        let mut theirs = file();
        // Two people in two places.
        for p in theirs.players.iter_mut().filter(|p| p.id == Some(2)) {
            p.bbox = Some([0.7, 0.4, 0.75, 0.6]);
        }
        theirs.tool = Some("Some Model 2 (and its detectors)".into());
        let one = add(&library, id, "theirs", &serde_json::to_string(&theirs).unwrap(), "").unwrap();
        activate(&library, id, &one).unwrap();
        let shown = |library: &Library| game_of(&active(library, id).unwrap().unwrap());
        let winner = |won| Edit::Rally { at_ms: 2000, served: None, won: Some(won), void: None, why: None };

        assert!(!correct(&library, id, &winner(2)).unwrap());
        assert_eq!((shown(&library).rallies[0].won, shown(&library).rallies[0].checked), (2, true));
        let now = choices(&library, id).unwrap();
        assert_eq!((now["rallies"].as_str(), now["ball"].as_str()), ("manual:import-1", "import-1"));
        // Custom is none of the plain versions, and its changes are counted.
        assert!(list(&library, id).unwrap().iter().all(|v| !v.active));
        assert_eq!(steps(&library, id).unwrap()[3].custom["import-1"], 1);
        assert_eq!(undoable(&library, id).unwrap(), 1);

        // The version itself reads as it did.
        choose_step(&library, id, "rallies", &one).unwrap();
        assert_eq!(shown(&library).rallies[0].won, 1);
        activate(&library, id, "manual:import-1").unwrap();
        assert_eq!(shown(&library).rallies[0].won, 2);

        assert!(!say_about(&mut library, id, 1, Some("Zed"), None, None).unwrap());
        let who = |library: &Library| summary_of(&active(library, id).unwrap().unwrap()).people[0].name.clone();
        assert_eq!(who(&library).as_deref(), Some("Zed"));

        // A name of the version's own can be cleared, and one of the user's taken back.
        assert!(!say_about(&mut library, id, 1, Some(""), None, None).unwrap());
        assert_eq!(who(&library).as_deref(), Some("Ana"));
        assert!(!say_about(&mut library, id, 1, Some(""), None, None).unwrap());
        assert_eq!(who(&library), None);
        assert!(!say_about(&mut library, id, 1, Some("Zed"), None, None).unwrap());

        // Taken back, the step reads the version again; names are discarded apart.
        assert!(!take_back(&library, id).unwrap());
        assert_eq!((shown(&library).rallies[0].won, who(&library).as_deref()), (1, Some("Zed")));
        // The step stays custom, with nothing changed on it.
        assert_eq!(choices(&library, id).unwrap()["rallies"], "manual:import-1");
        remove(&library, id, "manual:import-1").unwrap();
        assert_eq!(who(&library).as_deref(), Some("Ana"));

        // Custom can be chosen before anything is changed, and reads as its version.
        activate(&library, id, "manual:import-1").unwrap();
        assert_eq!(shown(&library).rallies[0].won, 1);
        assert_eq!(choices(&library, id).unwrap()["ball"], "manual:import-1");
        choose_step(&library, id, "people", "manual:analysed").unwrap();

        // A correction to the analysis is kept with the analysis, turns the step
        // to custom, and can be read back.
        activate(&library, id, ANALYSED).unwrap();
        assert!(correct(&library, id, &winner(2)).unwrap());
        assert_eq!(choices(&library, id).unwrap()["rallies"], "manual:analysed");
        assert_eq!(steps(&library, id).unwrap()[3].custom[ANALYSED], 1);
        assert_eq!(crate::events::edits(&library, id).unwrap(), [winner(2)]);
        assert!(take_back(&library, id).unwrap());
        assert!(crate::events::edits(&library, id).unwrap().is_empty());

        // One to a rally is taken back past a newer one to a touch that isn't shown.
        let touch = Edit::Touch { at_ms: 1000, person: None, action: None, gone: Some(true), spot: None };
        assert!(correct(&library, id, &winner(2)).unwrap());
        assert!(correct(&library, id, &touch).unwrap());
        choose_step(&library, id, "actions", &one).unwrap();
        assert_eq!(undoable(&library, id).unwrap(), 1);
        assert!(takes_back_from_analysis(&library, id).unwrap());
        assert!(take_back(&library, id).unwrap());
        assert_eq!(crate::events::edits(&library, id).unwrap(), [touch]);
        assert_eq!(undoable(&library, id).unwrap(), 0);
        drop(library);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changes_made_before_custom_was_a_choice_are_still_shown() {
        let dir = std::env::temp_dir().join(format!("vball-legacy-{}-{}", std::process::id(), now_ms()));
        let mut library = Library::open(&dir).unwrap();
        let video = vball_store::NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = library.add(&dir.join("match.mp4"), &video).unwrap();
        library.add_edit(id, r#"{"kind":"rally","at_ms":5,"served":null,"won":2,"void":null}"#).unwrap();
        let now = choices(&library, id).unwrap();
        assert_eq!((now["rallies"].as_str(), now["actions"].as_str()), ("manual:analysed", ANALYSED));
        // Corrected or not, both are read from the analysis.
        assert!(is_own(&library, id, "rallies").unwrap() && is_own(&library, id, "actions").unwrap());
        // Picking the plain analysis is remembered.
        choose_step(&library, id, "rallies", ANALYSED).unwrap();
        assert_eq!(choices(&library, id).unwrap()["rallies"], ANALYSED);
        assert_eq!(undoable(&library, id).unwrap(), 0);
        drop(library);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keyframes_show_while_their_step_is_custom_and_stay_with_their_version() {
        let dir = std::env::temp_dir().join(format!("vball-keys-{}-{}", std::process::id(), now_ms()));
        let mut library = Library::open(&dir).unwrap();
        let video = vball_store::NewVideo { width: 1920, height: 1080, fps: 30.0, duration_s: 20.0, start_s: 0.0 };
        let id = library.add(&dir.join("match.mp4"), &video).unwrap();
        let mut theirs = file();
        for p in theirs.players.iter_mut().filter(|p| p.id == Some(2)) {
            p.bbox = Some([0.7, 0.4, 0.75, 0.6]);
        }
        let one = add(&library, id, "theirs", &serde_json::to_string(&theirs).unwrap(), "").unwrap();
        activate(&library, id, &one).unwrap();
        let ball = |t_ms, x| Key { t_ms, at: vec![x, 0.5], curved: false };

        set_key(&library, id, None, ball(1000, 0.1)).unwrap();
        set_key(&library, id, None, ball(2000, 0.3)).unwrap();
        set_key(&library, id, Some(2), Key { t_ms: 1000, at: vec![0.6, 0.4, 0.65, 0.6], curved: false }).unwrap();
        assert!(set_key(&library, id, None, Key { t_ms: 0, at: vec![0.5], curved: false }).is_err());
        let now = choices(&library, id).unwrap();
        assert_eq!((now["ball"].as_str(), now["people"].as_str(), now["rallies"].as_str()), ("manual:import-1", "manual:import-1", "import-1"));
        let keys = keyframes(&library, id).unwrap();
        assert_eq!((keys.ball.len(), keys.people[0].person), (2, 2));
        assert_eq!(keys.ball_at(1500), Some([0.2, 0.5]));
        let counted = steps(&library, id).unwrap();
        assert_eq!((counted[1].custom["import-1"], counted[2].custom["import-1"]), (1, 2));

        // The plain version is as it was, and the analysis has none of these.
        choose_step(&library, id, "ball", &one).unwrap();
        assert!(keyframes(&library, id).unwrap().ball.is_empty());
        choose_step(&library, id, "ball", "manual:analysed").unwrap();
        assert!(keyframes(&library, id).unwrap().ball.is_empty());
        choose_step(&library, id, "ball", "manual:import-1").unwrap();
        assert_eq!(keyframes(&library, id).unwrap().ball.len(), 2);

        remove_key(&library, id, None, Some(1000)).unwrap();
        assert_eq!(keyframes(&library, id).unwrap().ball.len(), 1);
        remove_key(&library, id, Some(2), None).unwrap();
        assert!(keyframes(&library, id).unwrap().people.is_empty());

        // Discarding the changes on a version discards its keyframes.
        remove(&library, id, "manual:import-1").unwrap();
        activate(&library, id, "manual:import-1").unwrap();
        assert!(keyframes(&library, id).unwrap().ball.is_empty());
        drop(library);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_row_with_no_place_needs_the_camera() {
        let mut x = file();
        x.players = vec![PlayerRow { at_m: None, ..row(0, 1, [0.0, 0.0]) }];
        assert!(players_of(&x, None).is_empty());
    }
}
