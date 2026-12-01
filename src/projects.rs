//! Projects and the project screen:
//! the registry of directories Claude Code has sessions in, the start selection, and the screen
//! that picks where a session runs and what it does there.

pub mod detail;
mod nav_view;
mod navigator;
mod paths;
mod registry;
pub(crate) mod screen;
mod select;
pub(crate) mod view;
mod win;

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use serde_json::Value;

use crate::config::{PathCtx, is_rooted_raw};
use crate::frame::Style;
use crate::launch::LaunchState;
use crate::ui::{Term, UiStop};

pub use paths::project_key;
pub(crate) use registry::path_from_transcript;
pub use screen::{HideChange, Hiding};
pub(crate) use view::relative_age;

/// Every slug of the directory `path` names; empty when it is no known project.
pub fn slugs_for_path(projects: &[Project], path: &str) -> Vec<String> {
    select::slugs_for_path(projects, path)
}

/// One project row: one real directory, every slug folder naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The directory's leaf name (`C:` for a drive root).
    pub name: String,
    /// The cwd the newest transcript recorded.
    pub path: String,
    /// The slug of the newest activity.
    pub slug: String,
    /// Every slug of this directory: what the session picker scopes on.
    pub slugs: Vec<String>,
    /// The worktree name a `--claude-worktrees-` slug carries.
    pub worktree: Option<String>,
    /// Unix milliseconds of the newest interactive transcript (else the newest).
    pub last_activity_ms: Option<i64>,
    /// A scratch directory, or a folder only headless runs used that is no repository root: known,
    /// listed only by a filter or as the cwd.
    pub hidden: bool,
}

/// One timed step of a registry build, for the debug spans (`registry:<name>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phase {
    pub name: &'static str,
    pub start: Instant,
    pub end: Instant,
}

/// A registry build: the rows and where its time went.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    pub projects: Vec<Project>,
    pub phases: Vec<Phase>,
}

/// What the project screen returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectChoice {
    pub path: String,
    /// A launch-mode name (`launch::LAUNCH_MODES`).
    pub action: String,
    pub slug: String,
    pub slugs: Vec<String>,
    /// enter | hotkey | mouse.
    pub how: String,
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

/// The projects root is `CLAUDE_AUTO_PROJECTS_ROOT`, else
/// `~\.claude\projects`; the cache is `cache_path` (preview: its own per-PID file), else
/// `claude-auto-projects.json` beside the root. `profile_roots`: every account root a job tmp
/// directory can sit under. Never fails: an unreadable root is an empty list.
pub fn project_registry(cache_path: Option<&Path>, profile_roots: &[String], hide_headless: bool) -> Registry {
    let home = home();
    let root = std::env::var_os("CLAUDE_AUTO_PROJECTS_ROOT")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".claude").join("projects"), PathBuf::from);
    let cache = cache_path.map_or_else(
        || root.parent().unwrap_or(&root).join("claude-auto-projects.json"),
        Path::to_path_buf,
    );
    let temp = paths::temp_roots(&paths::default_temp_candidates(), &home.to_string_lossy());
    registry::build_registry(&registry::RegistryInput {
        projects_root: &root,
        cache_path: &cache,
        temp_roots: &temp,
        profile_roots,
        hide_headless,
    })
}

