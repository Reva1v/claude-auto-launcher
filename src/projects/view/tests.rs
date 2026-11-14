#![expect(clippy::many_single_char_names, reason = "short fixture names")]

use super::*;
use crate::layout::display_width;
use crate::projects::select::tests::proj;
use std::path::Path;

const NOW: i64 = 1_789_560_000_000;
const MIN: i64 = 60_000;

fn golden_projects() -> Vec<Project> {
    let p = |name: &str, path: &str, wt: bool, ago: i64| Project {
        worktree: wt.then(|| "feature".to_owned()),
        last_activity_ms: Some(NOW - ago),
        ..proj(name, path, name)
    };
    vec![
        p("alpha", r"C:\Users\sample\Desktop\Projects\alpha", false, 4 * MIN),
        p(
            "beta-service",
            r"C:\Users\sample\Desktop\Projects\workspace\beta-service",
            false,
            8 * 60 * MIN,
        ),
        p(
            "gamma",
            r"C:\Users\sample\Desktop\Projects\gamma.worktrees\feature",
            true,
            3 * 1440 * MIN,
        ),
        p("delta", r"D:\src\delta", false, 23 * 1440 * MIN),
    ]
}

fn view<'a>(ps: &'a [Project], index: usize, cwd: &'a str, w: usize, h: usize) -> ProjectView<'a> {
    ProjectView {
        projects: ps,
        index,
        filter: "",
        typing: false,
        cwd,
        width: w,
        height: h,
        now_ms: NOW,
        style: Style {
            color: false,
            ascii: false,
        },
        notice: "",
        action: "new",
    }
}

