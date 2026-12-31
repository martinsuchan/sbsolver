//! Static level description: walls, spikes, fruit, goal, portals and the start
//! positions of snakes and boxes, mapped onto a dense grid with a safety margin.
//!
//! Game coordinates are the integer cell coordinates the game itself uses
//! (y grows upwards). The grid adds a margin wide enough that no object can ever
//! reach its outermost ring (`BORDER`); reaching it anyway is counted by the
//! physics as a bounds hit, which would mean the margin is too small.

use serde::Deserialize;
use std::path::Path;

/// Index of a grid cell: `gy * w + gx`.
pub type Cell = u16;

pub mod flag {
    pub const WALL: u8 = 1;
    pub const SPIKE: u8 = 2;
    pub const FRUIT: u8 = 4;
    pub const GOAL: u8 = 8;
    pub const PORTAL: u8 = 16;
    /// Outermost ring of the grid; acts as a wall and is counted as a bounds hit.
    pub const BORDER: u8 = 32;
    /// Game y <= deathY: a head may not move here, an unsupported object here dies.
    pub const DEAD: u8 = 64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Up, Dir::Down, Dir::Left, Dir::Right];

    pub fn letter(self) -> char {
        match self {
            Dir::Up => 'U',
            Dir::Down => 'D',
            Dir::Left => 'L',
            Dir::Right => 'R',
        }
    }

    pub fn from_letter(c: char) -> Option<Dir> {
        match c.to_ascii_uppercase() {
            'U' => Some(Dir::Up),
            'D' => Some(Dir::Down),
            'L' => Some(Dir::Left),
            'R' => Some(Dir::Right),
            _ => None,
        }
    }

    pub fn arrow(self) -> char {
        match self {
            Dir::Up => '\u{1F809}',
            Dir::Down => '\u{1F80B}',
            Dir::Left => '\u{1F808}',
            Dir::Right => '\u{1F80A}',
        }
    }

    pub fn from_arrow(c: char) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.arrow() == c)
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug)]
pub struct SnakeDef {
    pub name: String,
    /// Start body, head first.
    pub body: Vec<Cell>,
}

#[derive(Clone, Debug)]
pub struct BoxDef {
    pub name: String,
    pub start: Cell,
    /// Shape relative to the anchor, in game units.
    pub shape: Vec<(i32, i32)>,
    /// Same shape as cell-index offsets.
    pub offsets: Vec<i32>,
    pub pushable: bool,
}

#[derive(Clone, Debug)]
pub struct Portal {
    pub cell: Cell,
    /// Index of the paired portal.
    pub exit: usize,
}

#[derive(Clone, Debug)]
pub struct Fruit {
    pub name: String,
    pub cell: Cell,
}

#[derive(Clone, Debug)]
pub struct Level {
    pub name: String,
    pub world: String,
    pub w: i32,
    pub h: i32,
    /// Game coordinate of grid column 0 / row 0.
    pub ox: i32,
    pub oy: i32,
    pub death_y: f32,
    pub flags: Vec<u8>,
    /// Per cell: index into `fruits` (meaningful where `FRUIT` is set).
    pub fruit_at: Vec<u8>,
    /// Per cell: index into `portals` (meaningful where `PORTAL` is set).
    pub portal_at: Vec<u8>,
    pub fruits: Vec<Fruit>,
    pub goal: Option<Cell>,
    pub portals: Vec<Portal>,
    pub snakes: Vec<SnakeDef>,
    pub boxes: Vec<BoxDef>,
    /// Longest any snake can become (start length + every fruit).
    pub max_len: usize,
    /// Objects the loader saw but the physics does not model.
    pub unsupported: Vec<String>,
}

/// Level content in game coordinates, before it is laid onto the grid.
#[derive(Default, Debug)]
pub struct RawLevel {
    pub name: String,
    pub world: String,
    pub death_y: f32,
    pub walls: Vec<(i32, i32)>,
    pub spikes: Vec<(i32, i32)>,
    pub fruits: Vec<(String, (i32, i32))>,
    pub goal: Option<(i32, i32)>,
    /// Cell and index of the paired portal.
    pub portals: Vec<((i32, i32), usize)>,
    /// Name and absolute body, head first.
    pub snakes: Vec<(String, Vec<(i32, i32)>)>,
    /// Name, anchor, shape relative to anchor, pushable.
    pub boxes: Vec<(String, (i32, i32), Vec<(i32, i32)>, bool)>,
    pub unsupported: Vec<String>,
}

