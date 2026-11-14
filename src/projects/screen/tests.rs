use super::*;
use crate::input::Event;
use crate::projects::registry::tests::Tree;
use crate::projects::select::tests::proj;
use crate::ui::PreviewTerm;
use std::collections::VecDeque;

/// Scripted events, a fixed size, a canned answer for the free path, and every frame kept.
struct Script {
    inner: PreviewTerm,
    q: VecDeque<Event>,
    answer: String,
    asked: usize,
}

impl Term for Script {
    fn size(&mut self) -> (usize, usize) {
        (80, 24)
    }
    fn paint(&mut self, lines: &[String]) {
        self.inner.paint(lines);
    }
    fn wait(&mut self, _s: (usize, usize)) -> Result<Event, UiStop> {
        self.q.pop_front().ok_or(UiStop::KeysExhausted)
    }
    fn record_time(&self) -> Option<u64> {
        None
    }
    fn drain(&mut self) {}
    fn logger(&self) -> &crate::log::Logger {
        self.inner.logger()
    }
    fn read_line(&mut self, _prompt: &str) -> String {
        self.asked += 1;
        self.answer.clone()
    }
}

fn key(k: &str) -> Event {
    Event::Key(crate::input::scripted_key(k).unwrap())
}

fn keys(ks: &[&str]) -> Vec<Event> {
    ks.iter().map(|k| key(k)).collect()
}

struct Fx {
    tree: Tree,
    alpha: String,
    beta: String,
    cwd: String,
    projects: Vec<Project>,
}

fn fx() -> Fx {
    let t = Tree::new("screen");
    let alpha = t.dir(r"root\alpha");
    let beta = t.dir(r"root\beta");
    let cwd = t.dir("cwd");
    let projects = vec![
        Project {
            last_activity_ms: Some(2_000),
            ..proj("A", &alpha, "alpha")
        },
        Project {
            last_activity_ms: Some(1_000),
            ..proj("B", &beta, "beta")
        },
    ];
    Fx {
        tree: t,
        alpha,
        beta,
        cwd,
        projects,
    }
}

fn clock() -> i64 {
    10_000
}

fn drive_with(ps: &[Project], cwd: &str, initial: &str, events: Vec<Event>, answer: &str) -> (Option<ProjectChoice>, Script) {
    let mut t = Script {
        inner: PreviewTerm::new((80, 24), VecDeque::new(), true),
        q: events.into(),
        answer: answer.into(),
        asked: 0,
    };
    let c = clock;
    let out = run_screen(&mut t, ps, Path::new(cwd), initial, Style { color: false, ascii: true }, &c).unwrap();
    (out, t)
}

fn project_frames(f: &Fx, timings: crate::timing::Timings) -> Vec<Vec<String>> {
    let mut t = Script {
        inner: PreviewTerm::new((80, 24), VecDeque::new(), true).with_logger(crate::log::Logger::silent(timings)),
        q: keys(&["s", "Enter"]).into(),
        answer: String::new(),
        asked: 0,
    };
    let c = clock;
    let out = run_screen(
        &mut t,
        &f.projects,
        Path::new(&f.cwd),
        "new",
        Style { color: false, ascii: true },
        &c,
    )
    .unwrap();
    assert!(out.is_some());
    t.inner.frames.unwrap()
}

#[test]
fn debug_mode_draws_the_project_screen_exactly_as_off() {
    let f = fx();
    let on = crate::timing::Timings::on(std::time::Instant::now());
    assert_eq!(project_frames(&f, on), project_frames(&f, crate::timing::Timings::default()));
}

fn drive(f: &Fx, ks: &[&str]) -> Option<ProjectChoice> {
    drive_with(&f.projects, &f.cwd, "new", keys(ks), "").0
}

#[test]
fn enter_hotkeys_and_escape() {
    let f = fx();
    let p1 = drive(&f, &["s", "Enter"]).unwrap();
    assert_eq!(
        (p1.path.as_str(), p1.action.as_str(), p1.slug.as_str(), p1.how.as_str()),
        (f.alpha.as_str(), "new", "A", "enter")
    );
    let p2 = drive(&f, &["s", "s", "c"]).unwrap();
    assert_eq!(
        (p2.path.as_str(), p2.action.as_str(), p2.slug.as_str()),
        (f.beta.as_str(), "continue", "B")
    );
    assert_eq!(drive(&f, &["r"]).unwrap().action, "resume");
    assert_eq!(drive(&f, &["t"]).unwrap().action, "worktree");
    assert!(drive(&f, &["Escape"]).is_none());
    let p5 = drive(&f, &["Enter"]).unwrap();
    assert_eq!((p5.path.as_str(), p5.slug.as_str()), (f.cwd.as_str(), ""));
    let variant = format!("{}/", f.alpha.replace('\\', "/").to_uppercase());
    assert_eq!(drive_with(&f.projects, &variant, "new", keys(&["Enter"]), "").0.unwrap().slug, "A");
}

