// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Fifteen machines from Leonardo's notebooks, drawn as working line art.
//!
//! Each is drawn once, inside about 95 units either side of its own origin and
//! from -90 to 125 vertically. `tour` moves it between three stages, so three
//! different machines are on show at a time and every stage shows all fifteen.
//! Machines waiting their turn are `display: none`, which also stops their
//! motion and restarts it from the top when they return.

use std::f64::consts::TAU;
use std::fmt::Write as _;

/// Seconds a machine stays on a stage.
const STAY: f64 = 12.0;
const FADE: f64 = 0.8;

struct Stage {
    x: f64,
    y: f64,
    scale: f64,
    opacity: f64,
    /// When in the tour a machine arrives, in stays. The fractions stagger the
    /// stages so only one changes at a time.
    arrives: f64,
}

/// The first is always in view. The outer two show when the window is wide.
const STAGES: [Stage; 3] = [
    Stage {
        x: 1136.0,
        y: 158.0,
        scale: 1.0,
        opacity: 1.0,
        arrives: 0.0,
    },
    Stage {
        x: 180.0,
        y: 168.0,
        scale: 0.82,
        opacity: 0.66,
        arrives: 5.0 + 1.0 / 3.0,
    },
    Stage {
        x: 1420.0,
        y: 168.0,
        scale: 0.82,
        opacity: 0.66,
        arrives: 10.0 + 2.0 / 3.0,
    },
];

type Draw = fn(&mut String) -> String;

const MACHINES: [(&str, Draw); 15] = [
    ("Aerial screw", aerial_screw),
    ("Giant crossbow", crossbow),
    ("Ball bearing", bearing),
    ("Armoured car", armoured_car),
    ("Ornithopter", ornithopter),
    ("Self-propelled cart", cart),
    ("Parachute", parachute),
    ("Revolving bridge", bridge),
    ("Overbalanced wheel", overbalanced_wheel),
    ("Mechanical knight", knight),
    ("Paddle boat", paddle_boat),
    ("Odometer", odometer),
    ("Anemometer", anemometer),
    ("Fan of guns", fan_of_guns),
    ("Canal lock", canal_lock),
];

const TOUR: f64 = STAY * MACHINES.len() as f64;

/// Which stage machine `i` is on at `t` seconds, if any.
fn stage_at(i: usize, t: f64) -> Option<usize> {
    let local = (t - i as f64 * STAY).rem_euclid(TOUR);
    STAGES
        .iter()
        .position(|s| (0.0..STAY).contains(&(local - s.arrives * STAY)))
}

/// Appends the CSS the machines need and returns their markup.
pub fn gallery(css: &mut String) -> String {
    let pc = |s: f64| 100.0 * s / TOUR;
    let place = |s: &Stage| {
        format!(
            "transform:translate({}px,{}px) scale({})",
            s.x, s.y, s.scale
        )
    };
    // A browser shows an element all the way through a none-to-inline step, so
    // the hidden stretches hold with step-end. For the same reason `.m` rules set
    // `display: inline`: an animation never starts on an element that is hidden.
    *css += "@keyframes tour {\n";
    for (n, s) in STAGES.iter().enumerate() {
        let (at, here) = (s.arrives * STAY, place(s));
        let next = place(&STAGES[(n + 1) % STAGES.len()]);
        let _ = write!(
            css,
            "{:.3}% {{ display:inline; opacity:0; {here} }} {:.3}%, {:.3}% {{ opacity:{o}; {here} }} {:.3}% {{ display:inline; opacity:0; {here} }} {:.3}% {{ display:none; opacity:0; {next}; animation-timing-function:step-end }}\n",
            pc(at), pc(at + FADE), pc(at + STAY - FADE), pc(at + STAY - 0.02), pc(at + STAY - 0.01), o = s.opacity
        );
    }
    let _ = write!(
        css,
        "100% {{ display:none; opacity:0; {} }}\n}}\n",
        place(&STAGES[0])
    );
    *css += "@keyframes flow { to { stroke-dashoffset: -32; } }\n.flow { animation: flow 2.4s linear infinite; }\n\
             @keyframes puff { 0% { opacity: 0; transform: scale(.2); } 4% { opacity: .9; } 26%, 100% { opacity: 0; transform: scale(1.7) translateY(-5px); } }\n";

    let mut out = String::from(
        "<g fill=\"none\" stroke=\"#f0e2c4\" stroke-opacity=\".78\" stroke-width=\"1.15\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n",
    );
    for (i, (name, draw)) in MACHINES.iter().enumerate() {
        let art = draw(css);
        let _ = writeln!(
            css,
            ".m{i} {{ display: inline; animation: tour {TOUR}s linear {}s infinite; }}",
            i as f64 * STAY - TOUR
        );
        // Resting attributes are the opening trio, which is what reduced motion shows.
        let rest = match stage_at(i, 0.0).map(|s| &STAGES[s]) {
            Some(s) => format!(
                "opacity=\"{}\" transform=\"translate({} {}) scale({})\"",
                s.opacity, s.x, s.y, s.scale
            ),
            None => "display=\"none\"".into(),
        };
        let _ = writeln!(
            out,
            "<g class=\"m{i}\" {rest}>{art}<text y=\"150\" text-anchor=\"middle\" font-family=\"Iowan Old Style, Palatino, Georgia, serif\" font-style=\"italic\" font-size=\"14\" fill=\"#d6b370\" fill-opacity=\".85\" stroke=\"none\">{name}</text></g>"
        );
    }
    out + "</g>\n"
}

