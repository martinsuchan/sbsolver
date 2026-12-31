//! `sbsolve`: command-line front end. Run without arguments for help.

use sbsolve::compact;
use sbsolve::corpus::{self, Corpus, Game};
use sbsolve::level::Level;
use sbsolve::moves;
use sbsolve::physics::{Sim, render};
use sbsolve::results;
use sbsolve::memory::{self, MemoryGuard};
use sbsolve::search::{self, Limits, SearchResult};
use std::sync::Arc;
use std::process::ExitCode;

const HELP: &str = "\
sbsolve <command> [options]

  info                         list the levels with their contents
  show <level>                 print the level's start
  play <level> <moves>         replay moves and print every state
  verify <level|all> [--moves <m>]
                               replay a move string, or the saved solutions
                               (solutions/<game>/, also breadbox/), and check they win
  solve <level> [options]      search one level (see below)
  solve --all [options]        every level, one after another (also: solve all)
  solve --levels-list a,b,c [options]
  results                      regenerate results.md and .xlsx from results.csv

Two games: snakebird and primer (Snakebird Primer). A level is named by its scene
(Two_Birds_01) or by what the game calls it (11, star1, final), case-insensitive.
Put the game in front where both have such a level: primer/11, snakebird/Tutorial.
  --game snakebird|primer      only this game; without it, --all, info, verify all
                               and results take every game whose levels are extracted

Moves: U D L R, a digit 1-9 selects the snake. The arrows and coloured squares of the solution
files work too (see moves.rs).

solve options:
  --method M                 auto     compact = BFS for big levels, 5 to 10 times less
                                        memory; no portals, no snake that can
                                        grow past 8 cells (docs/013, docs/016)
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
  --no-record                         do not write docs/<game>/ and solutions/<game>/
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

/// The games a command is about: the one of `--game`, else every game whose levels
/// have been extracted.
fn corpora(args: &[String]) -> Result<Vec<Corpus>, String> {
    let root = sbsolve::repo_root();
    if let Some(key) = opt(args, "--game") {
        let game = Game::from_key(key).ok_or_else(|| format!("unknown game {key}: snakebird or primer"))?;
        let corpus = Corpus::open(&root, game)?;
        corpus.require_levels()?;
        return Ok(vec![corpus]);
    }
    let all = Game::ALL.into_iter().map(|g| Corpus::open(&root, g)).collect::<Result<Vec<_>, _>>()?;
    if !all.iter().any(Corpus::has_levels) {
        return Err(all.iter().map(|c| c.require_levels().unwrap_err()).collect::<Vec<_>>().join("\n"));
    }
    Ok(all)
}

/// Every level of the games, as (game's position in `corpora`, scene).
fn all_levels(corpora: &[Corpus]) -> Vec<(usize, String)> {
    corpora.iter().enumerate().flat_map(|(i, c)| c.level_names().into_iter().map(move |n| (i, n))).collect()
}

fn one_level<'a>(corpora: &'a [Corpus], name: Option<&String>, usage: &str) -> Result<(&'a Corpus, Level), String> {
    let (i, scene) = corpus::resolve(corpora, name.ok_or(usage)?)?;
    Ok((&corpora[i], corpora[i].load(&scene)?))
}

fn run(args: &[String]) -> Result<bool, String> {
    let Some(cmd) = args.first() else {
        println!("{HELP}");
        return Ok(true);
    };
    if matches!(cmd.as_str(), "help" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(true);
    }
    if !matches!(cmd.as_str(), "info" | "show" | "play" | "verify" | "solve" | "results") {
        return Err(format!("unknown command {cmd}\n\n{HELP}"));
    }
    let games = corpora(args)?;
    match cmd.as_str() {
        "info" => {
            for c in games.iter().filter(|c| c.has_levels()) {
                println!("{} ({} levels)", c.game.title(), c.index().len());
                for e in c.index() {
                    let lv = c.load(&e.scene)?;
                    let lens: Vec<String> = lv.snakes.iter().map(|s| s.body.len().to_string()).collect();
                    println!(
                        "{:>5} {:26} {:14} snakes {} (len {}) fruit {:2} boxes {} portals {} deathY {}{}",
                        e.label,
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
            }
            Ok(true)
        }
        "show" => {
            let (c, lv) = one_level(&games, args.get(1), "show <level>")?;
            let st = Sim::new(&lv).initial_state()?;
            println!("{} {} ({}), deathY {}", c.game.title(), lv.name, lv.world, lv.death_y);
            for (i, s) in lv.snakes.iter().enumerate() {
                println!("  snake {} = {} ({}), length {}", i + 1, s.name, ["red", "green", "blue", "yellow", "purple"][lv.colour(i)], s.body.len());
            }
            print!("{}", render(&lv, &st));
            Ok(true)
        }
        "play" => {
            let (_, lv) = one_level(&games, args.get(1), "play <level> <moves>")?;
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
                let (_, lv) = one_level(&games, Some(which), "")?;
                ok &= verify_one(&lv, moves::parse_for(&lv, m), "--moves");
            } else {
                let all = which.eq_ignore_ascii_case("all");
                let levels = if all { all_levels(&games) } else { vec![corpus::resolve(&games, which)?] };
                for (i, name) in levels {
                    let c = &games[i];
                    let lv = c.load(&name)?;
                    for (label, dir) in [("best", ""), ("breadbox", "breadbox")] {
                        let path = results::solution_path(c, dir, &lv.name);
                        if path.exists() {
                            ok &= verify_one(&lv, results::read_solution(&lv, &path), label);
                        }
                    }
                }
            }
            Ok(ok)
        }
        "solve" => solve(&games, &args[1..]),
        "results" => {
            for c in games.iter().filter(|c| c.has_levels()) {
                let mut rows = results::read(c);
                results::write(c, &mut rows)?;
                println!("wrote docs/{}/results.md ({} rows)", c.game.key(), rows.len());
            }
            Ok(true)
        }
        _ => unreachable!("checked above"),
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

fn solve(games: &[Corpus], args: &[String]) -> Result<bool, String> {
    let which = args.first().ok_or("solve <level> | --all | --levels-list a,b,c")?;
    let (names, batch) = if which == "--all" || which.eq_ignore_ascii_case("all") {
        (all_levels(games), true)
    } else if which == "--levels-list" {
        let list = args.get(1).ok_or("--levels-list a,b,c")?;
        let names = list.split(',').map(str::trim).filter(|s| !s.is_empty());
        (names.map(|n| corpus::resolve(games, n)).collect::<Result<Vec<_>, _>>()?, true)
    } else if which.starts_with("--") {
        return Err("solve <level> | --all | --levels-list a,b,c".into());
    } else {
        (vec![corpus::resolve(games, which)?], false)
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
    let width = names.iter().map(|n| n.1.len()).max().unwrap_or(0);
    for (i, name) in &names {
        let corpus = &games[*i];
        let lv = corpus.load(name)?;
        limits.progress_prefix = if batch { format!("{:width$}", lv.name) } else { String::new() };
        limits.bound = bound.unwrap_or_else(|| results::known_length(corpus, &lv));
        for m in &methods {
            let can = compact::takes(&lv);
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
                println!("    recorded: {}", results::record(corpus, &lv, &res)?);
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
