//! `sbsolve`: command-line front end. Run without arguments for help.

use sbsolve::compact;
use sbsolve::level::Level;
use sbsolve::moves;
use sbsolve::physics::{Sim, render};
use sbsolve::results;
use sbsolve::memory::{self, MemoryGuard};
use sbsolve::search::{self, Limits, SearchResult};
use std::path::Path;
use std::sync::Arc;
use std::process::ExitCode;

const HELP: &str = "\
sbsolve <command> [options]

  info                         list the levels with their contents
  show <level>                 print the level's start
  play <level> <moves>         replay moves and print every state
  verify <level|all> [--moves <m>]
                               replay a move string, or the saved solutions
                               (solutions/, solutions/breadbox/), and check they win
  solve <level> [options]      search one level (see below)
  solve --all [options]        every level, one after another (also: solve all)
  solve --levels-list a,b,c [options]
  results                      regenerate docs/results.md from docs/results.csv

Levels are named by scene (levels/<name>.json), case-insensitive. Moves: U D L R,
a digit 1-9 selects the snake. The arrows and coloured squares of the solution
files work too (see moves.rs).

solve options:
  --method M                 auto     compact = BFS for big levels, 5 to 10 times less
                                        memory; no fruit, no portals (docs/013)
                                      bfs     = the reference BFS, takes every level
                                      auto    = compact if it can take the level, else bfs
                                      greedy  = finds a solution fast, proves nothing
                                      both    = greedy, then auto
  --bound auto|off|N         auto     compact: a solution of N moves is known, so skip
                                      states that cannot win within N; auto takes the
                                      shortest one in solutions/ that replays to a win
  --memory auto|max|off|GB   auto     run until memory runs out (docs/007):
                                      auto = PC in use: budget 3/4 of the RAM free at
                                        start, leave max(4 GB, 15 % RAM) free
                                      max = PC left to the solver: until ~1 GB (3 %)
                                        is left or Windows starts paging the process
                                      GB, e.g. 12 = that much, with max's checks
                                      off = no memory check (states default 50,000,000)
  --seconds N                none     give up after N seconds
  --states N                 none     give up after N stored states
  --threads N                all      BFS worker threads (greedy is serial)
  --progress N               1        progress line every N seconds (10 with --all
                                      or --levels-list); 0 silences
  --quiet                             no progress lines
  -v                                  bfs, compact: also one line per completed depth
  --no-merge                 merging  bfs: keep interchangeable snakes and identical boxes
                                      apart (docs/010); same answers, more states
  --no-record                         do not write docs/results.* and solutions/
  (old names still accepted: --max-states, --max-seconds; --record is the default)

Progress line: elapsed, depth and position in the layer (BFS) or expanded and open
(greedy), states stored, expansions per second, the search's memory, free RAM.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn levels_arg(root: &Path, which: &str) -> Vec<String> {
    if which.eq_ignore_ascii_case("all") { sbsolve::level_names(root) } else { vec![which.to_string()] }
}