// ----------------------------------------------------------------- Drawing --

/// Second ink: frames, stands and anything that does not move.
const SEPIA: &str = "stroke=\"#d6b370\" stroke-opacity=\".5\"";
/// Cloth and hide.
const SKIN: &str = "fill=\"#e8d9b8\" fill-opacity=\".1\"";
/// Solid enough to hide what is behind it.
const SOLID: &str = "fill=\"#17150f\"";

fn polar(r: f64, deg: f64) -> (f64, f64) {
    let a = deg.to_radians();
    (r * a.cos(), r * a.sin())
}

/// A looping change of shape. `shape(0)` and `shape(1)` should match.
fn morph(
    css: &mut String,
    name: &str,
    frames: usize,
    secs: f64,
    shape: impl Fn(f64) -> String,
) -> String {
    let _ = write!(css, "@keyframes {name} {{");
    for f in 0..=frames {
        let t = f as f64 / frames as f64;
        let _ = write!(css, "{:.1}%{{d:path('{}')}}", t * 100.0, shape(t));
    }
    let _ = writeln!(
        css,
        "}}\n.{name} {{ animation: {name} {secs}s linear infinite; }}"
    );
    shape(0.0)
}

/// Points on something turning on the ground, seen from slightly above.
fn turned(x: f64, y: f64, z: f64, deg: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (x * c - y * s, (x * s + y * c) * 0.38 - z)
}

fn turn(css: &mut String, class: &str, dir: &str, secs: f64) {
    let _ = writeln!(
        css,
        ".{class} {{ animation: {dir} {secs}s linear infinite; }}"
    );
}

fn spokes(inner: f64, outer: f64, n: u32) -> String {
    (0..n).fold(String::new(), |mut d, i| {
        let a = 360.0 * f64::from(i) / f64::from(n);
        let (p, q) = (polar(inner, a), polar(outer, a));
        let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", p.0, p.1, q.0, q.1);
        d
    })
}

fn cartwheel(class: &str, x: f64, y: f64, r: f64, n: u32) -> String {
    format!(
        "<g transform=\"translate({x} {y})\"><circle r=\"{r}\" {SOLID}/><circle r=\"{:.1}\"/><g class=\"{class}\"><path d=\"{}\"/></g><circle r=\"{:.1}\" {SOLID}/></g>",
        r * 0.86, spokes(r * 0.16, r * 0.86, n), r * 0.16
    )
}

// ---------------------------------------------------------------- Machines --

fn aerial_screw(css: &mut String) -> String {
    const STEPS: usize = 64;
    let at = |i: usize, turn: f64| {
        let t = i as f64 / STEPS as f64;
        let a = TAU * (2.0 * t + turn);
        let (r, y) = (88.0 - 58.0 * t, 58.0 - 132.0 * t);
        (r * a.cos(), y + r * 0.24 * a.sin(), y)
    };
    let sail = morph(css, "sail", 18, 10.0, |t| {
        (0..STEPS).step_by(2).fold(String::new(), |mut d, i| {
            let (p, q) = (at(i, -t), at(i + 2, -t));
            let _ = write!(
                d,
                "M0 {:.0}L{:.0} {:.0}L{:.0} {:.0}L0 {:.0}Z",
                p.2, p.0, p.1, q.0, q.1, q.2
            );
            d
        })
    });
    let rig = morph(css, "rig", 18, 10.0, |t| {
        let mut d = String::new();
        for i in 0..=STEPS {
            let p = at(i, -t);
            let _ = write!(d, "{}{:.0} {:.1}", if i == 0 { 'M' } else { 'L' }, p.0, p.1);
        }
        for i in (0..=STEPS).step_by(4) {
            let p = at(i, -t);
            let _ = write!(d, "M0 {:.0}L{:.0} {:.1}", p.2, p.0, p.1);
        }
        d
    });
    format!(
        "<g {SEPIA}><path d=\"M0 -88V104\" stroke-width=\"2.2\"/><ellipse cy=\"108\" rx=\"78\" ry=\"17\"/><ellipse cy=\"108\" rx=\"26\" ry=\"6\"/><path d=\"M0 68L-56 120M0 68L56 120M0 68L-36 93M0 68L36 93\"/></g>\
         <path class=\"sail\" d=\"{sail}\" {SKIN} stroke=\"none\"/><path class=\"rig\" d=\"{rig}\"/>"
    )
}