/// (local) Every project Claude was opened in, from EVERY account's `<root>\projects`, one row per
/// real directory: every slug (the picker scopes on them), the newest activity, and hidden only when
/// no account shows it. Each account's scan runs on its own thread with its own
/// `claude-auto-projects.json` beside the root. `cache_path` (a preview) keeps the first account's
/// cache there and the others' beside it, removed once read. `CLAUDE_AUTO_PROJECTS_ROOT` still names
/// one root, as do no account roots.
pub fn all_accounts_registry(
    cache_path: Option<&Path>,
    account_roots: &[String],
    profile_roots: &[String],
    hide_headless: bool,
) -> Registry {
    let roots: Vec<&String> = account_roots.iter().filter(|r| !r.is_empty()).collect();
    if roots.is_empty() || std::env::var_os("CLAUDE_AUTO_PROJECTS_ROOT").is_some_and(|v| !v.is_empty()) {
        return project_registry(cache_path, profile_roots, hide_headless);
    }
    let temp = paths::temp_roots(&paths::default_temp_candidates(), &home().to_string_lossy());
    let builds: Vec<(Registry, Option<PathBuf>)> = std::thread::scope(|s| {
        let jobs: Vec<_> = roots
            .iter()
            .enumerate()
            .map(|(i, root)| {
                let temp = &temp;
                s.spawn(move || {
                    let projects_root = Path::new(root.as_str()).join("projects");
                    let (cache, throwaway) = match cache_path {
                        Some(c) if i == 0 => (c.to_path_buf(), None),
                        Some(c) => {
                            let p = c.with_extension(format!("{i}.json"));
                            (p.clone(), Some(p))
                        }
                        None => (Path::new(root.as_str()).join("claude-auto-projects.json"), None),
                    };
                    let reg = registry::build_registry(&registry::RegistryInput {
                        projects_root: &projects_root,
                        cache_path: &cache,
                        temp_roots: temp,
                        profile_roots,
                        hide_headless,
                    });
                    (reg, throwaway)
                })
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    let mut phases = Vec::new();
    let mut lists = Vec::new();
    for (reg, throwaway) in builds {
        if let Some(p) = throwaway {
            std::fs::remove_file(p).unwrap_or_default();
        }
        phases.extend(reg.phases);
        lists.push(reg.projects);
    }
    Registry {
        projects: merge_registries(lists),
        phases,
    }
}

/// (local) One row per directory key: the newest activity's row, every slug (newest first, case
/// folded once), hidden only when every account hides it; newest first.
fn merge_registries(lists: Vec<Vec<Project>>) -> Vec<Project> {
    let mut merged: Vec<(String, Project)> = Vec::new();
    for p in lists.into_iter().flatten() {
        let key = paths::project_key(&p.path);
        let Some((_, have)) = merged.iter_mut().find(|(k, _)| *k == key) else {
            merged.push((key, p));
            continue;
        };
        let hidden = have.hidden && p.hidden;
        let newer = p.last_activity_ms > have.last_activity_ms;
        let old = std::mem::take(&mut have.slugs);
        let (first, second) = if newer { (&p.slugs, &old) } else { (&old, &p.slugs) };
        let mut seen = std::collections::HashSet::new();
        let slugs: Vec<String> = first
            .iter()
            .chain(second)
            .filter(|s| seen.insert(s.to_lowercase()))
            .cloned()
            .collect();
        if newer {
            *have = p;
        }
        have.slugs = slugs;
        have.hidden = hidden;
    }
    let mut out: Vec<Project> = merged.into_iter().map(|(_, p)| p).collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.last_activity_ms));
    out
}

/// The profile roots the launcher hands `project_registry`: `~\.claude`, the `CLAUDE_CONFIG_DIR`
/// this process started with, then
/// every account root.
pub fn launcher_profile_roots(home: &Path, config_dir: Option<&str>, account_roots: &[String]) -> Vec<String> {
    let mut roots = vec![home.join(".claude").to_string_lossy().into_owned()];
    roots.extend(config_dir.filter(|d| !d.is_empty()).map(str::to_owned));
    roots.extend(account_roots.iter().filter(|r| !r.is_empty()).cloned());
    roots
}

/// The launch context the start rule is re-applied with on a tab switch (`LaunchState::start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartContext {
    cwd: String,
    projects: Vec<Project>,
}

fn apply_start(state: &mut LaunchState, cwd: &str, projects: &[Project]) -> &'static str {
    let (path, source) = select::resolve_start(cwd, &state.project, projects);
    state.project = path.unwrap_or_default();
    state.project_slug.clear();
    state.project_slugs.clear();
    if !state.project.is_empty() {
        let key = project_key(&state.project);
        let hits: Vec<&Project> = projects.iter().filter(|p| project_key(&p.path) == key).collect();
        if let Some(first) = hits.first() {
            state.project_slug.clone_from(&first.slug);
            state.project_slugs = hits
                .iter()
                .flat_map(|p| {
                    if p.slugs.is_empty() {
                        vec![p.slug.clone()]
                    } else {
                        p.slugs.clone()
                    }
                })
                .collect();
        }
    }
    source.as_str()
}

/// The cwd when it is a known project or holds a `.git`, else the
/// remembered project (`state.project`) when it is still there, else none. Sets the project, its
/// slug and every slug of its directory; records the context for `update_start_selection`.
/// Returns the source: cwd | remembered | none.
pub fn set_launch_start_project(state: &mut LaunchState, cwd: &Path, projects: &[Project]) -> String {
    let cwd = cwd.to_string_lossy().into_owned();
    let source = apply_start(state, &cwd, projects);
    state.start = Some(StartContext {
        cwd,
        projects: projects.to_vec(),
    });
    source.into()
}

/// Re-decides the start selection after a tab switch replaced the
/// remembered project. A no-op when no start selection ran.
pub fn update_start_selection(state: &mut LaunchState) {
    if let Some(ctx) = state.start.take() {
        apply_start(state, &ctx.cwd, &ctx.projects);
        state.start = Some(ctx);
    }
}

