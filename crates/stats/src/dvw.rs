//! DataVolley files. Writing keeps what a `.dvw` can hold of the touch record:
//! rallies, scores, who did what, its grade, the zones and the time in the
//! video. Reading lets a match scored by hand go through the same statistics.

use std::collections::HashMap;

use anyhow::{Result, bail};

use crate::{Act, Action, Grade, Member, Rally, Record};

/// The number that stands for a player nobody could name.
const UNKNOWN: u32 = 99;

const SKILLS: [(char, Action); 7] = [
    ('S', Action::Serve),
    ('R', Action::Reception),
    ('E', Action::Set),
    ('A', Action::Attack),
    ('B', Action::Block),
    ('D', Action::Dig),
    ('F', Action::FreeBall),
];

/// DataVolley's nine zones of one half, as its own team sees them facing the
/// net: front, middle and back, left to right.
const ZONES: [[u8; 3]; 3] = [[4, 3, 2], [7, 8, 9], [5, 6, 1]];

/// The zone of a place on the court, and whether it is on the near half.
fn zone(at: [f32; 2]) -> u8 {
    let near = at[1] < 9.0;
    let across = if near { at[0] } else { 9.0 - at[0] };
    let column = ((across / 3.0).floor().clamp(0.0, 2.0)) as usize;
    let row = (((at[1] - 9.0).abs() / 3.0).floor().clamp(0.0, 2.0)) as usize;
    ZONES[row][column]
}

/// The middle of a zone, on the near half or the far one.
fn centre(zone: u8, near: bool) -> Option<[f32; 2]> {
    for (row, line) in ZONES.iter().enumerate() {
        if let Some(column) = line.iter().position(|&z| z == zone) {
            let across = column as f32 * 3.0 + 1.5;
            let out = row as f32 * 3.0 + 1.5;
            return Some(if near {
                [across, 9.0 - out]
            } else {
                [9.0 - across, 9.0 + out]
            });
        }
    }
    None
}

/// Text that fits in one field.
fn field(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && *c != ';')
        .collect()
}

