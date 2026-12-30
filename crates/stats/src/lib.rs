//! Statistics from the record of rallies and touches, by the brief's
//! definitions. Every figure keeps the moments it was counted from, so that any
//! number on screen can be played. The record can come from the app's analysis
//! or from a hand-scored DataVolley file.

pub mod acts;
pub mod cards;
pub mod coach;
pub mod dvw;
pub mod export;
pub mod insights;
pub mod load;
pub mod ratings;
pub mod report;
pub mod technique;
pub mod tips;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
pub use vball_events::touch::Action;
pub use vball_events::why::Why;

/// DataVolley's grades.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    #[serde(rename = "#")]
    Perfect,
    #[serde(rename = "+")]
    Positive,
    #[serde(rename = "!")]
    Ok,
    #[serde(rename = "-")]
    Poor,
    #[serde(rename = "/")]
    Over,
    #[serde(rename = "=")]
    Error,
}

impl Grade {
    pub const ALL: [Grade; 6] = [
        Grade::Perfect,
        Grade::Positive,
        Grade::Ok,
        Grade::Poor,
        Grade::Over,
        Grade::Error,
    ];

    pub fn symbol(self) -> char {
        ['#', '+', '!', '-', '/', '='][self as usize]
    }

    pub fn from_symbol(c: char) -> Option<Grade> {
        Grade::ALL.into_iter().find(|g| g.symbol() == c)
    }
}

/// A stretch of one video.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    #[ts(type = "number")]
    pub video: i64,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
}

/// One rally, as the statistics need it.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Rally {
    #[ts(type = "number")]
    pub video: i64,
    /// The video its match starts with: a match may be in several, and a set of it.
    #[ts(type = "number")]
    pub game: i64,
    pub set: u32,
    #[ts(type = "number")]
    pub from_ms: i64,
    #[ts(type = "number")]
    pub to_ms: i64,
    /// Team that served and team that won; 0 if unknown.
    pub served: u8,
    pub won: u8,
    /// Points after it.
    pub score: [u32; 2],
    pub rotation: [u8; 2],
    /// 0 to 1: how much to trust `won`.
    pub sure: f32,
    /// Why the point was won, and whether that needs no looking at.
    #[serde(default)]
    pub why: Why,
    #[serde(default)]
    pub why_sure: bool,
}

/// One touch of the ball.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Act {
    /// Which rally, counting from 0 in the list it came with.
    pub rally: u32,
    /// Which touch of the rally, from 0.
    pub n: u32,
    #[ts(type = "number")]
    pub t_ms: i64,
    /// 0 if unknown.
    pub team: u8,
    /// Who, or 0 if unknown.
    pub player: u32,
    pub action: Action,
    pub grade: Option<Grade>,
    /// Where it was played from and where the ball went, in metres.
    pub from: Option<[f32; 2]>,
    pub to: Option<[f32; 2]>,
    pub contact_m: Option<f32>,
    pub speed_mps: Option<f32>,
    /// The pass rating, 0 to 3: on a reception its own, on a set or attack
    /// that of the reception before it.
    pub pass: Option<u8>,
    /// How much it changed the team's chance of winning the rally.
    pub points_added: Option<f32>,
    /// 0 to 1.
    pub sure: f32,
}

/// Someone who can be credited with a touch.
#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Member {
    pub key: u32,
    pub name: String,
    pub team: u8,
}

/// The record statistics are made from.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Record {
    pub rallies: Vec<Rally>,
    pub acts: Vec<Act>,
    pub members: Vec<Member>,
}

impl Record {
    /// The moments around one touch.
    pub fn moment(&self, act: &Act) -> Clip {
        let rally = &self.rallies[act.rally as usize];
        Clip {
            video: rally.video,
            from_ms: (act.t_ms - 2000).max(0),
            to_ms: act.t_ms + 2500,
        }
    }

    /// A whole rally.
    pub fn whole(&self, rally: usize) -> Clip {
        let r = &self.rallies[rally];
        Clip {
            video: r.video,
            from_ms: (r.from_ms - 1000).max(0),
            to_ms: r.to_ms + 1500,
        }
    }

    /// The touches of each rally, in order.
    pub fn by_rally(&self) -> Vec<Vec<&Act>> {
        let mut out = vec![Vec::new(); self.rallies.len()];
        for act in &self.acts {
            out[act.rally as usize].push(act);
        }
        out
    }

    /// Reads what each touch was worth afresh, from every rally here.
    pub fn value_touches(&mut self) {
        report::add_points(self);
    }

    /// Adds another match's record after this one. Player keys must already
    /// mean the same person in both.
    pub fn append(&mut self, other: Record) {
        let base = self.rallies.len() as u32;
        self.rallies.extend(other.rallies);
        self.acts.extend(other.acts.into_iter().map(|mut a| {
            a.rally += base;
            a
        }));
        for m in other.members {
            if !self.members.iter().any(|had| had.key == m.key) {
                self.members.push(m);
            }
        }
    }
}