fn run(args: &[String]) -> Result<bool, String> {
    let root = sbsolve::repo_root();
    let Some(cmd) = args.first() else {
        println!("{HELP}");
        return Ok(true);
    };
    if matches!(cmd.as_str(), "info" | "show" | "play" | "verify" | "solve" | "results") {
        sbsolve::require_levels(&root)?;
    }
    match cmd.as_str() {
        "info" => {
            for name in sbsolve::level_names(&root) {
                let lv = sbsolve::load_level(&root, &name)?;
                let lens: Vec<String> = lv.snakes.iter().map(|s| s.body.len().to_string()).collect();
                println!(
                    "{:26} {:14} snakes {} (len {}) fruit {:2} boxes {} portals {} deathY {}{}",
                    lv.name,
                    lv.world,
                    lv.snakes.len(),
                    lens.join(","),
                    lv.fruits.len(),
                    lv.boxes.len(),
                    lv.portals.len(),
                    lv.death_y,
                    if lv.unsupported.is_empty() { String::new() } else { format!(" UNSUPPORTED {:?}", lv.unsupported) }
                );
            }
            Ok(true)
        }
        "show" => {
            let lv = sbsolve::load_level(&root, args.get(1).ok_or("show <level>")?)?;
            let st = Sim::new(&lv).initial_state()?;
            println!("{} ({}), deathY {}", lv.name, lv.world, lv.death_y);
            for (i, s) in lv.snakes.iter().enumerate() {
                println!("  snake {} = {} ({}), length {}", i + 1, s.name, ["red", "green", "blue", "yellow", "purple"][lv.colour(i)], s.body.len());
            }
            print!("{}", render(&lv, &st));
            Ok(true)
        }
        "play" => {
            let lv = sbsolve::load_level(&root, args.get(1).ok_or("play <level> <moves>")?)?;
            let mv = moves::parse_for(&lv, args.get(2).ok_or("play <level> <moves>")?)?;
            let mut sim = Sim::new(&lv);
            let mut st = sim.initial_state()?;
            println!("start\n{}", render(&lv, &st));
            for (i, m) in mv.iter().enumerate() {
                let out = sim.step(&st, m.snake, m.dir);
                print!("move {} ({}{}): ", i + 1, m.snake + 1, m.dir.letter());
                match out {
                    sbsolve::physics::Outcome::Moved(s) => {
                        println!();
                        st = s;
                    }
                    sbsolve::physics::Outcome::Won(s) => {
                        println!("WON");
                        st = s;
                    }
                    other => {
                        println!("{other:?}");
                        return Ok(false);
                    }
                }
                print!("{}", render(&lv, &st));
            }
            Ok(true)
        }
        "verify" => {
            let which = args.get(1).ok_or("verify <level|all> [--moves <m>]")?;
            let mut ok = true;
            if let Some(m) = opt(args, "--moves") {
                let lv = sbsolve::load_level(&root, which)?;
                ok &= verify_one(&lv, moves::parse_for(&lv, m), "--moves");
            } else {
                for name in levels_arg(&root, which) {
                    let lv = sbsolve::load_level(&root, &name)?;
                    for (label, dir) in [("best", ""), ("breadbox", "breadbox")] {
                        let path = results::solution_path(&root, dir, &lv.name);
                        if path.exists() {
                            ok &= verify_one(&lv, results::read_solution(&lv, &path), label);
                        }
                    }
                }
            }
            Ok(ok)
        }
        "solve" => solve(&root, &args[1..]),
        "results" => {
            let mut rows = results::read(&root);
            results::write(&root, &mut rows)?;
            println!("wrote docs/results.md ({} rows)", rows.len());
            Ok(true)
        }
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(true)
        }
        other => Err(format!("unknown command {other}\n\n{HELP}")),
    }
}

fn number<T: std::str::FromStr>(args: &[String], names: &[&str]) -> Result<Option<T>, String> {
    for name in names {
        if let Some(v) = opt(args, name) {
            return v.replace(['_', ','], "").parse().map(Some).map_err(|_| format!("bad {name} {v}"));
        }
    }
    Ok(None)
}