/// Seen from above: winds back, holds, looses.
fn crossbow(css: &mut String) -> String {
    let bow = |x: f64, y: f64, nock: f64| {
        format!("M-{x} {y}Q-46 -66 0 -54Q46 -66 {x} {y}L0 {nock}L-{x} {y}")
    };
    let (rest, drawn, past) = (
        bow(92.0, -34.0, -30.0),
        bow(78.0, -4.0, 52.0),
        bow(94.0, -42.0, -40.0),
    );
    let _ = write!(
        css,
        "@keyframes loose {{ 0%, 6% {{ d:path('{rest}'); }} 62%, 78% {{ d:path('{drawn}'); }} 80% {{ d:path('{past}'); }} 82%, 100% {{ d:path('{rest}'); }} }}\n\
         .loose {{ animation: loose 6s linear infinite; }}\n\
         @keyframes bolt {{ 0% {{ opacity:0; transform:none; }} 6% {{ opacity:1; transform:none; }} 62%, 78% {{ opacity:1; transform:translateY(82px); }} 80% {{ opacity:1; transform:none; }} 88%, 100% {{ opacity:0; transform:translateY(-170px); }} }}\n\
         .bolt {{ animation: bolt 6s linear infinite; }}\n\
         @keyframes wind {{ 0%, 6% {{ transform:none; }} 62%, 78% {{ transform:rotate(540deg); }} 82%, 100% {{ transform:none; }} }}\n.wind {{ animation: wind 6s linear infinite; }}\n"
    );
    let mut wheels = String::new();
    for (x, y) in [
        (-34, -14),
        (34, -14),
        (-38, 32),
        (38, 32),
        (-42, 78),
        (42, 78),
    ] {
        let _ = write!(
            wheels,
            "<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"5\" ry=\"16\"/>"
        );
    }
    format!(
        "<g {SEPIA}>{wheels}<path d=\"M-34 -14H34M-38 32H38M-42 78H42\"/></g>\
         <path d=\"M-7 -58V112H7V-58Z\" {SOLID}/><path d=\"M0 -50V60\" {SEPIA}/>\
         <path class=\"loose\" d=\"{rest}\"/>\
         <path class=\"bolt\" d=\"M0 -30V-88M-4 -80L0 -90L4 -80M0 -38L-5 -30M0 -38L5 -30\" stroke-width=\"1.8\"/>\
         <g transform=\"translate(0 92)\"><circle r=\"13\" {SOLID}/><g class=\"wind\"><path d=\"{}\"/></g></g>",
        spokes(0.0, 17.0, 4)
    )
}

/// The race radii set the speeds: balls circle at a third of the shaft's rate
/// and roll backwards four turns for every three of the shaft.
fn bearing(css: &mut String) -> String {
    const SHAFT: f64 = 12.0;
    turn(css, "race", "cw", SHAFT);
    turn(css, "cage", "cw", SHAFT * 3.0);
    turn(css, "ball", "ccw", SHAFT * 0.75);
    let balls = (0..8).fold(String::new(), |mut s, i| {
        let (x, y) = polar(60.0, f64::from(i) * 45.0);
        let _ = write!(s, "<g transform=\"translate({x:.1} {y:.1})\"><circle r=\"20\" {SOLID}/><g class=\"ball\"><path d=\"M-20 0Q0 9 20 0M0 -20Q9 0 0 20\" {SEPIA}/><circle cx=\"8\" cy=\"-8\" r=\"2.6\" fill=\"#38bdf8\" stroke=\"none\"/></g></g>");
        s
    });
    format!(
        "<g transform=\"translate(0 14)\"><circle r=\"92\" {SKIN}/><circle r=\"80\" fill=\"#101010\"/><path d=\"{}\" {SEPIA}/>\
         <g class=\"cage\">{balls}</g><g class=\"race\"><circle r=\"40\" {SOLID}/><circle r=\"31\"/><path d=\"{}\"/><circle cy=\"-35.5\" r=\"2.4\" fill=\"#38bdf8\" stroke=\"none\"/></g><circle r=\"9\" {SOLID}/></g>",
        spokes(82.0, 90.0, 36), spokes(9.0, 31.0, 6)
    )
}