#[derive(Deserialize)]
struct JsonLevel {
    scene: String,
    #[serde(default)]
    world: Option<String>,
    #[serde(rename = "deathY")]
    death_y: f32,
    objects: Vec<JsonObject>,
}

#[derive(Deserialize)]
struct JsonObject {
    name: String,
    x: i32,
    y: i32,
    kind: String,
    #[serde(default)]
    shape: Option<Vec<[i32; 2]>>,
    #[serde(default)]
    pushable: Option<bool>,
    #[serde(default)]
    endpoint: Option<usize>,
}

/// Snake.Setup: the part at (0,0) is the head; the rest is ordered by repeatedly
/// swapping in the first remaining part adjacent to the previous one.
pub fn order_snake_body(mut parts: Vec<(i32, i32)>, head: (i32, i32)) -> Vec<(i32, i32)> {
    let h = parts.iter().position(|&p| p == head).expect("snake has no head cell");
    parts.swap(0, h);
    for j in 1..parts.len() {
        let prev = parts[j - 1];
        if let Some(k) = (j..parts.len()).find(|&k| (prev.0 - parts[k].0).abs() + (prev.1 - parts[k].1).abs() == 1) {
            parts.swap(j, k);
        }
    }
    parts
}

impl RawLevel {
    pub fn from_json_str(text: &str) -> Result<RawLevel, String> {
        let j: JsonLevel = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut raw = RawLevel {
            name: j.scene.clone(),
            world: j.world.clone().unwrap_or_default(),
            death_y: j.death_y,
            ..Default::default()
        };
        let mut portal_of_object = vec![None; j.objects.len()];
        for (i, o) in j.objects.iter().enumerate() {
            if o.kind == "portal" {
                portal_of_object[i] = Some(raw.portals.len());
                raw.portals.push(((o.x, o.y), usize::MAX));
            }
        }
        for (i, o) in j.objects.iter().enumerate() {
            let cells = || -> Vec<(i32, i32)> {
                match &o.shape {
                    Some(s) if !s.is_empty() => s.iter().map(|p| (o.x + p[0], o.y + p[1])).collect(),
                    _ => vec![(o.x, o.y)],
                }
            };
            match o.kind.as_str() {
                "wall" => raw.walls.extend(cells()),
                "spike" => raw.spikes.extend(cells()),
                "fruit" => raw.fruits.push((o.name.clone(), (o.x, o.y))),
                "goal" => {
                    if raw.goal.is_some() {
                        raw.unsupported.push(format!("second goal {}", o.name));
                    }
                    raw.goal = Some((o.x, o.y));
                }
                "portal" => {
                    let me = portal_of_object[i].unwrap();
                    let exit = o.endpoint.and_then(|e| portal_of_object.get(e).copied().flatten());
                    match exit {
                        Some(e) => raw.portals[me].1 = e,
                        None => raw.unsupported.push(format!("portal {} without endpoint", o.name)),
                    }
                }
                "snake" => raw.snakes.push((o.name.clone(), cells())),
                "box" => {
                    let shape = o
                        .shape
                        .as_ref()
                        .map(|s| s.iter().map(|p| (p[0], p[1])).collect())
                        .unwrap_or_else(|| vec![(0, 0)]);
                    raw.boxes.push((o.name.clone(), (o.x, o.y), shape, o.pushable.unwrap_or(true)));
                }
                other => raw.unsupported.push(format!("{} ({other})", o.name)),
            }
        }
        Ok(raw)
    }

