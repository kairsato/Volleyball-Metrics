//! What the analysis finds in one stretch of video.

/// The pooled ball position, as opposed to one model's detection.
pub const POOLED: u8 = 0;

/// How long a description of someone's appearance is.
pub const LOOK: usize = 280;
/// Colour counts over bands of a person's box, from the top down.
pub type Look = [u8; LOOK];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallRow {
    /// Index into the segment's picture times.
    pub frame: u32,
    /// `POOLED`, or 1 + the model's place in `BALL_POOL`.
    pub source: u8,
    /// Fractions of the picture's width and height.
    pub x: f32,
    pub y: f32,
    pub score: f32,
    /// Models that agreed; 1 for a single model's row.
    pub votes: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PersonRow {
    pub frame: u32,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
    pub look: Look,
}

/// A run of consecutive pictures and what was found in them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracks {
    /// When each picture is shown, in milliseconds from the first picture of the video.
    pub times_ms: Vec<i64>,
    pub balls: Vec<BallRow>,
    /// Only for the pictures the player detector looked at.
    pub people: Vec<PersonRow>,
}