fn armoured_car(css: &mut String) -> String {
    const STEP: f64 = 180.0 / 9.0;
    // One plank's worth of turning looks the same as where it started.
    let planks = morph(css, "planks", 5, 1.8, |t| {
        (0..9).fold(String::new(), |mut d, i| {
            let a = 180.0 - (f64::from(i) + t) * STEP;
            let p = turned(88.0, 0.0, 0.0, a);
            let (g, h) = (turned(84.0, 0.0, -9.0, a), turned(100.0, 0.0, -9.0, a));
            let _ = write!(
                d,
                "M0 -52L{:.1} {:.1}M{:.1} {:.1}L{:.1} {:.1}",
                p.0, p.1, g.0, g.1, h.0, h.1
            );
            d
        })
    });
    let mut smoke = String::new();
    for (i, a) in [170.0, 90.0, 10.0, 130.0, 50.0].iter().enumerate() {
        let p = turned(108.0, 0.0, -9.0, *a);
        let _ = write!(smoke, "<g transform=\"translate({:.0} {:.0})\"><circle class=\"gun{i}\" r=\"9\" {SKIN} opacity=\"0\"/></g>", p.0, p.1);
        let _ = writeln!(
            css,
            ".gun{i} {{ animation: puff 5s ease-out {:.1}s infinite backwards; }}",
            0.6 + i as f64
        );
    }
    format!(
        "<g transform=\"translate(0 44)\"><path d=\"M-88 0A88 33.4 0 0 0 88 0V16A88 33.4 0 0 1 -88 16Z\" {SOLID}/>\
         <path d=\"M0 -52L-88 0A88 33.4 0 0 0 88 0Z\" {SOLID}/><path d=\"M0 -52L-88 0A88 33.4 0 0 0 88 0Z\" {SKIN}/>\
         <path class=\"planks\" d=\"{planks}\"/>\
         <path d=\"M-20 -44V-60A20 6 0 0 1 20 -60V-44A20 6 0 0 1 -20 -44Z\" {SOLID}/><path d=\"M-26 -60L0 -86L26 -60A26 8 0 0 1 -26 -60Z\" {SOLID}/><path d=\"M-8 -50V-44M8 -50V-44M0 -49V-43\" {SEPIA}/>{smoke}</g>"
    )
}

fn ornithopter(css: &mut String) -> String {
    *css += "@keyframes flap { 0%, 100% { transform: rotate(-24deg) scaleY(1); } 45% { transform: rotate(20deg) scaleY(.72); } }\n.flap { animation: flap 2.4s ease-in-out infinite; }\n\
             @keyframes lift { 0%, 100% { transform: translateY(5px); } 50% { transform: translateY(-6px); } }\n.lift { animation: lift 2.4s ease-in-out infinite; }\n\
             @keyframes pedal { 50% { transform: translateY(9px); } }\n.pedal { animation: pedal 2.4s ease-in-out infinite; }\n";
    let wing = format!(
        "<g transform=\"translate(9 -22)\"><g class=\"flap\"><path d=\"M0 0C22 -34 54 -42 88 -20Q74 -6 70 14Q56 4 46 24Q34 12 22 30Q14 18 0 18Z\" {SKIN}/><path d=\"M36 -31L70 14M36 -31L46 24M20 -21L22 30M88 -20L36 -31\"/></g></g>"
    );
    format!(
        "<g class=\"lift\">{wing}<g transform=\"scale(-1 1)\">{wing}</g>\
         <path d=\"M0 40L-28 98Q0 110 28 98Z\" {SKIN}/><path d=\"M0 40L-10 104M0 40L10 104\" {SEPIA}/>\
         <path d=\"M-9 -30V44H9V-30Z\" {SOLID}/><circle cy=\"-40\" r=\"7\" {SOLID}/><path d=\"M0 -30V8M0 -22L-9 -10M0 -22L9 -10M0 8L-5 22M0 8L5 22\"/><g class=\"pedal\"><path d=\"M-9 24H9\"/></g></g>"
    )
}

fn cart(css: &mut String) -> String {
    turn(css, "roll", "ccw", 6.0);
    turn(css, "roll-s", "ccw", 6.0 * 14.0 / 36.0);
    turn(css, "coil", "cw", 12.0);
    let coil = (0..=60).fold(String::new(), |mut d, i| {
        let t = f64::from(i) / 60.0;
        let (x, y) = polar(3.0 + 17.0 * t, t * 1080.0);
        let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
        d
    });
    let spring = |x: i32| {
        format!("<g transform=\"translate({x} 2)\"><circle r=\"25\" {SOLID}/><g class=\"coil\"><path d=\"{coil}\"/><path d=\"{}\" {SEPIA}/></g></g>", spokes(22.0, 28.0, 20))
    };
    format!(
        "<path d=\"M-78 88L-66 36H76V60H-60M-66 36V60M-20 36V60M30 36V60\" {SEPIA}/>{}{}\
         <path d=\"M-28 -28L30 -28M-28 -28V2M30 -28V2\" {SEPIA}/>{}{}{}\
         <path class=\"flow\" d=\"M-95 104H95\" stroke-dasharray=\"22 10\" {SEPIA}/>",
        spring(-28),
        spring(30),
        cartwheel("roll", -30.0, 68.0, 36.0, 8),
        cartwheel("roll", 54.0, 68.0, 36.0, 8),
        cartwheel("roll-s", -80.0, 90.0, 14.0, 6)
    )
}