#[test]
fn the_filter_owns_the_keys_and_parks_on_its_match() {
    let f = fx();
    assert_eq!(drive(&f, &["/", "e", "t", "a", "Enter", "Enter"]).unwrap().path, f.beta);
    assert!(drive(&f, &["/", "c", "Escape", "Escape"]).is_none(), "c edits the filter");
    assert_eq!(
        drive(&f, &["/", "z", "Escape", "Enter"]).unwrap().path,
        f.cwd,
        "first Escape clears"
    );
    assert!(drive(&f, &["/", "z", "Escape", "Escape"]).is_none());
    let mut chars: Vec<String> = vec!["/".into()];
    chars.extend(f.alpha.chars().map(String::from));
    chars.extend(["Enter".into(), "Enter".into()]);
    let ks: Vec<&str> = chars.iter().map(String::as_str).collect();
    assert_eq!(drive(&f, &ks).unwrap().path, f.alpha, "a full path as the filter");
}

#[test]
fn the_filter_keeps_short_name_and_bracket_chars() {
    let t = Tree::new("screen-odd");
    let odd = t.dir(r"RUNNER~1\app (x86)+c@home");
    let cwd = t.dir("cwd");
    let projects = vec![proj("O", &odd, "odd")];
    let mut ks: Vec<String> = vec!["/".into()];
    ks.extend(odd.chars().map(String::from));
    ks.extend(["Enter".into(), "Enter".into()]);
    let refs: Vec<&str> = ks.iter().map(String::as_str).collect();
    let picked = drive_with(&projects, &cwd, "new", keys(&refs), "").0;
    assert_eq!(picked.map(|p| p.path), Some(odd), "a path with ~, brackets, + and @ as the filter");
}

#[test]
fn a_cwd_that_is_a_project_runs_there_and_parks_first() {
    let f = fx();
    let p = drive_with(&f.projects, &f.beta, "new", keys(&["Enter"]), "").0.unwrap();
    assert_eq!((p.path.as_str(), p.slug.as_str()), (f.beta.as_str(), "B"));
    assert_eq!(
        drive_with(&f.projects, &f.beta, "new", keys(&["s", "Enter"]), "").0.unwrap().path,
        f.alpha
    );
    let betamax = f.tree.dir(r"root\betamax");
    let mut ps = f.projects.clone();
    ps.push(proj("BM", &betamax, "betamax"));
    let parked = drive_with(&ps, &f.beta, "new", keys(&["/", "e", "t", "a", "Enter", "Enter"]), "")
        .0
        .unwrap();
    assert_eq!(parked.path, f.beta, "the cwd row's match wins the park");
    let other = drive_with(&f.projects, &f.beta, "new", keys(&["/", "a", "l", "p", "Enter", "Enter"]), "")
        .0
        .unwrap();
    assert_eq!(other.path, f.alpha);
}

#[test]
fn the_free_path_is_read_checked_and_resolved() {
    let f = fx();
    let (miss, t) = drive_with(
        &f.projects,
        &f.cwd,
        "new",
        keys(&["s", "s", "s", "Enter", "Escape"]),
        r"C:\this-path-does-not-really-exist-9f3a",
    );
    assert!(miss.is_none());
    assert_eq!(t.asked, 1);
    let scratch = f.tree.dir("free");
    let hit = drive_with(
        &f.projects,
        &f.cwd,
        "new",
        keys(&["s", "s", "s", "Enter", "Escape"]),
        &format!("\"{scratch}\""),
    )
    .0
    .unwrap();
    assert_eq!((hit.path.as_str(), hit.slug.as_str()), (scratch.as_str(), ""));
    let resumed = drive_with(
        &f.projects,
        &f.cwd,
        "new",
        keys(&["RightArrow", "RightArrow", "s", "s", "s", "Enter", "Escape"]),
        &scratch,
    )
    .0
    .unwrap();
    assert_eq!((resumed.action.as_str(), resumed.path.as_str()), ("resume", scratch.as_str()));
    let d = drive_with(&f.projects, &f.cwd, "new", keys(&["s", "s", "s", "d", "Enter"]), &scratch)
        .0
        .unwrap();
    assert_eq!(d.action, "continue", "d steps the field on the free-path row too");
}