    /// Micro-level notation for tests. Rows top-down; the bottom row is y = 0.
    /// `#` wall, `^` spike, `o` fruit, `@` goal, `O` portal (paired 1st-2nd,
    /// 3rd-4th in reading order), `R G B Y` snake heads with bodies `r g b y`,
    /// `1`-`9` boxes, `.` or space empty.
    pub fn from_ascii(name: &str, rows: &[&str], death_y: f32) -> RawLevel {
        let mut raw = RawLevel {
            name: name.to_string(),
            world: "test".into(),
            death_y,
            ..Default::default()
        };
        let n = rows.len() as i32;
        let mut heads: Vec<(char, (i32, i32))> = Vec::new();
        let mut bodies: Vec<(char, (i32, i32))> = Vec::new();
        let mut box_cells: Vec<(char, (i32, i32))> = Vec::new();
        let mut portal_cells = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let y = n - 1 - r as i32;
            for (x, c) in row.chars().enumerate() {
                let p = (x as i32, y);
                match c {
                    '#' => raw.walls.push(p),
                    '^' => raw.spikes.push(p),
                    'o' => raw.fruits.push((format!("Fruit{}", raw.fruits.len()), p)),
                    '@' => raw.goal = Some(p),
                    'O' => portal_cells.push(p),
                    'R' | 'G' | 'B' | 'Y' => heads.push((c, p)),
                    'r' | 'g' | 'b' | 'y' => bodies.push((c.to_ascii_uppercase(), p)),
                    '1'..='9' => box_cells.push((c, p)),
                    '.' | ' ' => {}
                    _ => panic!("unknown micro-level char {c:?}"),
                }
            }
        }
        for (i, p) in portal_cells.iter().enumerate() {
            raw.portals.push((*p, i ^ 1));
        }
        for letter in ['R', 'G', 'B', 'Y'] {
            if let Some(&(_, head)) = heads.iter().find(|h| h.0 == letter) {
                let mut parts = vec![head];
                parts.extend(bodies.iter().filter(|b| b.0 == letter).map(|b| b.1));
                raw.snakes.push((format!("Snake{letter}"), order_snake_body(parts, head)));
            }
        }
        for digit in '1'..='9' {
            let cells: Vec<_> = box_cells.iter().filter(|b| b.0 == digit).map(|b| b.1).collect();
            if let Some(&anchor) = cells.first() {
                let shape = cells.iter().map(|c| (c.0 - anchor.0, c.1 - anchor.1)).collect();
                raw.boxes.push((format!("Box{digit}"), anchor, shape, true));
            }
        }
        raw
    }
}

impl Level {
    /// A snake's colour in the games: 0 red (Snake01), 1 green (Snake02), 2 blue
    /// (Snake03), 3 yellow (Snake05, only in Primer); docs/014, docs/015. Snakes with
    /// other names count on by position.
    pub fn colour(&self, snake: usize) -> usize {
        match self.snakes[snake].name.as_str() {
            "Snake01" => 0,
            "Snake02" => 1,
            "Snake03" => 2,
            "Snake05" => 3,
            _ => snake % 5,
        }
    }