fn parachute(css: &mut String) -> String {
    *css += "@keyframes sway { 0%, 100% { transform: rotate(-6deg); } 50% { transform: rotate(6deg); } }\n.sway { transform-origin: 0 -120px; animation: sway 5s ease-in-out infinite; }\n";
    format!(
        "<path class=\"flow\" d=\"M-86 96V20M88 110V34M-60 120V84M58 124V92\" stroke-dasharray=\"10 22\" {SEPIA}/>\
         <g class=\"sway\"><path d=\"M-68 4L0 -86L-8 -14Z\" {SKIN} stroke-opacity=\".3\"/><path d=\"M70 0L0 -86L-8 -14Z\" {SKIN} stroke-opacity=\".3\"/>\
         <path d=\"M-68 4L0 -86L16 24Z\" {SKIN}/><path d=\"M16 24L0 -86L70 0Z\" {SKIN}/><path d=\"M-40 11L0 -86L-12 18M34 18L0 -86L52 9\" {SEPIA}/>\
         <path d=\"M-68 4L0 84M16 24L0 84M70 0L0 84M-8 -14L0 84\" stroke-opacity=\".45\"/>\
         <circle cy=\"88\" r=\"4.5\" {SOLID}/><path d=\"M0 93V107M0 96L-6 84M0 96L6 84M0 107L-4 120M0 107L4 120\"/></g>"
    )
}

fn bridge(css: &mut String) -> String {
    let deck = morph(css, "deck", 20, 12.0, |t| {
        // Swings out, rests, swings home, rests.
        let phase = (t * 2.0).min(2.0 - t * 2.0);
        let ease = ((phase * 1.5).min(1.0) * TAU / 4.0).sin().powi(2);
        let a = -62.0 + 74.0 * ease;
        let mut d = String::new();
        for y in [-9.0, 9.0] {
            let chord = |x: f64| 26.0 * (1.0 - ((x - 52.0) / 82.0).powi(2)).max(0.0);
            for k in 0..=8 {
                let x = -30.0 + 164.0 * f64::from(k) / 8.0;
                let p = turned(x, y, chord(x), a);
                let _ = write!(d, "{}{:.0} {:.1}", if k == 0 { 'M' } else { 'L' }, p.0, p.1);
            }
            for k in 0..=8 {
                let x = -30.0 + 164.0 * f64::from(k) / 8.0;
                let (p, q) = (turned(x, y, 0.0, a), turned(x, y, chord(x), a));
                let _ = write!(d, "M{:.0} {:.1}L{:.0} {:.1}", p.0, p.1, q.0, q.1);
            }
        }
        for (x1, y1, x2, y2) in [
            (-30.0, -9.0, 134.0, -9.0),
            (-30.0, 9.0, 134.0, 9.0),
            (-30.0, -9.0, -30.0, 9.0),
            (134.0, -9.0, 134.0, 9.0),
        ] {
            let (p, q) = (turned(x1, y1, 0.0, a), turned(x2, y2, 0.0, a));
            let _ = write!(d, "M{:.0} {:.1}L{:.0} {:.1}", p.0, p.1, q.0, q.1);
        }
        d
    });
    format!(
        "<g {SEPIA}><path d=\"M-95 74Q-60 66 -42 84T-20 124M-95 -4Q-64 -14 -34 -8T0 -62M72 -40Q58 -10 74 20T66 118\"/>\
         <path class=\"flow\" d=\"M18 -52Q34 -20 22 14T26 116M44 -46Q52 -14 46 22T48 118M2 22Q8 50 0 84T4 120\" stroke-dasharray=\"14 18\"/></g>\
         <g transform=\"translate(-52 40)\"><ellipse rx=\"24\" ry=\"9\" {SOLID}/><path d=\"M-24 0V14A24 9 0 0 0 24 14V0\" {SOLID}/><path class=\"deck\" d=\"{deck}\"/><path d=\"M0 0V-46\" stroke-width=\"2\"/></g>"
    )
}

