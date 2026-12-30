//! Writes a small git repository whose models change over several commits, to try the app on.
//! Usage: cargo run --example sample -- <new folder>

use facet_engine::mesh::{Flat, soup};
use facet_engine::shapes::{Hole, ball, block, join, plate};
use std::path::Path;
use std::process::Command;
use std::{env, fs};

const CORNERS: [[f64; 2]; 4] = [[-32., -17.], [32., -17.], [-32., 17.], [32., 17.]];

struct Bracket {
    /// The height of the round part and the radius of its hole.
    boss: f64,
    bore: f64,
    holes: Vec<[f64; 2]>,
    ribs: bool,
}

impl Bracket {
    fn shape(&self) -> Flat {
        const THICK: f64 = 8.;
        let screws = self.holes.iter().map(|&[x, y]| Hole { x, y, r: 3.2, n: 40 });
        let bore = Hole { x: 0., y: 0., r: self.bore, n: 72 };
        let base = plate(80., 50., THICK, &screws.chain([bore]).collect::<Vec<_>>(), 1);
        let boss = plate(28., 28., self.boss, &[bore], 1).shifted([0., 0., THICK]);
        let ribs = [-1., 1.].map(|side| block(22., 5., 15.).shifted([side * 25., 0., THICK + 7.5]));
        join(&[vec![base, boss], if self.ribs { ribs.to_vec() } else { vec![] }].concat())
    }
}

/// A ball with a brow that is raised by `amount`.
fn face(amount: f64) -> Flat {
    const BROW: [f64; 3] = [9., 14., 11.];
    let mut f = ball(20., 160, 80);
    for p in f.pos.chunks_exact_mut(3) {
        let far: f64 = (0..3).map(|k| (f64::from(p[k]) - BROW[k]).powi(2)).sum();
        let grow = 1. + 0.12 * (f64::from(p[0]) * 0.22).sin() * (f64::from(p[1]) * 0.19).cos() + amount * (-far / 16.).exp();
        p.iter_mut().for_each(|x| *x *= grow as f32);
    }
    f
}

fn stl(f: &Flat) -> Vec<u8> {
    let points = soup(f);
    let mut out = vec![0; 80];
    out.extend((points.len() as u32 / 9).to_le_bytes());
    for t in points.chunks_exact(9) {
        out.extend([0; 12]);
        out.extend(t.iter().flat_map(|x| x.to_le_bytes()));
        out.extend([0; 2]);
    }
    out
}

fn git(folder: &Path, day: usize, args: &[&str]) {
    let date = format!("2026-12-{day:02}T12:00:00+01:00");
    let who = ["-c", "user.name=Mara Lind", "-c", "user.email=mara@example.com"];
    let done = Command::new("git").args(who).args(args).current_dir(folder).env("GIT_AUTHOR_DATE", &date).env("GIT_COMMITTER_DATE", &date).status();
    assert!(done.expect("git is installed").success(), "git {args:?} failed");
}

fn main() {
    let folder = env::args().nth(1).expect("name a new folder");
    let folder = Path::new(&folder);
    fs::create_dir_all(folder.parent().unwrap_or(folder)).unwrap();
    fs::create_dir(folder).expect("the folder is new");
    git(folder, 1, &["init", "-q", "-b", "main"]);

    let moved = vec![CORNERS[0], [32.3, -17.], CORNERS[2], CORNERS[3]];
    let bracket = |boss, bore, holes: &[[f64; 2]], ribs| Bracket { boss, bore, holes: holes.to_vec(), ribs }.shape();
    let versions = [
        ("First plate and boss", "bracket.stl", bracket(16., 7., &[], false)),
        ("Add mounting holes", "bracket.stl", bracket(16., 7., &CORNERS, false)),
        ("Raise boss for the longer bearing", "bracket.stl", bracket(22., 7., &CORNERS, false)),
        ("Stiffening ribs", "bracket-v2.stl", bracket(22., 7., &CORNERS, true)),
        ("Nudge front right hole by 0.3 mm to match the frame", "bracket-v2.stl", bracket(22., 7., &moved, true)),
        ("Open bore to 8 mm", "bracket-v2.stl", bracket(22., 8., &moved, true)),
        ("Face base mesh", "face.stl", face(0.)),
        ("Sculpt: raise the brow", "face.stl", face(0.03)),
        ("Sculpt: go further", "face.stl", face(0.12)),
    ];
    for (i, (message, name, shape)) in versions.iter().enumerate() {
        let old = folder.join("bracket.stl");
        if *name == "bracket-v2.stl" && old.exists() {
            fs::remove_file(old).unwrap();
        }
        fs::write(folder.join(name), stl(shape)).unwrap();
        git(folder, i + 2, &["add", "-A"]);
        git(folder, i + 2, &["commit", "-q", "-m", message]);
    }
    // An edit that is not committed yet.
    fs::write(folder.join("bracket-v2.stl"), stl(&bracket(24., 8., &moved, true))).unwrap();
}
