//! Results record: `docs/results.csv` (one row per level, `;`-separated) and its
//! two views, `docs/results.md` and `docs/results.xlsx`, rewritten on every save.
//! Our shortest solutions go to `solutions/`. Reference solutions from elsewhere
//! live in `solutions/<source>/` ([`REFERENCES`]). They count towards `best`,
//! never towards `proven` or `bound`.
//!
//! Columns, as in the Fish Fillets solver's results.csv:
//! - `no`: what the game calls the level, "20", "★1" or "Final" ([`level_label`]).
//! - `best`, `bestSource`: the shortest known solution from any source and who
//!   holds it (`ours`, a reference, or both).
//! - `our`: our shortest; `proven`: BFS showed that nothing shorter exists.
//! - `bound`: how far BFS has got. No solution has fewer moves. It equals `our`
//!   once proven.

use crate::level::Level;
use crate::moves;
use crate::search::SearchResult;
use crate::sheet::{self, Kind, Table, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Reference solution sets: (name in `bestSource`, folder under `solutions/`).
pub const REFERENCES: &[(&str, &str)] = &[("breadbox", "breadbox")];

const COLUMNS: &[&str] = &[
    "no", "level", "world", "snakes", "fruits", "boxes", "portals", "best", "bestSource", "our", "proven", "bound",
    "bfsStates", "bfsSeconds", "status", "recorded",
];

#[derive(Clone, Default, Debug)]
pub struct Row {
    pub no: String,
    pub level: String,
    pub world: String,
    pub snakes: String,
    pub fruits: String,
    pub boxes: String,
    pub portals: String,
    pub best: String,
    pub best_source: String,
    pub our: String,
    pub proven: String,
    pub bound: String,
    pub bfs_states: String,
    pub bfs_seconds: String,
    pub status: String,
    pub recorded: String,
}

impl Row {
    fn field(&mut self, name: &str) -> Option<&mut String> {
        Some(match name {
            "no" => &mut self.no,
            "level" => &mut self.level,
            "world" => &mut self.world,
            "snakes" => &mut self.snakes,
            "fruits" => &mut self.fruits,
            "boxes" => &mut self.boxes,
            "portals" => &mut self.portals,
            "best" => &mut self.best,
            "bestSource" => &mut self.best_source,
            "our" => &mut self.our,
            "proven" => &mut self.proven,
            "bound" => &mut self.bound,
            "bfsStates" => &mut self.bfs_states,
            "bfsSeconds" => &mut self.bfs_seconds,
            "status" => &mut self.status,
            "recorded" => &mut self.recorded,
            _ => return None,
        })
    }

    fn to_line(&self) -> String {
        let mut copy = self.clone();
        COLUMNS.iter().map(|c| copy.field(c).unwrap().replace(';', ",")).collect::<Vec<_>>().join(";")
    }

    fn num(s: &str) -> Option<u64> {
        s.parse().ok()
    }
}

/// Reads the record. Columns are matched by header name and unknown ones are
/// dropped, so older files still read. Before docs/009, `best` held our own shortest, which is now `our`.
pub fn read(root: &Path) -> BTreeMap<String, Row> {
    let mut rows = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(root.join("docs").join("results.csv")) else { return rows };
    let mut lines = text.lines();
    let Some(header) = lines.next() else { return rows };
    let mut names: Vec<&str> = header.trim_start_matches('\u{feff}').split(';').collect();
    if !names.contains(&"our") {
        for n in names.iter_mut().filter(|n| **n == "best") {
            *n = "our";
        }
    }
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let mut r = Row::default();
        for (name, value) in names.iter().zip(line.split(';')) {
            if let Some(f) = r.field(name) {
                *f = value.to_string();
            }
        }
        rows.insert(r.level.clone(), r);
    }
    rows
}