/// Leonardo drew these to show why they cannot run on their own. Ours is geared.
fn overbalanced_wheel(css: &mut String) -> String {
    const SECS: f64 = 16.0;
    turn(css, "over", "cw", SECS);
    *css += "@keyframes weigh {";
    for k in 0..=24 {
        let a = 15.0 * f64::from(k);
        let (x, y) = polar(56.0 + 17.0 * a.to_radians().cos(), a);
        let _ = write!(
            css,
            "{:.2}%{{transform:translate({x:.1}px,{y:.1}px)}}",
            100.0 * f64::from(k) / 24.0
        );
    }
    *css += "}\n";
    let mut vanes = String::new();
    let mut balls = String::new();
    for i in 0..8 {
        let a = f64::from(i) * 45.0;
        let (p, c, q) = (polar(16.0, a), polar(54.0, a - 34.0), polar(82.0, a + 6.0));
        let _ = write!(
            vanes,
            "M{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
            p.0, p.1, c.0, c.1, q.0, q.1
        );
        let _ = writeln!(
            css,
            ".w{i} {{ animation: weigh {SECS}s linear {:.0}s infinite; }}",
            -f64::from(i) * SECS / 8.0 - 0.0
        );
        let at = polar(56.0 + 17.0 * a.to_radians().cos(), a);
        let _ = write!(balls, "<circle class=\"w{i}\" transform=\"translate({:.1} {:.1})\" r=\"6.5\" fill=\"#d6b370\" fill-opacity=\".75\" stroke=\"none\"/>", at.0, at.1);
    }
    format!(
        "<path d=\"M0 6L-44 118M0 6L44 118M-62 118H62\" {SEPIA}/><g transform=\"translate(0 6)\"><circle r=\"90\" {SKIN}/><circle r=\"82\"/><g class=\"over\"><path d=\"{vanes}\"/><circle r=\"16\" {SOLID}/><path d=\"{}\"/></g>{balls}</g>",
        spokes(0.0, 16.0, 4)
    )
}

fn knight(css: &mut String) -> String {
    *css += "@keyframes raise { 0%, 12%, 88%, 100% { transform: none; } 34%, 60% { transform: rotate(-112deg); } }\n@keyframes bend { 0%, 20%, 80%, 100% { transform: none; } 38%, 56% { transform: rotate(-58deg); } }\n\
             .raise { animation: raise 6s ease-in-out infinite; } .bend { animation: bend 6s ease-in-out infinite; }\n.left .raise, .left .bend { animation-delay: -3s; }\n\
             @keyframes visor { 0%, 30%, 72%, 100% { transform: none; } 40%, 62% { transform: translateY(-11px); } }\n.visor { animation: visor 6s ease-in-out infinite; }\n";
    let arm = format!(
        "<g transform=\"translate(30 -42)\"><g class=\"raise\"><path d=\"M-6 0L-5 36H5L7 0Z\" {SOLID}/><g transform=\"translate(0 38)\"><g class=\"bend\"><path d=\"M-5 0L-4 32H4L5 0Z\" {SOLID}/><circle cy=\"37\" r=\"5\" {SOLID}/></g><circle r=\"6\" {SOLID}/></g></g><circle r=\"9\" {SOLID}/><path d=\"{}\" {SEPIA}/></g>",
        spokes(3.0, 9.0, 8)
    );
    let leg = format!("<path d=\"M4 26L6 66H18L21 26ZM6 72L8 112H24V106L17 102L18 72Z\" {SOLID}/><circle cx=\"12\" cy=\"69\" r=\"6\" {SOLID}/>");
    format!(
        "{leg}<g transform=\"scale(-1 1)\">{leg}</g>\
         <path d=\"M-27 -50Q0 -40 27 -50L21 8Q0 16 -21 8Z\" {SOLID}/><path d=\"M-27 -50Q0 -40 27 -50L21 8Q0 16 -21 8Z\" {SKIN}/><path d=\"M0 -45V12\"/><path d=\"M-20 8L-25 30Q0 38 25 30L20 8\" {SOLID}/><path d=\"M-8 13L-10 33M8 13L10 33\"/>\
         <path d=\"M-15 -52V-74Q-14 -90 0 -92Q14 -90 15 -74V-52Q0 -46 -15 -52Z\" {SOLID}/><path d=\"M-10 -72H10\" stroke-width=\"2.4\"/><g class=\"visor\"><path d=\"M-16 -76H16L13 -62L0 -56L-13 -62Z\" {SOLID}/><path d=\"M-8 -70H8M-6 -66H6\"/></g>\
         {arm}<g class=\"left\" transform=\"scale(-1 1)\">{arm}</g>"
    )
}