/// The per-PID preview caches a killed run left, older than a
/// day, by their exact name only.
pub fn remove_stale_preview_cache(dir: &Path) {
    registry::remove_stale_preview_cache_at(dir, SystemTime::now());
}

/// `h` or `p` saved in one write: (the list `project` joins, the list it leaves). A hide
/// leaves the pins, a pin leaves the hidden.
fn change_lists(change: HideChange) -> (Option<&'static str>, Option<&'static str>) {
    match change {
        HideChange::Hide => (Some("hiddenProjects"), Some("pinnedProjects")),
        HideChange::Show => (None, Some("hiddenProjects")),
        HideChange::Pin => (Some("pinnedProjects"), Some("hiddenProjects")),
        HideChange::Unpin => (None, Some("pinnedProjects")),
    }
}

/// `h` or `p` saved: joining appends `project` to `hiddenProjects` or `pinnedProjects`; leaving
/// removes every entry that expands to the same directory (a list not in the file stays absent).
/// Every other entry stays as written (`~`, `%VAR%`, even one the parser skips).
pub fn save_hidden_project(config: &str, ctx: &PathCtx, project: &str, change: HideChange) -> std::io::Result<()> {
    let (join, leave) = change_lists(change);
    let list_of = |v: Value| match v {
        Value::Null => Vec::new(),
        Value::Array(a) => a,
        other => vec![other],
    };
    crate::config::update_config(config, |obj| {
        if let Some(entry) = leave.and_then(|k| obj.get_mut(k)) {
            let key = project_key(project);
            let mut list = list_of(std::mem::take(entry));
            list.retain(|e| !e.as_str().is_some_and(|s| is_rooted_raw(s) && project_key(&ctx.expand(s)) == key));
            *entry = Value::Array(list);
        }
        if let Some(k) = join {
            let entry = obj.entry(k).or_insert(Value::Null);
            let mut list = list_of(std::mem::take(entry));
            list.push(Value::String(project.to_owned()));
            *entry = Value::Array(list);
        }
    })
}

/// Where the session runs and what it does there. `None` = Escape, back to
/// the launch screen. The cursor opens on the current directory and the action field on `new`.
pub fn run_project_screen(
    term: &mut dyn Term,
    projects: &[Project],
    cwd: &Path,
    style: Style,
    hiding: &Hiding<'_>,
    preview: bool,
    stores: detail::Stores,
) -> Result<Option<ProjectChoice>, UiStop> {
    let clock = || registry::unix_ms(SystemTime::now());
    let cwd = cwd.to_string_lossy();
    let mut s = screen::ProjectScreen::new(projects, &cwd, "new", style, &clock)
        .with_hiding(Some(hiding))
        .with_preview(preview)
        .with_details(Some(if preview {
            detail::DetailSource::in_place(stores)
        } else {
            detail::DetailSource::worker(stores)
        }));
    crate::ui::screen_loop::run(&mut s, term)
}

