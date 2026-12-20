//! FIVB indoor court. Metres: X across the court (0 to 9), Y along it (0 to 18),
//! Z up from the floor. The end line nearest the camera is Y = 0 when there is one.

pub const WIDTH: f64 = 9.0;
pub const LENGTH: f64 = 18.0;
pub const ANTENNA_ABOVE_NET: f64 = 0.8;
pub const NET_HEIGHT_MEN: f64 = 2.43;
pub const NET_HEIGHT_WOMEN: f64 = 2.24;
pub const NET_DEPTH: f64 = 1.0;

/// A point that can be picked out in a picture and whose position is known.
#[derive(Clone, Copy, Debug)]
pub struct Landmark {
    pub id: &'static str,
    pub label: &'static str,
    pub x: f64,
    pub y: f64,
    z: Height,
}

#[derive(Clone, Copy, Debug)]
enum Height {
    Floor,
    NetTop,
    NetBottom,
    AntennaTip,
}

impl Landmark {
    pub fn on_floor(&self) -> bool {
        matches!(self.z, Height::Floor)
    }

    pub fn position(&self, net_height: f64) -> [f64; 3] {
        let z = match self.z {
            Height::Floor => 0.0,
            Height::NetTop => net_height,
            Height::NetBottom => net_height - NET_DEPTH,
            Height::AntennaTip => net_height + ANTENNA_ABOVE_NET,
        };
        [self.x, self.y, z]
    }
}

macro_rules! landmarks {
    ($($id:literal $label:literal $x:literal $y:literal $z:ident;)*) => {
        pub const LANDMARKS: &[Landmark] = &[
            $(Landmark { id: $id, label: $label, x: $x, y: $y, z: Height::$z },)*
        ];
    };
}

landmarks! {
    "near_left"   "Near end line, left corner"      0.0 0.0  Floor;
    "near_right"  "Near end line, right corner"     9.0 0.0  Floor;
    "near3_left"  "Near attack line, left end"      0.0 6.0  Floor;
    "near3_right" "Near attack line, right end"     9.0 6.0  Floor;
    "mid_left"    "Centre line, left end"           0.0 9.0  Floor;
    "mid_right"   "Centre line, right end"          9.0 9.0  Floor;
    "far3_left"   "Far attack line, left end"       0.0 12.0 Floor;
    "far3_right"  "Far attack line, right end"      9.0 12.0 Floor;
    "far_left"    "Far end line, left corner"       0.0 18.0 Floor;
    "far_right"   "Far end line, right corner"      9.0 18.0 Floor;
    "net_left"    "Net top tape, at left sideline"  0.0 9.0  NetTop;
    "net_right"   "Net top tape, at right sideline" 9.0 9.0  NetTop;
    "netb_left"   "Net bottom, at left sideline"    0.0 9.0  NetBottom;
    "netb_right"  "Net bottom, at right sideline"   9.0 9.0  NetBottom;
    "ant_left"    "Left antenna tip"                0.0 9.0  AntennaTip;
    "ant_right"   "Right antenna tip"               9.0 9.0  AntennaTip;
}

pub fn landmark(id: &str) -> Option<&'static Landmark> {
    LANDMARKS.iter().find(|l| l.id == id)
}

/// Painted lines and the net, as 3D segments to draw over the picture.
pub fn wireframe(net_height: f64) -> Vec<(&'static str, [f64; 3], [f64; 3])> {
    let mut out = Vec::new();
    for y in [0.0, 6.0, 9.0, 12.0, LENGTH] {
        out.push(("line", [0.0, y, 0.0], [WIDTH, y, 0.0]));
    }
    for x in [0.0, WIDTH] {
        out.push(("line", [x, 0.0, 0.0], [x, LENGTH, 0.0]));
        out.push((
            "antenna",
            [x, 9.0, net_height - NET_DEPTH],
            [x, 9.0, net_height + ANTENNA_ABOVE_NET],
        ));
    }
    for z in [net_height, net_height - NET_DEPTH] {
        out.push(("net", [0.0, 9.0, z], [WIDTH, 9.0, z]));
    }
    out
}