fn paddle_boat(css: &mut String) -> String {
    turn(css, "paddle", "ccw", 5.0);
    *css += "@keyframes rock { 0%, 100% { transform: rotate(-1.8deg); } 50% { transform: rotate(1.8deg) translateY(2px); } }\n.rock { transform-origin: 0 80px; animation: rock 4s ease-in-out infinite; }\n";
    let blades = (0..8).fold(String::new(), |mut s, i| {
        let _ = write!(
            s,
            "<path transform=\"rotate({})\" d=\"M8 0H34M32 -6H46V6H32Z\" {SOLID}/>",
            i * 45
        );
        s
    });
    format!(
        "<g class=\"rock\"><path d=\"M-94 30Q-84 82 -48 88H52Q84 80 95 22Q60 46 -4 46Q-62 46 -94 30Z\" {SOLID}/><path d=\"M-94 30Q-84 82 -48 88H52Q84 80 95 22Q60 46 -4 46Q-62 46 -94 30Z\" {SKIN}/><path d=\"M-86 50Q-40 62 10 61T88 42M-74 68Q-30 76 14 75T76 62\" {SEPIA}/>\
         <path d=\"M-40 45V8M40 43V8M-46 8H46\" {SEPIA}/><path d=\"M-58 34L-30 8M58 32L30 8\" {SEPIA}/>\
         <g transform=\"translate(0 48)\"><g class=\"paddle\">{blades}</g><circle r=\"9\" {SOLID}/></g></g>\
         <path class=\"flow\" d=\"M-95 88q8 -7 16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t14 0\" stroke-dasharray=\"24 8\"/>\
         <path class=\"flow\" d=\"M-80 104q8 -6 16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0t16 0\" stroke-dasharray=\"16 16\" {SEPIA}/>"
    )
}

/// Every pebble on the wheel is two seconds behind the last, and one drops into
/// the box each time a pebble reaches the chute. Count pebbles, know the miles.
fn odometer(css: &mut String) -> String {
    turn(css, "mile", "ccw", 8.0);
    *css += "@keyframes carry { to { stroke-dashoffset: -12; } }\n.carry { animation: carry 24s linear infinite; }\n\
             @keyframes drop { 0% { opacity: 1; transform: none; } 24% { opacity: 1; transform: translateY(46px); } 34%, 100% { opacity: 0; transform: translateY(46px); } }\n.drop { animation: drop 2s cubic-bezier(.5,0,1,.6) infinite; }\n";
    format!(
        "<path d=\"M-36 62L94 36M-36 62L-20 -34M-20 -34H12\" {SEPIA}/>\
         <path d=\"M-34 -44V-36A46 13 0 0 0 58 -36V-44\" {SOLID}/><ellipse cx=\"12\" cy=\"-44\" rx=\"46\" ry=\"13\" {SOLID}/><ellipse cx=\"12\" cy=\"-44\" rx=\"12\" ry=\"3.4\"/>\
         <path class=\"carry\" d=\"M51 -44A39 10 0 0 1 -27 -44A39 10 0 0 1 51 -44\" pathLength=\"12\" stroke-dasharray=\"0 1\" stroke-width=\"6\" stroke=\"#d6b370\"/>\
         <path d=\"M12 -44V28M8 28H16\" stroke-width=\"2\"/><path d=\"M46 -22V-6M58 -22V-6\" {SEPIA}/>\
         <path d=\"M38 -4H68V26H38Z\" {SKIN}/><g transform=\"translate(52 -30)\"><circle class=\"drop\" r=\"3\" fill=\"#d6b370\" stroke=\"none\" opacity=\"0\"/></g>\
         {}<path class=\"flow\" d=\"M-95 108H95\" stroke-dasharray=\"22 10\" {SEPIA}/>",
        cartwheel("mile", -36.0, 62.0, 44.0, 10)
    )
}

fn anemometer(css: &mut String) -> String {
    *css += "@keyframes gust { 0%, 100% { transform: rotate(-6deg); } 18% { transform: rotate(-38deg); } 30% { transform: rotate(-26deg); } 46% { transform: rotate(-62deg); } 58% { transform: rotate(-48deg); } 70% { transform: rotate(-54deg); } 88% { transform: rotate(-12deg); } }\n.gust { animation: gust 7s ease-in-out infinite; }\n";
    let scale = (0..=14).fold(String::new(), |mut d, i| {
        let a = 90.0 - 5.0 * f64::from(i);
        let (p, q) = (
            polar(130.0, a),
            polar(if i % 2 == 0 { 120.0 } else { 125.0 }, a),
        );
        let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", p.0, p.1, q.0, q.1);
        d
    });
    let (a, b) = (polar(130.0, 90.0), polar(130.0, 20.0));
    format!(
        "<path d=\"M-62 118V-80H-22M-84 118H-30M-62 -50L-40 -80M-62 96L-78 118M-62 96L-46 118\" {SEPIA} stroke-width=\"1.6\"/>\
         <g transform=\"translate(-28 -72)\"><path d=\"M{:.1} {:.1}A130 130 0 0 0 {:.1} {:.1}{scale}\"/><g class=\"gust\"><path d=\"M0 0V74\" stroke-width=\"1.6\"/><path d=\"M-4 74H4V116H-4Z\" {SOLID}/><path d=\"M0 116V126\" stroke=\"#38bdf8\" stroke-opacity=\"1\" stroke-width=\"2\"/></g><circle r=\"4.5\" {SOLID}/></g>\
         <path class=\"flow\" d=\"M-94 -18H-40M-94 6H-44M-94 30H-36\" stroke-dasharray=\"18 14\" stroke-opacity=\".45\"/>",
        a.0, a.1, b.0, b.1
    )
}