fn golden(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/wide-frames")
        .join(format!("{name}.txt"));
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

fn text(f: &Frame) -> String {
    f.lines.join("\n")
}

fn plain(f: &Frame) -> Vec<String> {
    f.lines.iter().map(|l| theme::remove_ansi_color(l)).collect()
}

/// Where things landed, read back off the drawn lines: the list rows, the action row and the
/// footer below the box.
struct Layout {
    ys: Vec<usize>,
    action_y: usize,
    footer_lines: usize,
}

/// A box line without its borders.
fn inner(l: &str) -> String {
    let n = l.chars().count();
    l.chars().skip(1).take(n.saturating_sub(2)).collect()
}

fn layout(f: &Frame, width: usize) -> Layout {
    let p = plain(f);
    let bottom = p.iter().rposition(|l| l.starts_with('\u{2570}') || l.starts_with('+')).unwrap();
    let action_y = p.iter().position(|l| inner(l).starts_with("   action")).unwrap();
    let detail = usize::from(width < TWO_PANE_WIDTH);
    let ys = (1..action_y - detail).filter(|y| !inner(&p[*y]).trim().is_empty()).collect();
    Layout {
        ys,
        action_y,
        footer_lines: p.len() - 1 - bottom,
    }
}

/// The index in `all` of the row drawn on `line`.
fn row_index(all: &[Row], line: &str) -> usize {
    all.iter()
        .position(|r| line.contains(&format!("{} ", r.name)) || line.trim_end().ends_with(&r.name))
        .unwrap()
}

#[test]
fn golden_project_100x30() {
    let ps = golden_projects();
    let f = project_frame(&view(&ps, 1, r"C:\Users\sample\here", 100, 30));
    assert_eq!(text(&f), golden("project-100x30"));
}

#[test]
fn golden_project_120x30_color() {
    let ps = golden_projects();
    let f = project_frame(&ProjectView {
        action: "continue",
        style: Style { color: true, ascii: false },
        ..view(&ps, 2, r"C:\Users\sample\here", 120, 30)
    });
    assert_eq!(text(&f), golden("project-120x30-color"));
}

fn many(n: usize, prefix: &str) -> Vec<Project> {
    (1..=n)
        .map(|i| Project {
            last_activity_ms: Some(NOW - i64::try_from(i).unwrap() * MIN),
            ..proj(&format!("S{i}"), &format!(r"C:\w\{prefix}{i}"), &format!("{prefix}-{i}"))
        })
        .collect()
}

#[test]
fn task6_rows_map_footer_and_cwd_path() {
    let ps = vec![
        Project {
            last_activity_ms: Some(NOW - 2 * MIN),
            ..proj("A", r"C:\w\alpha", "alpha")
        },
        Project {
            last_activity_ms: Some(NOW - 1440 * MIN),
            ..proj("B", r"C:\w\beta", "beta")
        },
    ];
    let f = project_frame(&view(&ps, 0, r"C:\somewhere", 78, 24));
    let t = text(&f);
    for s in [
        "alpha",
        "current directory",
        "enter a path",
        "continue",
        "[t] worktree",
        r"C:\somewhere",
    ] {
        assert!(t.contains(s), "{s}");
    }
    let l = layout(&f, 78);
    assert_eq!((l.ys.len(), l.ys[0]), (4, 1));
    assert!(plain(&f)[1].contains("current directory"), "the list opens at its start");
    assert_eq!(
        f.lines
            .iter()
            .filter(|x| ["alpha", "beta", "current directory", "enter a path"].iter().any(|s| x.contains(s)))
            .count(),
        4
    );
    let filtered = project_frame(&ProjectView {
        filter: "alpha",
        ..view(&ps, 0, r"C:\somewhere", 78, 24)
    });
    assert_eq!(layout(&filtered, 78).ys.len(), 3);
    assert!(text(&filtered).contains("1 known") && text(&filtered).contains("filter: alpha"));
    let small = project_frame(&view(&ps, 0, r"C:\somewhere", 50, MIN_HEIGHT - 1));
    assert!(small.lines.iter().any(|x| x.contains(&format!("need {MIN_WIDTH}x{MIN_HEIGHT}"))));
    assert!(text(&project_frame(&view(&[], 0, r"C:\somewhere", 78, 24))).contains("current directory"));
}

#[test]
fn a_scrolled_list_maps_its_real_start() {
    let ps = many(30, "scrollproj");
    let f = project_frame(&view(&ps, 29, r"C:\somewhere", 78, 24));
    let l = layout(&f, 78);
    assert_eq!((l.ys[0], l.ys.len()), (1, 16));
    let all = project_rows(&ps, "", r"C:\somewhere");
    assert_eq!(row_index(&all, &plain(&f)[l.ys[0]]), 16, "the window starts at its real row");
}

#[test]
fn min_height_frame_is_real_and_leaves_headroom() {
    let ps = many(30, "project");
    let f = project_frame(&view(&ps, 0, r"C:\somewhere", 50, MIN_HEIGHT));
    assert!(text(&f).contains("known"));
    assert!(f.lines.len() < MIN_HEIGHT);
    let big = many(40, "project-name");
    let fit = project_frame(&ProjectView {
        action: "worktree",
        ..view(&big, 5, r"C:\x", 50, MIN_HEIGHT)
    });
    assert!(fit.lines.len() < MIN_HEIGHT && text(&fit).contains("[worktree]"));
    let tall = project_frame(&ProjectView {
        action: "worktree",
        ..view(&big, 5, r"C:\x", 50, 200)
    });
    assert!(tall.lines.len() > fit.lines.len());
}

#[test]
fn long_path_and_long_name_keep_the_age() {
    let deep = Project {
        last_activity_ms: Some(NOW - 5 * MIN),
        ..proj("L", &format!(r"C:\{}end", r"deepfolder\".repeat(30)), "longname")
    };
    assert!(text(&project_frame(&view(&[deep], 0, r"C:\x", 78, 24))).contains("5 min"));
    let long = Project {
        last_activity_ms: Some(NOW - 5 * MIN),
        ..proj("N", r"C:\p", &"n".repeat(60))
    };
    assert!(text(&project_frame(&view(&[long], 0, r"C:\x", 50, 24))).contains("5 min"));
}

#[test]
fn narrow_detail_lines_middle_cut_and_keep_the_leaf() {
    let root = r"C:\Users\sample\Desktop\Projects\workspace\services";
    let ps = vec![
        Project {
            last_activity_ms: Some(NOW - 5 * MIN),
            ..proj("d4a", &format!(r"{root}\alpha"), "alpha")
        },
        Project {
            last_activity_ms: Some(NOW - 5 * MIN),
            ..proj("d4b", &format!(r"{root}\beta"), "alpha")
        },
    ];
    let line = |i: usize| {
        let f = project_frame(&view(&ps, i, r"C:\x", 50, 20));
        plain(&f)[layout(&f, 50).action_y - 1].clone()
    };
    let (a, b) = (line(1), line(2));
    assert!(a != b && a.contains('\u{2026}'));
    assert!(a.contains(r"\alpha") && b.contains(r"\beta") && a.contains(r"C:\") && b.contains(r"C:\"));
}

#[test]
fn action_field_radio_row_and_compact_form() {
    let ps = vec![proj("A", r"C:\w\alpha", "alpha"), proj("B", r"C:\w\beta", "beta")];
    let f = project_frame(&ProjectView {
        action: "resume",
        ..view(&ps, 0, r"C:\cwd", 80, 24)
    });
    let line = &f.lines[layout(&f, 80).action_y];
    assert!(
        line.contains("action  \u{25CB} new \u{25CB} continue \u{25CF} [resume] \u{25CB} worktree"),
        "{line}"
    );
    assert!(text(&f).contains(" \u{276F} current directory"));
    let n = project_frame(&ProjectView {
        action: "resume",
        ..view(&ps, 0, r"C:\cwd", 50, 24)
    });
    let nl = &n.lines[layout(&n, 50).action_y];
    assert!(nl.contains("new continue [resume] worktree") && !nl.contains('\u{25CF}'), "{nl}");
    let case = project_frame(&ProjectView {
        action: "RESUME",
        ..view(&ps, 0, r"C:\cwd", 80, 24)
    });
    assert!(text(&case).contains("\u{25CF} [resume]"));
    assert_eq!(step_project_action("RESUME", 1), "worktree");
    assert_eq!(step_project_action("ReSuMe", 0), "resume");
    assert_eq!(step_project_action("new", -1), "worktree");
    assert_eq!(step_project_action("not-an-action", 0), "new");
    let f80 = project_frame(&view(&ps, 0, r"C:\cwd", 80, 24));
    assert!(
        !text(&f80).contains("a/d action") && text(&f80).contains("[esc] back"),
        "a footer too wide keeps its buttons only"
    );
    assert_eq!(layout(&f80, 80).footer_lines, 2);
}

#[test]
fn footer_lights_the_selected_action() {
    let ps = vec![proj("A", r"C:\w\alpha", "alpha")];
    let lit = format!("{}{} r ", theme::ACCENT_BG, theme::ACCENT_FG);
    let color = Style { color: true, ascii: false };
    let r = project_frame(&ProjectView {
        action: "resume",
        style: color,
        ..view(&ps, 0, r"C:\cwd", 80, 24)
    });
    assert!(text(&r).contains(&lit));
    let n = project_frame(&ProjectView {
        style: color,
        ..view(&ps, 0, r"C:\cwd", 80, 24)
    });
    assert!(
        !text(&n).contains(&format!("{}{}", theme::ACCENT_BG, theme::ACCENT_FG)),
        "new lights nothing"
    );
}

#[test]
fn title_shows_typing_and_notice() {
    let ps = vec![proj("A", r"C:\w\alpha", "alpha")];
    let t = project_frame(&ProjectView {
        filter: "al",
        typing: true,
        ..view(&ps, 0, r"C:\cwd", 100, 24)
    });
    assert!(text(&t).contains("filter: al_"));
    let n = project_frame(&ProjectView {
        notice: "path not found",
        ..view(&ps, 0, r"C:\cwd", 100, 24)
    });
    assert!(text(&n).contains("path not found"));
    assert!(!text(&project_frame(&view(&ps, 0, r"C:\cwd", 100, 24))).contains("path not found"));
}

#[test]
fn task9_separators_detail_line_and_dim_paths() {
    let ps = vec![proj("A", r"C:\w\alpha", "alpha"), proj("B", r"C:\w\beta", "beta")];
    let f = project_frame(&view(&ps, 0, r"C:\Users\sample\here", 80, 24));
    let body = plain(&f);
    let l = layout(&f, 80);
    let ys = l.ys.clone();
    let blank = |s: &str| s.chars().skip(1).take(s.chars().count() - 2).all(|c| c == ' ');
    assert!(body[ys[0]].contains("current directory") && blank(&body[ys[0] + 1]));
    assert!(body[ys[1]].contains("alpha"));
    assert!(body[ys[3]].contains("enter a path") && blank(&body[ys[3] - 1]));
    assert_eq!(ys.len(), 4);
    let ay = l.action_y;
    assert_eq!(ys[3], ay - 2);
    assert!(body[ay - 1].contains(r"C:\Users\sample\here") && body[ay].contains("action"));
    assert_eq!(f.lines.len(), 4 + 2 + 1 + 1 + 2 + l.footer_lines, "the line accounting");
    let c = project_frame(&ProjectView {
        style: Style { color: true, ascii: false },
        ..view(&ps, 1, r"C:\x", 80, 24)
    });
    let cl = layout(&c, 80);
    let cy = cl.action_y;
    assert!(c.lines[cy - 1].contains(&format!("{}{}", theme::DIM, r"C:\w\alpha")));
    assert!(!c.lines.iter().any(|x| x.contains(theme::DIM_OPEN) || x.contains(theme::DIM_CLOSE)));
    let last = *cl.ys.last().unwrap();
    assert!(c.lines[last].contains(&format!("{}+", theme::MAGENTA)));
    let a = project_frame(&ProjectView {
        style: Style { color: true, ascii: true },
        ..view(&ps, 0, r"C:\x", 80, 24)
    });
    assert!(!a.lines[0].contains('\x1b'));
    let fy = a.lines.len() - layout(&a, 80).footer_lines;
    assert!(!a.lines[fy - 1].contains('\x1b'), "nor the bottom border");
    let e = project_frame(&ProjectView {
        filter: "zzz-matches-no-project",
        ..view(&ps, 0, r"C:\cwd", 80, 24)
    });
    let eys = layout(&e, 80).ys;
    assert_eq!(eys.len(), 2);
    assert_eq!(eys[1] - eys[0] - 1, 1, "exactly one blank line between the pinned rows");
}

#[test]
fn a_project_named_like_the_bullet_is_not_painted_as_one() {
    let ps = vec![proj("P", r"C:\w\plus", "+ plus project")];
    for ascii in [false, true] {
        let f = project_frame(&ProjectView {
            style: Style { color: true, ascii },
            ..view(&ps, 0, r"C:\x", 80, 24)
        });
        let ys = layout(&f, 80).ys;
        let at = |i: usize| f.lines[ys[i]].clone();
        assert!(!at(1).contains(theme::MAGENTA), "ascii={ascii}");
        assert!(at(ys.len() - 1).contains(&format!("{}+", theme::MAGENTA)), "ascii={ascii}");
    }
}

#[test]
fn cs218_one_height_cursor_in_window_no_blank_above_action() {
    let ps = many(40, "project-name");
    for (w, h, detail) in [(50, 20, 1), (120, 30, 0)] {
        let all = project_rows(&ps, "", r"C:\x");
        let mut height = None;
        let mut prev: Option<usize> = None;
        for gi in 0..all.len() {
            let f = project_frame(&view(&ps, gi, r"C:\x", w, h));
            let l = layout(&f, w);
            assert_eq!(*height.get_or_insert(f.lines.len()), f.lines.len(), "{w}x{h} {gi}: height");
            let start = row_index(&all, &plain(&f)[l.ys[0]]);
            let next = start + l.ys.len();
            let sep = all.get(next).is_some_and(|r| r.kind == RowKind::Path);
            if !sep {
                assert_eq!(l.ys.last().unwrap() + 1 + detail, l.action_y, "{w}x{h} {gi}: blank above action");
            }
            assert!(gi >= start && gi < next, "{w}x{h} {gi}: cursor off the window");
            if let Some(p) = prev {
                assert!(start.abs_diff(p) <= 1, "{w}x{h} {gi}: jump");
            }
            prev = Some(start);
            assert!(f.lines.len() < h, "{w}x{h} {gi}: headroom row");
        }
    }
    let rows_at = |i: usize| layout(&project_frame(&view(&ps, i, r"C:\x", 50, 20)), 50).ys.len();
    let (top, mid, bottom) = (rows_at(0), rows_at(20), rows_at(41));
    assert_eq!(top + 1, mid);
    assert_eq!(top, bottom);
}

#[test]
fn every_frame_fits_below_the_last_column() {
    let ps = many(40, "a-rather-long-project-name-for-the-width-check");
    for w in [50, 60, 80, 99, 100, 120, 200] {
        for (color, ascii) in [(false, false), (true, false), (true, true)] {
            let f = project_frame(&ProjectView {
                filter: "project",
                notice: "path not found",
                action: "resume",
                style: Style { color, ascii },
                ..view(&ps, 0, r"C:\Users\sample", w, 24)
            });
            for l in &f.lines {
                assert!(display_width(&theme::remove_ansi_color(l)) < w, "{w} {l}");
            }
        }
    }
}

#[test]
fn relative_age_rounds_like_n0() {
    assert_eq!(relative_age(NOW - 30_000, NOW), "now");
    assert_eq!(relative_age(NOW - 4 * MIN, NOW), "4 min");
    assert_eq!(relative_age(NOW - 8 * 60 * MIN, NOW), "8 h");
    assert_eq!(relative_age(NOW - 1500 * 1440 * MIN, NOW), "1,500 d");
    assert_eq!(clean_text("a\u{1b}]0;x\u{7}  b\u{200B}"), "a ]0;x b");
}