#[test]
fn a_vanished_row_is_refused_and_the_hotkey_still_sets_the_field() {
    let f = fx();
    let gone = f.tree.0.join("vanished").to_string_lossy().into_owned();
    let ps = vec![proj("V", &gone, "vanished")];
    assert!(drive_with(&ps, &f.cwd, "new", keys(&["s", "Enter", "Escape"]), "").0.is_none());
    for (k, want) in [("t", "worktree"), ("c", "continue"), ("r", "resume")] {
        let (out, t) = drive_with(&ps, &gone, "new", keys(&[k, "Escape"]), "");
        assert!(out.is_none());
        let frames = t.inner.frames.unwrap();
        let second = frames[1].join("\n");
        assert!(second.contains(&format!("[{want}]")), "{k}: the field the press left behind");
        assert!(second.contains("path not found"), "{k}: the notice");
    }
}

#[test]
fn the_action_field_steps_from_any_row_and_wraps() {
    let f = fx();
    let a1 = drive(&f, &["s", "RightArrow", "Enter"]).unwrap();
    assert_eq!((a1.action.as_str(), a1.path.as_str()), ("continue", f.alpha.as_str()));
    assert_eq!(drive(&f, &["RightArrow", "RightArrow", "Enter"]).unwrap().action, "resume");
    assert_eq!(
        drive(&f, &["RightArrow", "RightArrow", "RightArrow", "RightArrow", "Enter"])
            .unwrap()
            .action,
        "new"
    );
    assert_eq!(drive(&f, &["LeftArrow", "Enter"]).unwrap().action, "worktree");
    assert_eq!(
        drive_with(&f.projects, &f.cwd, "resume", keys(&["Enter"]), "").0.unwrap().action,
        "resume"
    );
    assert_eq!(
        drive_with(&f.projects, &f.cwd, "rm -rf", keys(&["Enter"]), "").0.unwrap().action,
        "new"
    );
    assert_eq!(
        drive_with(&f.projects, &f.cwd, "RESUME", keys(&["RightArrow", "Enter"]), "")
            .0
            .unwrap()
            .action,
        "worktree"
    );
    let d = drive(&f, &["s", "d", "Enter"]).unwrap();
    assert_eq!((d.action.as_str(), d.path.as_str()), ("continue", f.alpha.as_str()));
    assert_eq!(drive(&f, &["s", "a", "Enter"]).unwrap().action, "worktree");
}

#[test]
fn down_stops_at_the_free_path_row() {
    let f = fx();
    let (out, t) = drive_with(&f.projects, &f.cwd, "new", keys(&["s", "s", "s", "s", "s", "w", "Escape"]), "");
    assert!(out.is_none());
    let frames = t.inner.frames.unwrap();
    assert_eq!(frames.len(), 7);
    let cursor_line = |i: usize| frames[i].iter().position(|l| l.contains(" > ")).unwrap();
    assert_eq!(cursor_line(3), cursor_line(4));
    assert_eq!(cursor_line(4), cursor_line(5));
    assert!(cursor_line(6) < cursor_line(5));
}

#[test]
fn ctrl_c_and_an_uppercase_hotkey() {
    let f = fx();
    let ctrl_c = KeyPress {
        vk: vk::C,
        ctrl: true,
        ch: '\u{3}',
        ..KeyPress::default()
    };
    assert!(drive_with(&f.projects, &f.cwd, "new", vec![Event::Key(ctrl_c)], "").0.is_none());
    let upper_c = KeyPress {
        vk: vk::C,
        ch: 'C',
        ..KeyPress::default()
    };
    let picked = drive_with(&f.projects, &f.cwd, "new", vec![Event::Key(upper_c), key("Escape")], "").0;
    assert_eq!(
        picked.map(|p| p.action),
        Some("continue".to_owned()),
        "Caps Lock's 'C' (psmux drops the flag) is still the continue hotkey"
    );
}

#[test]
fn hidden_rows_are_reached_through_the_filter() {
    let f = fx();
    let probe = f.tree.dir(r"temp\probe-1");
    let job = f.tree.dir(r"p\jobs\1\tmp\w585");
    let mut ps = f.projects.clone();
    ps.push(Project {
        hidden: true,
        ..proj("T", &probe, "probe-1")
    });
    ps.push(Project {
        hidden: true,
        ..proj("J", &job, "w585")
    });
    let picked = drive_with(&ps, &f.cwd, "new", keys(&["/", "w", "5", "8", "Enter", "Enter"]), "")
        .0
        .unwrap();
    assert_eq!((picked.path.as_str(), picked.slug.as_str()), (job.as_str(), "J"));
    let stepped = drive_with(&ps, &f.cwd, "new", keys(&["s", "s", "s", "Enter"]), &probe).0.unwrap();
    assert_eq!(stepped.path, probe, "the unfiltered list does not show the hidden rows");
}