fn clock(ms: i64) -> String {
    let s = ms / 1000;
    format!("{:02}.{:02}.{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

/// Writes one match. Team 1 is the home side. `video` is the file the times
/// refer to.
pub fn write(record: &Record, teams: [&str; 2], video: &str) -> String {
    let mut numbers: HashMap<u32, u32> = HashMap::new();
    let mut rosters: [Vec<(u32, &Member)>; 2] = [Vec::new(), Vec::new()];
    for member in &record.members {
        if !(1..=2).contains(&member.team) {
            continue;
        }
        let roster = &mut rosters[usize::from(member.team - 1)];
        let number = roster.len() as u32 + 1;
        if number < UNKNOWN {
            numbers.insert(member.key, number);
            roster.push((number, member));
        }
    }
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push_str("\r\n");
    };
    line("[3DATAVOLLEYSCOUT]".into());
    for (key, value) in [
        ("FILEFORMAT", "2.0"),
        ("GENERATOR-DAY", ""),
        ("GENERATOR-IDP", "VBA"),
        ("GENERATOR-PRG", "Volleyball analytics"),
        ("GENERATOR-REL", "0"),
        ("GENERATOR-VER", ""),
        ("GENERATOR-NAM", ""),
    ] {
        line(format!("{key}: {value}"));
    }
    line("[3MATCH]".into());
    line(";;;;;;;;1;1;Z;0;".into());
    line(";;;;;;;;;;;;".into());
    line("[3TEAMS]".into());
    let sets = sets_won(record);
    for (i, name) in teams.iter().enumerate() {
        line(format!("T{};{};{};;;;", i + 1, field(name), sets[i]));
    }
    line("[3MORE]".into());
    line(";;;;;;".into());
    line("[3COMMENTS]".into());
    line("Estimated from video by software, not scored by a person.;;;;".into());
    line("[3SET]".into());
    for set in 1..=5u32 {
        let last = record.rallies.iter().rfind(|r| r.set == set);
        line(match last {
            Some(r) => format!("True;;;;{}-{};;", r.score[0], r.score[1]),
            None => "True;;;;;;".into(),
        });
    }
    for (i, roster) in rosters.iter().enumerate() {
        line(format!("[3PLAYERS-{}]", ["H", "V"][i]));
        let unknown = Member {
            key: 0,
            name: "Unknown".into(),
            team: i as u8 + 1,
        };
        for &(number, member) in roster.iter().chain([&(UNKNOWN, &unknown)]) {
            line(format!(
                "{i};{number};{number};;;;;;T{}-{number:02};{};;;;;False;",
                i + 1,
                field(&member.name),
            ));
        }
    }
    line("[3ATTACKCOMBINATION]".into());
    line("[3SETTERCALL]".into());
    line("[3WINNINGSYMBOLS]".into());
    line("=~~~#~~~=/~~~+!-#=~~~=~~~~#/=~~~=/~~~#~~~=;".into());
    line("[3RESERVE]".into());
    line("[3VIDEO]".into());
    line(format!("Camera0={}", field(video)));
    line("[3SCOUT]".into());

    let by_rally = record.by_rally();
    let blanks = ";".repeat(12);
    for (i, rally) in record.rallies.iter().enumerate() {
        let row = |code: &str, ms: i64| {
            format!(
                "{code};;;;;;;{};{};;;1;{};;{blanks}",
                clock(ms),
                rally.set,
                ms / 1000
            )
        };
        for act in &by_rally[i] {
            if !(1..=2).contains(&act.team) {
                continue;
            }
            let number = numbers.get(&act.player).copied().unwrap_or(UNKNOWN);
            let skill = SKILLS
                .iter()
                .find(|s| s.1 == act.action)
                .map_or('F', |s| s.0);
            // DataVolley has no "not graded", so such a touch gets its middle
            // grade `!`, with a note in the custom part of the code to say so.
            let note = if act.grade.is_none() { UNGRADED } else { "" };
            let grade = act.grade.map_or('!', Grade::symbol);
            let digit = |at: Option<[f32; 2]>| at.map_or('~', |p| char::from(b'0' + zone(p)));
            let code = format!(
                "{}{number:02}{skill}H{grade}~~~{}{}{note}",
                ['*', 'a'][usize::from(act.team - 1)],
                digit(act.from),
                digit(act.to),
            );
            line(row(&code, act.t_ms));
        }
        if (1..=2).contains(&rally.won) {
            let code = format!(
                "{}p{:02}:{:02}",
                ['*', 'a'][usize::from(rally.won - 1)],
                rally.score[0],
                rally.score[1]
            );
            line(row(&code, rally.to_ms));
        }
        let set_over = record.rallies.get(i + 1).is_none_or(|r| r.set != rally.set);
        if set_over {
            line(row(&format!("**{}set", rally.set), rally.to_ms));
        }
    }
    out
}

fn sets_won(record: &Record) -> [u32; 2] {
    let mut out = [0u32; 2];
    for (i, r) in record.rallies.iter().enumerate() {
        let over = record
            .rallies
            .get(i + 1)
            .is_none_or(|next| next.set != r.set);
        let [a, b] = r.score;
        // Only a set that reached its points was won.
        let target = if r.set >= 5 { 15 } else { 25 };
        if over && a.max(b) >= target && a.abs_diff(b) >= 2 {
            out[usize::from(b > a)] += 1;
        }
    }
    out
}

/// Ends the code of a touch that was never graded: four unused places, then the
/// custom part.
const UNGRADED: &str = "~~~~NG";

/// A player's key in a record read from a file.
fn key(team: u8, number: u32) -> u32 {
    u32::from(team) * 1000 + number
}

/// Reads a scouted match. Returns the record and the two team names.
pub fn read(text: &str) -> Result<(Record, [String; 2])> {
    if !text.contains("[3SCOUT]") {
        bail!("this isn't a DataVolley file: it has no [3SCOUT] section");
    }
    let mut record = Record::default();
    let mut teams = ["Team 1".to_string(), "Team 2".to_string()];
    let mut section = "";
    let mut team_line = 0;
    let mut open: Vec<Act> = Vec::new();
    let mut began: Option<(i64, u32, u8, [u8; 2])> = None;
    let mut last_ms = 0;
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim_end();
        if line.starts_with('[') && line.ends_with(']') {
            section = line;
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        match section {
            "[3TEAMS]" if team_line < 2 => {
                if let Some(name) = fields.get(1).filter(|n| !n.is_empty()) {
                    teams[team_line] = (*name).to_string();
                }
                team_line += 1;
            }
            "[3PLAYERS-H]" | "[3PLAYERS-V]" => {
                let team = if section == "[3PLAYERS-H]" { 1 } else { 2 };
                let Some(number) = fields.get(1).and_then(|n| n.parse::<u32>().ok()) else {
                    continue;
                };
                let name = [fields.get(10), fields.get(9)]
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ");
                if number != UNKNOWN || name != "Unknown" {
                    record.members.push(Member {
                        key: key(team, number),
                        name: if name.is_empty() {
                            format!("No. {number}")
                        } else {
                            name
                        },
                        team,
                    });
                }
            }
            "[3SCOUT]" => {
                let code: Vec<char> = fields[0].chars().collect();
                if code.len() < 4 {
                    continue;
                }
                let team = match code[0] {
                    '*' => 1,
                    'a' => 2,
                    _ => continue,
                };
                let set = fields
                    .get(8)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                let ms = fields
                    .get(12)
                    .and_then(|s| s.parse::<i64>().ok())
                    .map_or(last_ms, |s| s * 1000);
                if code[1] == 'p' {
                    let score = fields[0][2..]
                        .split_once(':')
                        .and_then(|(a, b)| Some([a.parse::<u32>().ok()?, b.parse::<u32>().ok()?]));
                    let Some(score) = score else { continue };
                    let (from_ms, set, served, rotation) =
                        began.take().unwrap_or((ms, set, 0, [1, 1]));
                    let index = record.rallies.len() as u32;
                    record.rallies.push(Rally {
                        video: 0,
                        game: 0,
                        set,
                        from_ms,
                        to_ms: ms.max(last_ms + 1000),
                        served,
                        won: team,
                        score,
                        rotation,
                        sure: 1.0,
                        why: Default::default(),
                        why_sure: false,
                    });
                    record
                        .acts
                        .extend(open.drain(..).enumerate().map(|(n, mut a)| {
                            a.rally = index;
                            a.n = n as u32;
                            a
                        }));
                    continue;
                }
                let skill = SKILLS.iter().find(|s| Some(&s.0) == code.get(3));
                let (Some(&(_, action)), Ok(number)) = (
                    skill,
                    fields[0]
                        .get(1..3)
                        .unwrap_or("")
                        .parse::<u32>()
                        .or_else(|e| {
                            // `$$` stands for someone unnamed.
                            if fields[0].get(1..3) == Some("$$") {
                                Ok(UNKNOWN)
                            } else {
                                Err(e)
                            }
                        }),
                ) else {
                    continue;
                };
                last_ms = ms;
                if action == Action::Serve {
                    let rotation = [9, 10].map(|i| {
                        fields
                            .get(i)
                            .and_then(|s| s.parse::<u8>().ok())
                            .filter(|r| (1..=6).contains(r))
                            .unwrap_or(1)
                    });
                    began = Some((ms, set, team, rotation));
                }
                let zone_at = |i: usize| code.get(i).and_then(|c| c.to_digit(10)).map(|d| d as u8);
                let grade = code
                    .get(5)
                    .and_then(|&c| Grade::from_symbol(c))
                    .filter(|_| !fields[0].ends_with(UNGRADED));
                let mine = record.members.iter().any(|m| m.key == key(team, number));
                open.push(Act {
                    rally: 0,
                    n: 0,
                    t_ms: ms,
                    team,
                    player: if mine { key(team, number) } else { 0 },
                    action,
                    grade,
                    from: zone_at(9).and_then(|z| centre(z, team == 1)),
                    // Serves and attacks land across the net; the rest stay.
                    to: zone_at(10).and_then(|z| {
                        let across = matches!(action, Action::Serve | Action::Attack);
                        centre(z, (team == 1) != across)
                    }),
                    contact_m: None,
                    speed_mps: None,
                    pass: (action == Action::Reception)
                        .then_some(grade)
                        .flatten()
                        .map(|g| match g {
                            Grade::Perfect => 3,
                            Grade::Positive | Grade::Ok => 2,
                            Grade::Poor | Grade::Over => 1,
                            Grade::Error => 0,
                        }),
                    points_added: None,
                    sure: 1.0,
                });
            }
            _ => {}
        }
    }
    // The pass carries on to the set and attack it led to.
    for i in 1..record.acts.len() {
        let before = (
            record.acts[i - 1].rally,
            record.acts[i - 1].team,
            record.acts[i - 1].pass,
        );
        let act = &mut record.acts[i];
        if (act.rally, act.team) == (before.0, before.1)
            && matches!(act.action, Action::Set | Action::Attack)
        {
            act.pass = before.2;
        }
    }
    crate::report::add_points(&mut record);
    Ok((record, teams))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::tests::{act, rally};

    fn record() -> Record {
        let mut record = Record {
            rallies: vec![rally(0, 1, 2, 3), rally(1, 2, 2, 1)],
            acts: vec![
                act(0, 0, 1, 1001, Action::Serve),
                act(0, 1, 2, 2001, Action::Reception),
                act(0, 2, 2, 0, Action::Attack),
                act(1, 0, 2, 2001, Action::Serve),
            ],
            members: vec![
                Member {
                    key: 1001,
                    name: "Ann; Onymous".into(),
                    team: 1,
                },
                Member {
                    key: 2001,
                    name: "Bo".into(),
                    team: 2,
                },
            ],
        };
        record.rallies[0].score = [0, 1];
        record.rallies[1].score = [0, 2];
        record.acts[0].grade = Some(Grade::Positive);
        record.acts[1].grade = Some(Grade::Perfect);
        record.acts[1].pass = Some(3);
        record.acts[2].grade = Some(Grade::Perfect);
        record.acts[2].to = Some([1.5, 1.5]);
        record
    }

    #[test]
    fn what_is_written_reads_back() {
        let written = write(&record(), ["Reds", "Blues"], "match.mp4");
        let (back, teams) = read(&written).unwrap();
        assert_eq!(teams, ["Reds".to_string(), "Blues".to_string()]);
        assert_eq!(back.rallies.len(), 2);
        let got: Vec<(u8, u8, [u32; 2])> = back
            .rallies
            .iter()
            .map(|r| (r.served, r.won, r.score))
            .collect();
        assert_eq!(got, [(1, 2, [0, 1]), (2, 2, [0, 2])]);
        let acts: Vec<(u8, u32, Action, Option<Grade>)> = back
            .acts
            .iter()
            .map(|a| (a.team, a.player, a.action, a.grade))
            .collect();
        assert_eq!(acts[0], (1, 1001, Action::Serve, Some(Grade::Positive)));
        assert_eq!(acts[2], (2, 0, Action::Attack, Some(Grade::Perfect)));
        // A touch nobody could grade stays that way, though the file must give it one.
        assert_eq!(acts[3], (2, 2001, Action::Serve, None));
        assert_eq!(back.acts[1].pass, Some(3));
        // The third touch lands in team 1's left back.
        assert_eq!(back.acts[2].to, Some([1.5, 1.5]));
        assert_eq!(back.members[0].name, "Ann Onymous");
    }

    #[test]
    fn zones_are_seen_from_each_team_s_own_end() {
        assert_eq!(zone([1.0, 8.0]), 4);
        assert_eq!(zone([8.0, 10.0]), 4);
        assert_eq!(zone([8.0, 1.0]), 1);
        assert_eq!(centre(1, false), Some([1.5, 16.5]));
    }

    #[test]
    fn something_else_is_refused() {
        assert!(read("hello").is_err());
    }
}