/// Lengths of the reference solutions, by level: (source, moves).
pub fn references(root: &Path) -> HashMap<String, Vec<(&'static str, u64)>> {
    let mut out: HashMap<String, Vec<(&'static str, u64)>> = HashMap::new();
    for &(source, dir) in REFERENCES {
        for name in crate::level_names(root) {
            let path = solution_path(root, dir, &name);
            if !path.is_file() {
                continue;
            }
            match crate::load_level(root, &name).and_then(|lv| read_solution(&lv, &path)) {
                Ok(m) => out.entry(name).or_default().push((source, m.len() as u64)),
                Err(e) => eprintln!("warning: {}: {e}", path.display()),
            }
        }
    }
    out
}

/// Fills the derived columns: `best`, `bestSource`, and `bound` for proven rows.
fn refresh(rows: &mut BTreeMap<String, Row>, refs: &HashMap<String, Vec<(&'static str, u64)>>) {
    for row in rows.values_mut() {
        let our = Row::num(&row.our);
        if row.proven == "yes" && our.is_some() {
            row.bound = row.our.clone();
        }
        let mut holders: Vec<(&str, u64)> = our.map(|o| ("ours", o)).into_iter().collect();
        holders.extend(refs.get(&row.level).into_iter().flatten().copied());
        match holders.iter().map(|h| h.1).min() {
            Some(best) => {
                row.best = best.to_string();
                row.best_source = holders.iter().filter(|h| h.1 == best).map(|h| h.0).collect::<Vec<_>>().join(" = ");
            }
            None => {
                row.best.clear();
                row.best_source.clear();
            }
        }
    }
}

/// Fills every derived column, `no` included.
fn prepare(root: &Path, rows: &mut BTreeMap<String, Row>) {
    refresh(rows, &references(root));
    for (name, number) in crate::level_index(root) {
        if let (Some(row), Some(n)) = (rows.get_mut(&name), number) {
            row.no = level_label(n).1;
        }
    }
}

fn today() -> String {
    // Days since the Unix epoch to a civil date (no external crates).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

fn secs(s: f64) -> String {
    format!("{s:.2}")
}

/// What the game calls a level, for file names and for people: ("20", "20"),
/// ("star1", "★1") for number 57, ("final", "Final") for 52 (docs/005).
pub fn level_label(number: i32) -> (String, String) {
    match number {
        52 => ("final".into(), "Final".into()),
        57..=62 => (format!("star{}", number - 56), format!("★{}", number - 56)),
        n => (format!("{n:02}"), n.to_string()),
    }
}

fn number_of(root: &Path, level: &str) -> Option<i32> {
    crate::level_index(root).into_iter().find(|e| e.0 == level).and_then(|e| e.1)
}

/// File of a level's solution, e.g. `solutions/20_Food06_hard_double.txt`. `dir` is
/// empty for ours, else a folder of [`REFERENCES`].
pub fn solution_path(root: &Path, dir: &str, level: &str) -> PathBuf {
    let file = match number_of(root, level) {
        Some(n) => format!("{}_{level}.txt", level_label(n).0),
        None => format!("{level}.txt"),
    };
    root.join("solutions").join(dir).join(file)
}

/// Text of a solution file: `Level: 20 (50)` and the arrows, as in the Breadbox
/// archive, then a comment with the scene name and how the solution was found.
pub fn solution_text(root: &Path, lv: &Level, sol: &[moves::Move], note: &str) -> String {
    let label = number_of(root, &lv.name).map_or(lv.name.clone(), |n| level_label(n).1);
    format!("Level: {label} ({0})\n{1}\n\n# {2}: {0} moves, {note}\n", sol.len(), moves::format_arrows(lv, sol), lv.name)
}

/// Moves from a solution file (the `Level:` line and comments skipped).
pub fn read_solution(lv: &Level, path: &Path) -> Result<Vec<moves::Move>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#') && !l.starts_with("Level:")).collect();
    moves::parse_for(lv, &lines.join("\n"))
}

/// Length of the shortest saved solution of a level, ours or a reference, that
/// replays to a win.
pub fn known_length(root: &Path, lv: &Level) -> Option<u32> {
    let dirs = std::iter::once("").chain(REFERENCES.iter().map(|r| r.1));
    dirs.filter_map(|dir| {
        let moves = read_solution(lv, &solution_path(root, dir, &lv.name)).ok()?;
        moves::replay(lv, &moves).ok().filter(|r| r.won).map(|_| moves.len() as u32)
    })
    .min()
}

/// Whether the result comes from a breadth-first search, so that it can prove things.
fn breadth_first(res: &SearchResult) -> bool {
    matches!(res.method, "bfs" | "compact")
}

/// How a result was found, for solution files and the status column.
fn method(res: &SearchResult) -> String {
    match res.bound {
        Some(b) => format!("{}, bound {b}", res.method),
        None => res.method.to_string(),
    }
}

/// The lower bound a BFS result proves: a stopped BFS expanded every layer
/// before `depth` without a win, so every solution has more than `depth` moves.
pub fn bfs_bound(res: &SearchResult) -> Option<u64> {
    if !breadth_first(res) {
        return None;
    }
    match &res.solution {
        Some(sol) if res.proven => Some(sol.len() as u64),
        None if !res.proven => Some(u64::from(res.depth) + 1),
        _ => None,
    }
}

/// Merge one search result into the record and write the solution files.
/// Returns a one-line summary of what changed.
pub fn record(root: &Path, lv: &Level, res: &SearchResult) -> Result<String, String> {
    let mut rows = read(root);
    let row = rows.entry(lv.name.clone()).or_insert_with(|| Row { level: lv.name.clone(), ..Default::default() });
    row.world = lv.world.clone();
    row.snakes = lv.snakes.len().to_string();
    row.fruits = lv.fruits.len().to_string();
    row.boxes = lv.boxes.len().to_string();
    row.portals = lv.portals.len().to_string();
    std::fs::create_dir_all(root.join("solutions")).map_err(|e| e.to_string())?;
    let mut changes = Vec::new();

    let old_bound = Row::num(&row.bound);
    let new_bound = bfs_bound(res).filter(|&b| old_bound.is_none_or(|o| b > o));
    if let Some(b) = new_bound {
        row.bound = b.to_string();
        changes.push(format!("bound = {b}"));
    }

    if let Some(sol) = &res.solution {
        let len = sol.len();
        let our: Option<usize> = row.our.parse().ok();
        let improves = our.is_none_or(|b| len < b);
        let newly_proven = res.proven && row.proven != "yes" && our.is_none_or(|b| len <= b);
        if improves || newly_proven {
            row.our = len.to_string();
            let note = if res.proven {
                format!("shortest, proven by {} ({} states)", method(res), res.states)
            } else {
                format!("shortest known, not proven ({}, {} states)", method(res), res.states)
            };
            std::fs::write(solution_path(root, "", &lv.name), solution_text(root, lv, sol, &note)).map_err(|e| e.to_string())?;
            changes.push(format!("our = {len}"));
        }
        if res.proven {
            row.proven = "yes".into();
            row.bfs_states = res.states.to_string();
            row.bfs_seconds = secs(res.seconds);
            row.status = if res.method == "bfs" { "proven shortest".into() } else { format!("proven shortest ({})", method(res)) };
        } else if row.proven != "yes" {
            row.proven = "no".into();
            row.status = "solved, not proven".into();
        }
    } else if res.proven {
        row.proven = "yes".into();
        row.bfs_states = res.states.to_string();
        row.bfs_seconds = secs(res.seconds);
        row.status = "no solution (whole state space searched)".into();
        changes.push("no solution".into());
    } else if breadth_first(res) && row.proven != "yes" {
        // A stopped BFS: keep the furthest run's figures.
        if new_bound.is_some() || row.bfs_states.is_empty() {
            row.bfs_states = res.states.to_string();
            row.bfs_seconds = secs(res.seconds);
        }
        let stopped = res.stopped.clone().unwrap_or_default();
        let solved = if row.our.is_empty() { "unsolved" } else { "solved, not proven" };
        if new_bound.is_some() || !row.status.contains("depth") {
            row.status = format!("{solved}: {} {stopped} at depth {} after {} states", res.method, res.depth, res.states);
        }
        if row.our.is_empty() {
            changes.push("unsolved".into());
        }
    } else if row.our.is_empty() {
        row.status = format!("unsolved: {} {} after {} states", res.method, res.stopped.clone().unwrap_or_default(), res.states);
        changes.push("unsolved".into());
    }
    row.recorded = today();
    write(root, &mut rows)?;
    Ok(if changes.is_empty() { "no change".into() } else { changes.join(", ") })
}

/// Writes results.csv and its views, results.md and results.xlsx, after
/// refreshing the derived columns. A workbook open in Excel is only a warning.
pub fn write(root: &Path, rows: &mut BTreeMap<String, Row>) -> Result<(), String> {
    prepare(root, rows);
    let order = crate::level_names(root);
    let mut sorted: Vec<&Row> = order.iter().filter_map(|n| rows.get(n)).collect();
    sorted.extend(rows.values().filter(|r| !order.contains(&r.level)));
    let mut csv = COLUMNS.join(";");
    csv.push('\n');
    for r in &sorted {
        csv.push_str(&r.to_line());
        csv.push('\n');
    }
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).map_err(|e| e.to_string())?;
    std::fs::write(docs.join("results.csv"), csv).map_err(|e| e.to_string())?;
    std::fs::write(docs.join("results.md"), markdown(&sorted, order.len())).map_err(|e| e.to_string())?;
    if let Some(warning) = sheet::try_write(&docs.join("results.xlsx"), &[workbook_table(&sorted)]) {
        eprintln!("warning: {warning}");
    }
    Ok(())
}

/// The workbook's bytes for the current record (what `write` saves as results.xlsx).
pub fn workbook_bytes(root: &Path) -> Vec<u8> {
    let mut rows = read(root);
    prepare(root, &mut rows);
    let order = crate::level_names(root);
    let sorted: Vec<&Row> = order.iter().filter_map(|n| rows.get(n)).collect();
    sheet::write(&[workbook_table(&sorted)])
}

/// Whether our solution is as short as the best known one.
fn holds_best(r: &Row) -> bool {
    matches!((Row::num(&r.our), Row::num(&r.best)), (Some(o), Some(b)) if o <= b)
}

fn summary(rows: &[&Row], n_levels: usize) -> String {
    let solved = rows.iter().filter(|r| !r.our.is_empty()).count();
    let proven = rows.iter().filter(|r| !r.our.is_empty() && r.proven == "yes").count();
    let known = rows.iter().filter(|r| !r.best.is_empty()).count();
    let held = rows.iter().filter(|r| holds_best(r)).count();
    format!(
        "Levels: {n_levels}. Solved by us: {solved}. Proven shortest: {proven}. \
         With a known solution: {known}. Ours as short as the best known: {held}."
    )
}

fn markdown(rows: &[&Row], n_levels: usize) -> String {
    let mut s = String::new();
    s.push_str("# Results\n\nGenerated from `results.csv` by `sbsolve`; do not edit by hand.\n\n");
    s.push_str(&summary(rows, n_levels));
    s.push_str(
        "\n\n*Best* is the shortest known solution from any source, and *Source* says who holds it \
         (`ours`, or a reference set under `solutions/`, e.g. `breadbox`: docs/008). *Our* is our \
         shortest, and *Proven* says whether breadth-first search showed that nothing shorter exists. \
         *No.* is the level's number in the game, ★1 to ★6 for the star levels. \
         *Bound* is how far BFS got: no solution is shorter. Moves count snake steps only; \
         switching snakes is free.\n\n",
    );
    s.push_str("| No. | Level | World | Snakes | Fruit | Boxes | Portals | Best | Source | Our | Proven | Bound | BFS states | BFS s | Status |\n");
    s.push_str("|--:|---|---|--:|--:|--:|--:|--:|---|--:|:-:|--:|--:|--:|---|\n");
    for r in rows {
        let cells = [
            r.no.as_str(),
            &r.level,
            &r.world,
            &r.snakes,
            &r.fruits,
            &r.boxes,
            &r.portals,
            &r.best,
            &r.best_source,
            &r.our,
            &r.proven,
            &r.bound,
            &r.bfs_states,
            &r.bfs_seconds,
            &r.status,
        ];
        s.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(level: &str, our: &str, proven: &str) -> Row {
        Row { level: level.into(), our: our.into(), proven: proven.into(), ..Default::default() }
    }

    #[test]
    fn best_takes_the_shortest_source_and_names_every_holder() {
        let mut rows: BTreeMap<String, Row> =
            [row("A", "40", "yes"), row("B", "", ""), row("C", "50", "no"), row("D", "", "")].into_iter().map(|r| (r.level.clone(), r)).collect();
        rows.get_mut("B").unwrap().bound = "41".into();
        let refs: HashMap<String, Vec<(&'static str, u64)>> =
            [("A".into(), vec![("breadbox", 40)]), ("B".into(), vec![("breadbox", 45)]), ("C".into(), vec![("breadbox", 52)])].into();
        refresh(&mut rows, &refs);
        let g = |l: &str| rows[l].clone();
        assert_eq!((g("A").best, g("A").best_source, g("A").bound), ("40".into(), "ours = breadbox".into(), "40".into()));
        assert_eq!((g("B").best, g("B").best_source, g("B").bound), ("45".into(), "breadbox".into(), "41".into()));
        assert_eq!((g("C").best, g("C").best_source, g("C").bound), ("50".into(), "ours".into(), String::new()));
        assert_eq!((g("D").best, g("D").best_source), (String::new(), String::new()));
    }

    #[test]
    fn a_line_round_trips_through_the_columns() {
        let mut r = row("Lvl", "12", "yes");
        r.best = "12".into();
        r.best_source = "ours".into();
        r.bound = "12".into();
        r.status = "a; b".into();
        let line = r.to_line();
        assert_eq!(line.split(';').count(), COLUMNS.len());
        assert!(line.contains("a, b"));
    }
}

const SHEET_COLUMNS: &[(&str, Kind)] = &[
    ("no", Kind::Integer),
    ("level", Kind::Text),
    ("world", Kind::Text),
    ("snakes", Kind::Integer),
    ("fruits", Kind::Integer),
    ("boxes", Kind::Integer),
    ("portals", Kind::Integer),
    ("best", Kind::Integer),
    ("bestSource", Kind::Text),
    ("our", Kind::Integer),
    ("proven", Kind::Text),
    ("bound", Kind::Integer),
    ("bound %", Kind::Percent),
    ("bfsStates", Kind::Integer),
    ("bfsSeconds", Kind::Decimal),
    ("status", Kind::Text),
    ("recorded", Kind::Date),
];
const OUR_COLUMN: usize = 9;
const PROVEN_COLUMN: usize = 10;

/// The results as a worksheet. `our` is green where it is as short as the
/// best known solution, `proven` where BFS proved it. `bound %` is the bound as
/// a share of the best known length: 100 % means that length is proven minimal.
fn workbook_table<'a>(rows: &[&'a Row]) -> Table<'a> {
    let int = |s: &str| Row::num(s).map(|v| Value::Int(v as i64));
    let text = |s: &str| (!s.is_empty()).then(|| Value::Text(s.to_string()));
    let values = rows
        .iter()
        .map(|r| {
            let share = match (Row::num(&r.bound), Row::num(&r.best)) {
                (Some(b), Some(best)) if best > 0 => Some(Value::Float(b as f64 / best as f64)),
                _ => None,
            };
            vec![
                int(&r.no).or_else(|| text(&r.no)), // "★1" stays text
                text(&r.level),
                text(&r.world),
                int(&r.snakes),
                int(&r.fruits),
                int(&r.boxes),
                int(&r.portals),
                int(&r.best),
                text(&r.best_source),
                int(&r.our),
                text(&r.proven),
                int(&r.bound),
                share,
                int(&r.bfs_states),
                r.bfs_seconds.parse::<f64>().ok().map(Value::Float),
                text(&r.status),
                sheet::date_serial(&r.recorded).map(Value::Float),
            ]
        })
        .collect();
    let rows: Vec<&'a Row> = rows.to_vec();
    Table {
        name: "results",
        columns: SHEET_COLUMNS,
        values,
        green: Box::new(move |r, c| {
            let row = rows[r];
            (c == OUR_COLUMN && holds_best(row)) || (c == PROVEN_COLUMN && row.proven == "yes")
        }),
    }
}
