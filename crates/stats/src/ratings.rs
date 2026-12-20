//! Each skill on a 0 to 100 scale, for radar charts. The scales are fixed, so
//! that any player or team can be set beside any other; where 50 falls is
//! judgement, not measured from matches.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::coach::worth;
use crate::{Act, Action, Clip, Record};

/// The six skills, in the order they are drawn. `coach::worth` numbers them the
/// same way.
pub const SKILLS: [Action; 6] = [
    Action::Serve,
    Action::Reception,
    Action::Set,
    Action::Attack,
    Action::Block,
    Action::Dig,
];

/// The mean worth of a touch that scores 0, and that which scores 100, for each
/// of `SKILLS`.
const SCALE: [(f32, f32); 6] = [
    (-0.5, 0.5),
    (0.0, 1.0),
    (-0.1, 0.7),
    (-0.2, 0.6),
    (-0.5, 0.5),
    (0.4, 1.0),
];

#[derive(Serialize, Deserialize, TS, Clone, Debug, PartialEq)]
pub struct Rating {
    pub action: Action,
    /// 0 to 100, or nothing if no touch of this kind could be judged.
    pub score: Option<f32>,
    /// Touches it rests on.
    pub n: u32,
    pub clips: Vec<Clip>,
}

/// The six ratings of the touches picked out.
pub fn ratings(record: &Record, mine: &dyn Fn(&Act) -> bool) -> Vec<Rating> {
    let mut sum = [0.0f32; 6];
    let mut clips: [Vec<Clip>; 6] = Default::default();
    for act in record.acts.iter().filter(|a| mine(a)) {
        if let Some((skill, value)) = worth(act) {
            sum[skill] += value;
            clips[skill].push(record.moment(act));
        }
    }
    SKILLS
        .iter()
        .zip(clips)
        .enumerate()
        .map(|(i, (&action, clips))| {
            let n = clips.len() as u32;
            let (low, high) = SCALE[i];
            let score =
                (n > 0).then(|| ((sum[i] / n as f32 - low) / (high - low)).clamp(0.0, 1.0) * 100.0);
            Rating {
                action,
                score,
                n,
                clips,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::grade;
    use crate::acts::tests::{act, rally};

    #[test]
    fn skills_are_scored_from_what_the_touches_led_to() {
        // Team 2 passes well, sets and kills: its attack and set score high, and
        // the serve that drew the pass scores low.
        let mut record = Record {
            rallies: vec![rally(0, 1, 2, 4)],
            acts: [
                (1, Action::Serve),
                (2, Action::Reception),
                (2, Action::Set),
                (2, Action::Attack),
            ]
            .iter()
            .enumerate()
            .map(|(n, &(team, a))| act(0, n as u32, team, u32::from(team), a))
            .collect(),
            members: Vec::new(),
        };
        grade(&mut record);
        let two = ratings(&record, &|a| a.team == 2);
        let of = |list: &[Rating], action: Action| {
            list.iter().find(|r| r.action == action).unwrap().clone()
        };
        assert_eq!(of(&two, Action::Attack).score, Some(100.0));
        assert_eq!(of(&two, Action::Set).score, Some(100.0));
        assert_eq!((of(&two, Action::Block).score, of(&two, Action::Block).n), (None, 0));
        let one = ratings(&record, &|a| a.team == 1);
        assert_eq!(of(&one, Action::Serve).score, Some(50.0));
        assert_eq!(of(&one, Action::Serve).clips.len(), 1);
    }
}
