//! Why a rally was won, read from who won it and the last touches seen. One
//! camera can't see whether a ball landed in or out, or a net being touched, so
//! those are for the user to say.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::game::Rally;
use crate::touch::{Action, Side};

#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// A serve the other team didn't keep up.
    Ace,
    /// An attack they didn't keep up.
    Kill,
    /// Blocked back for the point.
    Block,
    /// The other team missed its serve.
    ServeError,
    /// Their attack went out or into the net.
    AttackError,
    /// They lost the ball passing, setting or digging it.
    BallError,
    /// Never guessed: only the user can say so.
    NetTouch,
    /// Any other fault, such as two hits or four touches. Never guessed.
    Fault,
    #[default]
    Unclear,
}

/// A rally that runs on longer than this after its last touch has touches that
/// weren't found.
const ENDS_MS: i64 = 5000;
/// Below this the winner is in doubt, and so is everything read from it.
const WINNER_SURE: f32 = 0.8;

/// Which team made touch `n` of a rally, or 0.
fn team_of(rally: &Rally, n: usize) -> u8 {
    if n == 0 && rally.served != 0 {
        return rally.served;
    }
    match (rally.touches[n].side, rally.near_team) {
        (Some(Side::Near), t) => t,
        (Some(Side::Far), t) if t != 0 => 3 - t,
        _ => 0,
    }
}

/// The reason, and whether to believe it without looking. Only a rally that was
/// over within two touches is trusted: in longer ones a touch at the net is
/// easily given to the wrong side, or the ball's bounce taken for a touch.
pub fn guess(rally: &Rally) -> (Why, bool) {
    let Some(last) = rally.touches.len().checked_sub(1) else {
        return (Why::Unclear, false);
    };
    let team = team_of(rally, last);
    if rally.void || rally.won == 0 || team == 0 || rally.to_ms - rally.touches[last].t_ms > ENDS_MS {
        return (Why::Unclear, false);
    }
    let action = rally.touches[last].action;
    let before = last.checked_sub(1).map(|n| (rally.touches[n].action, team_of(rally, n)));
    let why = if team == rally.won {
        match action {
            Action::Serve => Why::Ace,
            Action::Attack | Action::FreeBall => Why::Kill,
            Action::Block => Why::Block,
            _ => Why::Unclear,
        }
    } else {
        match action {
            Action::Serve => Why::ServeError,
            // The ball came off their block.
            Action::Block => Why::Kill,
            Action::Attack | Action::FreeBall => Why::AttackError,
            // They got a hand to it: what was it that they couldn't keep up?
            Action::Reception | Action::Dig => match before {
                Some((Action::Serve, t)) if t == rally.won => Why::Ace,
                Some((Action::Attack | Action::FreeBall, t)) if t == rally.won => Why::Kill,
                Some((Action::Block, t)) if t == rally.won => Why::Block,
                _ => Why::BallError,
            },
            Action::Set => Why::BallError,
        }
    };
    let sure = why != Why::Unclear && rally.won_sure >= WINNER_SURE && rally.touches.len() <= 2;
    (why, sure)
}

/// Fills in the reason of every rally the user hasn't given one for.
pub fn explain(rallies: &mut [Rally]) {
    for rally in rallies.iter_mut().filter(|r| !r.why_said) {
        (rally.why, rally.why_sure) = guess(rally);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch::Touch;

    /// A rally between team 1, at the near end, and team 2.
    fn rally(served: u8, won: u8, touches: &[(u8, Action)]) -> Rally {
        Rally {
            from_ms: 0,
            to_ms: 1000 * touches.len() as i64 + 1500,
            sure: 1.0,
            void: false,
            served,
            won,
            won_sure: 1.0,
            set: 1,
            score: [0, 0],
            rotation: [1, 1],
            server: 0,
            near_team: 1,
            near_serve: 1.0,
            checked: false,
            touches: touches
                .iter()
                .enumerate()
                .map(|(n, &(team, action))| Touch {
                    t_ms: 1000 * n as i64,
                    x: 0.5,
                    y: 0.5,
                    person: 0,
                    side: Some(if team == 1 { Side::Near } else { Side::Far }),
                    from: None,
                    action,
                    sure: 1.0,
                    flight: None,
                    reach: [None, None],
                    depth: [None, None],
                    serving: n == 0,
                })
                .collect(),
            why: Why::Unclear,
            why_sure: false,
            why_said: false,
        }
    }

    #[test]
    fn short_rallies_are_told_apart_and_trusted() {
        use Action::*;
        assert_eq!(guess(&rally(1, 1, &[(1, Serve)])), (Why::Ace, true));
        assert_eq!(guess(&rally(1, 2, &[(1, Serve)])), (Why::ServeError, true));
        assert_eq!(guess(&rally(1, 1, &[(1, Serve), (2, Reception)])), (Why::Ace, true));
    }

    #[test]
    fn longer_rallies_are_guessed_from_the_last_touches() {
        use Action::*;
        let start = [(1, Serve), (2, Reception), (2, Set)];
        let ends = |won, more: &[(u8, Action)]| guess(&rally(1, won, &[&start[..], more].concat()));
        assert_eq!(ends(2, &[(2, Attack)]), (Why::Kill, false));
        assert_eq!(ends(1, &[(2, Attack)]), (Why::AttackError, false));
        assert_eq!(ends(1, &[(2, Attack), (1, Block)]), (Why::Block, false));
        assert_eq!(ends(1, &[(2, Attack), (1, Block), (2, Attack)]), (Why::AttackError, false));
        assert_eq!(ends(2, &[(2, Attack), (1, Dig)]), (Why::Kill, false));
        assert_eq!(ends(1, &[]), (Why::BallError, false));
    }

    #[test]
    fn nothing_is_claimed_without_a_winner_or_the_end() {
        let serve = [(1, Action::Serve)];
        assert_eq!(guess(&rally(1, 0, &serve)).0, Why::Unclear);
        assert_eq!(guess(&rally(1, 1, &[])).0, Why::Unclear);
        let mut late = rally(1, 1, &serve);
        late.to_ms = 30_000;
        assert_eq!(guess(&late).0, Why::Unclear);
        let mut doubted = rally(1, 1, &serve);
        doubted.won_sure = 0.6;
        assert_eq!(guess(&doubted), (Why::Ace, false));
    }

    #[test]
    fn what_the_user_said_is_left_alone() {
        let mut rallies = [rally(1, 1, &[(1, Action::Serve)])];
        rallies[0].why = Why::NetTouch;
        rallies[0].why_said = true;
        explain(&mut rallies);
        assert_eq!(rallies[0].why, Why::NetTouch);
    }
}
