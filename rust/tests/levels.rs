//! Whole-corpus checks: every extracted level loads and is already at rest, and
//! every saved solution (solutions/, and the reference
//! solutions/breadbox/, docs/008) replays to a win with the length its header states.
//! Tests that need the game's levels are skipped until those are extracted (README).

use sbsolve::{moves, results};
use sbsolve::physics::{Outcome, Sim, State};

#[test]
fn every_level_loads_and_starts_at_rest() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    let names = sbsolve::level_names(&root);
    assert_eq!(names.len(), 53, "levels/index.json");
    for name in names {
        let lv = sbsolve::load_level(&root, &name).unwrap();
        assert!(lv.unsupported.is_empty(), "{name}: {:?}", lv.unsupported);
        assert!(lv.goal.is_some(), "{name}: no goal");
        let mut sim = Sim::new(&lv);
        let st = sim.initial_state().unwrap();
        let mut raw = State::raw_start(&lv);
        raw.recv_mut().copy_from_slice(st.recv());
        assert_eq!(st, raw, "{name}: objects move while the level settles");
        // Every move from the start keeps inside the grid.
        for k in 0..lv.snakes.len() {
            for d in sbsolve::level::Dir::ALL {
                let _: Outcome = sim.step(&st, k, d);
            }
        }
        assert_eq!(sim.bounds_hits, 0, "{name}");
    }
}

#[test]
fn saved_solutions_replay_to_a_win() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    let mut checked = 0;
    let sol = root.join("solutions");
    for dir in [sol.clone(), sol.join("breadbox")] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "txt") {
                continue;
            }
            // 20_Food06_hard_double.txt -> Food06_hard_double
            let stem = path.file_stem().unwrap().to_string_lossy().to_string();
            let name = stem.split_once('_').unwrap_or_else(|| panic!("{stem}: no level number")).1;
            let lv = sbsolve::load_level(&root, name).unwrap();
            let ours = dir == sol;
            let expected = results::solution_path(&root, if ours { "" } else { "breadbox" }, name);
            assert_eq!(path.file_name(), expected.file_name());
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            let header_len: usize = text
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("Level: "))
                .and_then(|l| l.split_once(" (").unwrap().1.strip_suffix(')'))
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("{}: no length in header", path.display()));
            let mv = results::read_solution(&lv, &path).unwrap();
            assert_eq!(mv.len(), header_len, "{}", path.display());
            if ours {
                // As `sbsolve solve` writes it.
                let note = text.trim_end().rsplit_once(" moves, ").unwrap().1;
                assert_eq!(text, results::solution_text(&root, &lv, &mv, note), "{}", path.display());
            }
            let r = moves::replay(&lv, &mv).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(r.won, "{}: does not win", path.display());
            checked += 1;
        }
    }
    eprintln!("{checked} solution files replayed");
}

#[test]
fn arrows_and_squares_name_the_snake_by_its_colour() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    // Snake 1 is Snake02 (green), snake 2 is Snake03 (blue).
    let lv = sbsolve::load_level(&root, "Food06_hard_double").unwrap();
    let mv = moves::parse("1RU2LD1R").unwrap();
    let text = "🟩 🠊 🠉  🟦 🠈 🠋  🟩 🠊";
    assert_eq!(moves::format_arrows(&lv, &mv), text);
    assert_eq!(moves::parse_for(&lv, text).unwrap(), mv);
    assert!(moves::parse_for(&lv, "🟥 🠊").unwrap_err().contains("no 🟥 snake"));
    // A run moves to the next line whole; one longer than a line is split, and its
    // second line has no square.
    let long = moves::parse(&format!("1{}2{}", "R".repeat(20), "L".repeat(40))).unwrap();
    let text = moves::format_arrows(&lv, &long);
    let glyphs: Vec<usize> = text.lines().map(|l| l.split_whitespace().count()).collect();
    assert_eq!(glyphs, [21, 32, 9]);
    assert_eq!(moves::parse_for(&lv, &text).unwrap(), long);
}

/// `solve --bound auto` relies on it.
#[test]
fn the_known_length_is_the_best_one_recorded() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    for (name, row) in sbsolve::results::read(&root) {
        let lv = sbsolve::load_level(&root, &name).unwrap();
        assert_eq!(sbsolve::results::known_length(&root, &lv), row.best.parse().ok(), "{name}");
    }
}

#[test]
fn record_columns_are_consistent() {
    // best <= our, bound <= best, and a proven level's bound is its length.
    let root = sbsolve::repo_root();
    for (name, row) in sbsolve::results::read(&root) {
        let n = |s: &str| s.parse::<u64>().ok();
        if let (Some(best), Some(our)) = (n(&row.best), n(&row.our)) {
            assert!(best <= our, "{name}: best {best} > our {our}");
        }
        if let (Some(bound), Some(best)) = (n(&row.bound), n(&row.best)) {
            assert!(bound <= best, "{name}: bound {bound} > best {best}: a reference solution beats a BFS bound");
        }
        if row.proven == "yes" && !row.our.is_empty() {
            assert_eq!(row.bound, row.our, "{name}");
        }
    }
}

#[test]
fn the_workbook_opens_and_lists_every_level() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    let parts = sbsolve::sheet::read_zip(&sbsolve::results::workbook_bytes(&root)).unwrap();
    let sheet = parts.iter().find(|(n, _)| n == "xl/worksheets/sheet1.xml").expect("sheet1");
    let xml = String::from_utf8(sheet.1.clone()).unwrap();
    for name in sbsolve::level_names(&root) {
        assert!(xml.contains(&format!(">{name}<")), "{name} missing from the workbook");
    }
    // Star levels carry the game's label, as text in a column of numbers.
    assert!(xml.contains("t=\"inlineStr\"><is><t xml:space=\"preserve\">★1</t>"));
    let record = results::read(&root);
    let no = |level: &str| record[level].no.as_str();
    assert_eq!([no("Food06_hard_double"), no("WIP_Hook_hard"), no("WIP_Elevator_hard"), no("FinalLevel")], ["20", "★1", "★6", "Final"]);
}