fn solve(root: &Path, args: &[String]) -> Result<bool, String> {
    let which = args.first().ok_or("solve <level> | --all | --levels-list a,b,c")?;
    let (names, batch) = if which == "--all" || which.eq_ignore_ascii_case("all") {
        (sbsolve::level_names(root), true)
    } else if which == "--levels-list" {
        let list = args.get(1).ok_or("--levels-list a,b,c")?;
        (list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(), true)
    } else if which.starts_with("--") {
        return Err("solve <level> | --all | --levels-list a,b,c".into());
    } else {
        (vec![which.clone()], false)
    };
    let method = opt(args, "--method").unwrap_or("auto");
    let methods: Vec<&str> = match method {
        "both" => vec!["greedy", "auto"],
        "auto" | "compact" | "bfs" | "greedy" => vec![method],
        m => return Err(format!("unknown method {m}")),
    };
    let bound = match opt(args, "--bound") {
        None | Some("auto") => None,
        Some("off") => Some(None),
        Some(_) => Some(number(args, &["--bound"])?),
    };

    let mut limits = Limits::default();
    let memory = opt(args, "--memory").unwrap_or("auto");
    limits.memory = MemoryGuard::parse(memory)?.map(Arc::new);
    limits.max_states = number(args, &["--states", "--max-states"])?.filter(|&n: &u64| n > 0);
    if limits.memory.is_none() && limits.max_states.is_none() {
        limits.max_states = Some(50_000_000);
    }
    limits.max_seconds = number(args, &["--seconds", "--max-seconds"])?.filter(|&s: &f64| s > 0.0);
    if let Some(t) = number(args, &["--threads"])? {
        limits.threads = t;
    }
    let progress: f64 = number(args, &["--progress"])?.unwrap_or(if batch { 10.0 } else { 1.0 });
    limits.progress = if flag(args, "--quiet") || progress <= 0.0 { None } else { Some(progress) };
    limits.verbose = flag(args, "-v");
    let record = !flag(args, "--no-record");
    limits.merge = !flag(args, "--no-merge");

    println!(
        "memory {}; states {}; time {}; {} threads{}",
        limits.memory.as_ref().map_or("off".to_string(), |g| g.describe()),
        limits.max_states.map_or("no limit".to_string(), memory::group),
        limits.max_seconds.map_or("no limit".to_string(), |s| format!("{s} s")),
        limits.threads,
        if record { "" } else { "; not recorded" }
    );
    let width = names.iter().map(|n| n.len()).max().unwrap_or(0);
    for name in &names {
        let lv = sbsolve::load_level(root, name)?;
        limits.progress_prefix = if batch { format!("{:width$}", lv.name) } else { String::new() };
        limits.bound = bound.unwrap_or_else(|| results::known_length(root, &lv));
        for m in &methods {
            let can = compact::supports(&lv);
            let res = match (*m, &can) {
                ("greedy", _) => search::greedy(&lv, &limits)?,
                ("auto", Ok(())) if limits.merge => compact::solve(&lv, &limits)?,
                ("auto" | "bfs", _) => search::bfs(&lv, &limits)?,
                (_, Err(why)) if batch => {
                    println!("{:26} skipped: {why}", lv.name);
                    continue;
                }
                _ => compact::solve(&lv, &limits)?,
            };
            report(&lv, &res);
            if record {
                println!("    recorded: {}", results::record(root, &lv, &res)?);
            }
        }
    }
    Ok(true)
}

fn verify_one(lv: &Level, m: Result<Vec<moves::Move>, String>, label: &str) -> bool {
    match m.and_then(|mv| moves::replay(lv, &mv).map(|r| (mv.len(), r))) {
        Ok((n, r)) if r.won => {
            println!("{:26} {label:6} OK   {n} moves", lv.name);
            true
        }
        Ok((n, _)) => {
            println!("{:26} {label:6} FAIL {n} moves, level not won", lv.name);
            false
        }
        Err(e) => {
            println!("{:26} {label:6} FAIL {e}", lv.name);
            false
        }
    }
}

fn report(lv: &Level, r: &SearchResult) {
    let what = match &r.solution {
        Some(s) => format!("{} moves{}  {}", s.len(), if r.proven { " (shortest)" } else { "" }, moves::format(s, lv.snakes.len())),
        None if r.proven => "no solution exists".to_string(),
        None => format!("not solved: {}", r.stopped.clone().unwrap_or_default()),
    };
    println!(
        "{:26} {:7} {:>13} states {:>8.2} s {:>7.0} MB {:>5.1} B/state  {}{}",
        lv.name,
        r.method,
        memory::group(r.states),
        r.seconds,
        r.bytes as f64 / (1 << 20) as f64,
        r.bytes_per_state,
        what,
        if r.bounds_hits + r.quirks > 0 { format!("  [bounds hits {}, quirks {}]", r.bounds_hits, r.quirks) } else { String::new() }
    );
}