/// The project list as the wide launch page's projects panel: the project screen's own state
/// (filter, pins, hiding, the selected project's detail), opened on the current directory.
pub(crate) fn home_list<'a>(
    projects: &[Project],
    cwd: &Path,
    style: Style,
    hiding: &'a Hiding<'a>,
    preview: bool,
    stores: detail::Stores,
    clock: &'a dyn Fn() -> i64,
) -> screen::ProjectScreen<'a> {
    screen::ProjectScreen::new(projects, &cwd.to_string_lossy(), "new", style, clock)
        .with_hiding(Some(hiding))
        .with_preview(preview)
        .with_details(Some(if preview {
            detail::DetailSource::in_place(stores)
        } else {
            detail::DetailSource::worker(stores)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::projects::registry::tests::Tree;
    use crate::projects::select::tests::proj;

    fn state() -> LaunchState {
        LaunchState::fresh("work")
    }

    fn at(slug: &str, path: &str, ms: i64, hidden: bool) -> Project {
        Project {
            last_activity_ms: Some(ms),
            hidden,
            ..proj(slug, path, "n")
        }
    }

    #[test]
    fn merge_registries_keeps_one_row_per_folder_newest_first_all_slugs() {
        let a = vec![at("C--w-alpha", r"C:\w\alpha", 10, false), at("C--w-beta", r"C:\w\beta", 50, true)];
        let b = vec![
            at("c--w-alpha", r"c:/w/alpha/", 30, false),
            at("C--w-beta", r"C:\w\beta", 5, false),
            at("G", r"C:\g", 1, true),
        ];
        let m = merge_registries(vec![a, b]);
        let paths: Vec<&str> = m.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(
            paths,
            [r"C:\w\beta", r"c:/w/alpha/", r"C:\g"],
            "newest first, the newest row's path"
        );
        assert_eq!(m[1].slugs, ["c--w-alpha"], "a slug differing only by case is kept once, the newest");
        assert!(!m[0].hidden, "hidden only when every account hides it");
        assert!(m[2].hidden, "a row only one account has keeps its own hidden flag");
        assert_eq!(m[0].slugs, ["C--w-beta"]);
    }

    #[test]
    fn merge_registries_orders_slugs_newest_account_first() {
        let m = merge_registries(vec![vec![at("OLD", r"C:\x", 1, false)], vec![at("NEW", r"C:\x", 2, false)]]);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].slug, "NEW");
        assert_eq!(m[0].slugs, ["NEW", "OLD"]);
    }

    #[test]
    fn merge_registries_of_nothing_is_empty() {
        assert_eq!(merge_registries(vec![Vec::new(), Vec::new()]), Vec::<Project>::new());
    }

    #[test]
    fn set_launch_start_project_applies_path_and_slugs() {
        let ps = vec![proj("SLS-A", r"C:\w\alpha", "alpha")];
        let mut s = state();
        s.project_slug = "stale".into();
        assert_eq!(set_launch_start_project(&mut s, Path::new(r"C:\w\alpha"), &ps), "cwd");
        assert_eq!((s.project.as_str(), s.project_slug.as_str()), (r"C:\w\alpha", "SLS-A"));
        let mut n = state();
        assert_eq!(
            set_launch_start_project(&mut n, Path::new(r"C:\Users\someone\Desktop"), &ps),
            "none"
        );
        assert_eq!((n.project.as_str(), n.project_slug.as_str()), ("", ""));
        let t = Tree::new("startgit");
        let git = t.dir(r"repo\.git");
        let repo = Path::new(&git).parent().unwrap().to_path_buf();
        let mut g = state();
        assert_eq!(set_launch_start_project(&mut g, &repo, &ps), "cwd");
        assert_eq!((g.project.as_str(), g.project_slug.as_str()), (repo.to_str().unwrap(), ""));
    }

    #[test]
    fn launcher_profile_roots_add_the_default_root_and_config_dir() {
        let roster = vec![r"C:\h\.claude-acct2".to_owned(), String::new()];
        let roots = launcher_profile_roots(Path::new(r"C:\h"), Some(r"D:\cfg\.claude-x"), &roster);
        assert_eq!(roots, [r"C:\h\.claude", r"D:\cfg\.claude-x", r"C:\h\.claude-acct2"]);
        let refs: Vec<&str> = roots.iter().map(String::as_str).collect();
        assert!(
            paths::is_scratch_path(r"D:\cfg\.claude-x\jobs\76c3aa80\tmp\w1", &[], &refs),
            "a job tmp under CLAUDE_CONFIG_DIR is scratch"
        );
        assert_eq!(
            launcher_profile_roots(Path::new(r"C:\h"), Some(""), &[]),
            [r"C:\h\.claude"],
            "an empty CLAUDE_CONFIG_DIR adds nothing"
        );
    }

    #[test]
    fn the_start_state_carries_every_slug_of_the_directory() {
        let mut p = proj("C--tmp-Shared", r"C:\tmp\Shared", "Shared");
        p.slugs = vec!["C--tmp-Shared".into(), "C--tmp-Shared-alt".into()];
        let mut s = state();
        set_launch_start_project(&mut s, Path::new(r"C:\tmp\Shared"), &[p]);
        assert_eq!(s.project_slugs, ["C--tmp-Shared", "C--tmp-Shared-alt"]);
    }

    #[test]
    fn a_tab_switch_reapplies_the_cwd_rule() {
        let ps = vec![proj("A", r"C:\w\alpha", "alpha")];
        let t = Tree::new("tabswitch");
        let remembered = t.dir("remembered");
        let mut s = state();
        update_start_selection(&mut s);
        assert_eq!(s.project, "", "no recorded context: a no-op");
        set_launch_start_project(&mut s, Path::new(r"C:\w\alpha"), &ps);
        s.project.clone_from(&remembered);
        update_start_selection(&mut s);
        assert_eq!(
            s.project, r"C:\w\alpha",
            "the cwd outranks the arriving account's remembered project"
        );
        let mut u = state();
        set_launch_start_project(&mut u, Path::new(r"C:\Users\someone\Desktop"), &ps);
        u.project.clone_from(&remembered);
        update_start_selection(&mut u);
        assert_eq!(u.project, remembered, "a neutral cwd takes the arriving account's project");
    }
}