/// Seen from above. One bank fires as a ripple, then the next rolls into place.
fn fan_of_guns(css: &mut String) -> String {
    *css += "@keyframes bank { 0%, 52% { transform: none; } 62% { transform: scaleY(.04); } 72%, 100% { transform: none; } }\n.bank { transform-origin: 0 6px; animation: bank 5s ease-in-out infinite; }\n";
    let (mut barrels, mut smoke) = (String::new(), String::new());
    for i in 0..11 {
        let k = f64::from(i) - 5.0;
        let _ = write!(
            barrels,
            "M{:.1} 46L{:.1} -48M{:.1} 46L{:.1} -48",
            k * 6.4 - 2.0,
            k * 16.0 - 3.0,
            k * 6.4 + 2.0,
            k * 16.0 + 3.0
        );
        let _ = write!(barrels, "M{:.1} -48H{:.1}", k * 16.0 - 3.0, k * 16.0 + 3.0);
        let _ = write!(smoke, "<g transform=\"translate({:.0} -58)\"><circle class=\"s{i}\" r=\"8\" {SKIN} opacity=\"0\"/></g>", k * 17.5);
        let _ = writeln!(
            css,
            ".s{i} {{ animation: puff 5s ease-out {:.2}s infinite backwards; }}",
            0.5 + 0.13 * f64::from(i)
        );
    }
    format!(
        "<g {SEPIA}><path d=\"M-84 28H84M-12 50L-5 120H5L12 50M-10 82H10\"/><rect x=\"-90\" y=\"2\" width=\"9\" height=\"52\" rx=\"3\"/><rect x=\"81\" y=\"2\" width=\"9\" height=\"52\" rx=\"3\"/></g>\
         <g class=\"bank\"><path d=\"M-36 38H36V52H-36ZM-62 -8L62 -8L58 4L-58 4Z\" {SOLID}/><path d=\"{barrels}\"/></g>{smoke}"
    )
}

/// Seen from above: the gates point upstream, so the river itself seals them.
fn canal_lock(css: &mut String) -> String {
    *css += "@keyframes gate { 0%, 6% { transform: none; } 24%, 74% { transform: rotate(65deg); } 92%, 100% { transform: none; } }\n.gate { animation: gate 12s ease-in-out infinite; }\n\
             @keyframes barge { 0% { opacity: 0; transform: translateY(84px); } 8%, 22% { opacity: 1; transform: translateY(76px); } 72% { opacity: 1; transform: translateY(-66px); } 80%, 100% { opacity: 0; transform: translateY(-76px); } }\n.barge { animation: barge 12s ease-in-out infinite; }\n";
    let hatch = (0..14).fold(String::new(), |mut d, i| {
        let y = -86 + i * 15;
        let _ = write!(d, "M52 {y}l12 -8M-52 {y}l-12 -8");
        d
    });
    let gate = format!("<g transform=\"translate(52 22)\"><g class=\"gate\"><path d=\"M0 -3L-51 -25L-53 -19L-2 4Z\" {SOLID}/><path d=\"M-14 -8L-17 -3M-28 -14L-31 -9M-41 -20L-44 -15\"/></g><circle r=\"4.5\" {SOLID}/></g>");
    format!(
        "<path d=\"M52 -90V122M-52 -90V122\"/><path d=\"{hatch}\" {SEPIA}/>\
         <path class=\"flow\" d=\"M-34 -88V-14M-12 -88V-20M12 -88V-20M34 -88V-14\" stroke-dasharray=\"12 20\" {SEPIA}/><path d=\"M-34 60V74M-10 88V104M16 58V70M36 92V106\" {SEPIA}/>\
         <path class=\"barge\" transform=\"translate(0 76)\" d=\"M0 -28Q14 -14 12 10L9 28H-9L-12 10Q-14 -14 0 -28ZM-11 0H11M-11 12H11\" {SOLID}/>\
         {gate}<g transform=\"scale(-1 1)\">{gate}</g>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stage always shows exactly one machine, and over a tour shows all.
    #[test]
    fn the_tour_fills_every_stage() {
        let mut seen = [[false; MACHINES.len()]; STAGES.len()];
        for tick in 0..(TOUR as u32 * 2) {
            let t = f64::from(tick) / 2.0 + 0.25;
            let mut on = [0; STAGES.len()];
            for i in 0..MACHINES.len() {
                if let Some(s) = stage_at(i, t) {
                    on[s] += 1;
                    seen[s][i] = true;
                }
            }
            assert_eq!(on, [1; STAGES.len()], "at {t}s");
        }
        assert!(seen.iter().flatten().all(|s| *s));
    }
}