    pub fn load(path: &Path) -> Result<Level, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Level::build(RawLevel::from_json_str(&text)?))
    }

    pub fn from_ascii(rows: &[&str], death_y: f32) -> Level {
        Level::build(RawLevel::from_ascii("micro", rows, death_y))
    }

    pub fn build(raw: RawLevel) -> Level {
        let mut all: Vec<(i32, i32)> = Vec::new();
        all.extend(&raw.walls);
        all.extend(&raw.spikes);
        all.extend(raw.fruits.iter().map(|f| f.1));
        all.extend(raw.goal);
        all.extend(raw.portals.iter().map(|p| p.0));
        for s in &raw.snakes {
            all.extend(&s.1);
        }
        let mut box_extent = 0;
        for b in &raw.boxes {
            for d in &b.2 {
                all.push((b.1.0 + d.0, b.1.1 + d.1));
            }
            let wx = b.2.iter().map(|d| d.0).max().unwrap() - b.2.iter().map(|d| d.0).min().unwrap() + 1;
            let wy = b.2.iter().map(|d| d.1).max().unwrap() - b.2.iter().map(|d| d.1).min().unwrap() + 1;
            box_extent += wx.max(wy);
        }
        let longest = raw.snakes.iter().map(|s| s.1.len()).max().unwrap_or(0) + raw.fruits.len();
        let total_len: usize = raw.snakes.iter().map(|s| s.1.len()).sum::<usize>() + raw.fruits.len();
        // Anything can rise at most by stacking every snake and box; sideways a snake
        // can overhang by its length. Plus the border ring and slack.
        let margin = (total_len as i32) + box_extent + 3;
        let minx = all.iter().map(|p| p.0).min().unwrap_or(0);
        let maxx = all.iter().map(|p| p.0).max().unwrap_or(0);
        let miny = all.iter().map(|p| p.1).min().unwrap_or(0);
        let maxy = all.iter().map(|p| p.1).max().unwrap_or(0);
        let ox = minx - margin;
        let oy = miny.min(raw.death_y.floor() as i32) - 3;
        let w = maxx + margin - ox + 1;
        let h = maxy + margin - oy + 1;
        assert!(w * h < u16::MAX as i32, "level grid too large");
        let mut lv = Level {
            name: raw.name,
            world: raw.world,
            w,
            h,
            ox,
            oy,
            death_y: raw.death_y,
            flags: vec![0; (w * h) as usize],
            fruit_at: vec![0; (w * h) as usize],
            portal_at: vec![0; (w * h) as usize],
            fruits: Vec::new(),
            goal: None,
            portals: Vec::new(),
            snakes: Vec::new(),
            boxes: Vec::new(),
            max_len: longest,
            unsupported: raw.unsupported,
        };
        for gy in 0..h {
            for gx in 0..w {
                let c = (gy * w + gx) as usize;
                if gx == 0 || gy == 0 || gx == w - 1 || gy == h - 1 {
                    lv.flags[c] |= flag::BORDER;
                }
                if ((gy + oy) as f32) <= raw.death_y {
                    lv.flags[c] |= flag::DEAD;
                }
            }
        }
        for &p in &raw.walls {
            let c = lv.cell(p.0, p.1);
            lv.flags[c as usize] |= flag::WALL;
        }
        for &p in &raw.spikes {
            let c = lv.cell(p.0, p.1);
            lv.flags[c as usize] |= flag::SPIKE;
        }
        assert!(raw.fruits.len() <= 64, "more than 64 fruits");
        for (i, (name, p)) in raw.fruits.into_iter().enumerate() {
            let c = lv.cell(p.0, p.1);
            lv.flags[c as usize] |= flag::FRUIT;
            lv.fruit_at[c as usize] = i as u8;
            lv.fruits.push(Fruit { name, cell: c });
        }
        if let Some(g) = raw.goal {
            let c = lv.cell(g.0, g.1);
            lv.flags[c as usize] |= flag::GOAL;
            lv.goal = Some(c);
        }
        for (i, (p, exit)) in raw.portals.into_iter().enumerate() {
            let c = lv.cell(p.0, p.1);
            lv.flags[c as usize] |= flag::PORTAL;
            lv.portal_at[c as usize] = i as u8;
            lv.portals.push(Portal { cell: c, exit });
        }
        for (name, body) in raw.snakes {
            let body = body.iter().map(|p| lv.cell(p.0, p.1)).collect();
            lv.snakes.push(SnakeDef { name, body });
        }
        for (name, anchor, shape, pushable) in raw.boxes {
            let start = lv.cell(anchor.0, anchor.1);
            let offsets = shape.iter().map(|d| d.0 + d.1 * w).collect();
            lv.boxes.push(BoxDef { name, start, shape, offsets, pushable });
        }
        lv
    }

    /// Grid cell of a game coordinate.
    pub fn cell(&self, x: i32, y: i32) -> Cell {
        let gx = x - self.ox;
        let gy = y - self.oy;
        assert!(gx >= 0 && gy >= 0 && gx < self.w && gy < self.h, "({x},{y}) outside the grid");
        (gy * self.w + gx) as Cell
    }

    /// Game coordinate of a grid cell.
    pub fn xy(&self, c: Cell) -> (i32, i32) {
        let c = c as i32;
        (c % self.w + self.ox, c / self.w + self.oy)
    }

    pub fn offset(&self, d: Dir) -> i32 {
        match d {
            Dir::Up => self.w,
            Dir::Down => -self.w,
            Dir::Left => -1,
            Dir::Right => 1,
        }
    }

    pub fn n_objects(&self) -> usize {
        self.snakes.len() + self.boxes.len()
    }

    /// Bounding box (game coordinates) of the level content, for printing.
    pub fn content_bounds(&self) -> (i32, i32, i32, i32) {
        let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for c in 0..self.flags.len() {
            let f = self.flags[c];
            if f & (flag::WALL | flag::SPIKE | flag::FRUIT | flag::GOAL | flag::PORTAL) != 0 {
                let (x, y) = self.xy(c as Cell);
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
        for s in &self.snakes {
            for &c in &s.body {
                let (x, y) = self.xy(c);
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
        b
    }
}
