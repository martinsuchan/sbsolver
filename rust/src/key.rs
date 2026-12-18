//! Fixed-length byte encoding of a `State`, for the search's state store.
//!
//! Per snake: head cell (u16, 0xFFFF = exited), length (u8), then 2 bits per
//! body link (direction from one segment to the next). Per box: anchor cell
//! (u16, 0xFFFF = gone). Then the fruit bitmask and one byte per portal.
//!
//! With merging on, states that differ only in which of several interchangeable
//! objects stands where get one key (docs/010): the snake records are sorted, and
//! so are the anchors within each group of identical boxes. The rules never look
//! at a snake's colour or starting length, so all snakes are interchangeable.
//! `decode` returns the sorted state, whose snake numbers are slots, not the
//! level's snakes; `slot_to_snake` maps them back.
//!
//! Levels with portals are never merged. When one object leaves a portal in the
//! same step as another enters it, the lower id is handled first and decides what
//! the portal ends up receiving, so there ids do matter.

use crate::level::{Cell, Level};
use crate::physics::{Body, MAX_BOXES, MAX_SNAKES, State};

pub struct Codec {
    w: i32,
    n_snakes: usize,
    n_boxes: usize,
    link_bytes: usize,
    fruit_bytes: usize,
    n_portals: usize,
    pub stride: usize,
    merge_snakes: bool,
    /// Ids of identical boxes, for every group of two or more.
    box_groups: Vec<Vec<usize>>,
}

impl Codec {
    pub fn new(lv: &Level, merge: bool) -> Codec {
        let merge = merge && lv.portals.is_empty();
        let mut box_groups: Vec<Vec<usize>> = Vec::new();
        if merge {
            let kind = |i: usize| {
                let mut offsets = lv.boxes[i].offsets.clone();
                offsets.sort_unstable();
                (offsets, lv.boxes[i].pushable)
            };
            for i in 0..lv.boxes.len() {
                match box_groups.iter_mut().find(|g| kind(g[0]) == kind(i)) {
                    Some(g) => g.push(i),
                    None => box_groups.push(vec![i]),
                }
            }
            box_groups.retain(|g| g.len() > 1);
        }
        let link_bytes = (lv.max_len.saturating_sub(1) * 2).div_ceil(8);
        let fruit_bytes = lv.fruits.len().div_ceil(8);
        let stride = lv.snakes.len() * (3 + link_bytes) + lv.boxes.len() * 2 + fruit_bytes + lv.portals.len();
        Codec {
            w: lv.w,
            n_snakes: lv.snakes.len(),
            n_boxes: lv.boxes.len(),
            link_bytes,
            fruit_bytes,
            n_portals: lv.portals.len(),
            stride,
            merge_snakes: merge && lv.snakes.len() > 1,
            box_groups,
        }
    }

    /// How many ways to number the objects share one key (1 = nothing is merged).
    pub fn symmetry(&self) -> u64 {
        let fact = |n: usize| (1..=n as u64).product::<u64>();
        let snakes = if self.merge_snakes { fact(self.n_snakes) } else { 1 };
        snakes * self.box_groups.iter().map(|g| fact(g.len())).product::<u64>()
    }

    /// For a state with the level's own numbering: which snake each slot of its
    /// key holds. Exited snakes have equal records, and they cannot move.
    pub fn slot_to_snake(&self, st: &State) -> [usize; MAX_SNAKES] {
        let mut map = std::array::from_fn(|i| i);
        if self.merge_snakes {
            let size = 3 + self.link_bytes;
            let mut rec = vec![0u8; self.n_snakes * size];
            for (body, r) in st.snakes().iter().zip(rec.chunks_exact_mut(size)) {
                self.encode_snake(body, r);
            }
            map[..self.n_snakes].sort_by_key(|&i| &rec[i * size..(i + 1) * size]);
        }
        map
    }

    /// Writes one snake's record into zeroed bytes.
    fn encode_snake(&self, body: &Body, out: &mut [u8]) {
        if body.is_empty() {
            out[..2].copy_from_slice(&0xFFFFu16.to_le_bytes());
            return;
        }
        out[..2].copy_from_slice(&body[0].to_le_bytes());
        out[2] = body.len() as u8;
        for i in 1..body.len() {
            let d = body[i] as i32 - body[i - 1] as i32;
            let code = if d == self.w {
                0
            } else if d == -self.w {
                1
            } else if d == -1 {
                2
            } else {
                debug_assert_eq!(d, 1);
                3
            };
            let bit = (i - 1) * 2;
            out[3 + bit / 8] |= code << (bit % 8);
        }
    }

    pub fn encode(&self, st: &State, out: &mut [u8]) {
        debug_assert_eq!(out.len(), self.stride);
        out.fill(0);
        let size = 3 + self.link_bytes;
        let mut p = 0;
        for body in st.snakes() {
            self.encode_snake(body, &mut out[p..p + size]);
            p += size;
        }
        if self.merge_snakes {
            // Insertion sort of at most MAX_SNAKES records, in place.
            for i in 1..self.n_snakes {
                let mut j = i;
                while j > 0 {
                    let (a, b) = out[(j - 1) * size..(j + 1) * size].split_at_mut(size);
                    if *a <= *b {
                        break;
                    }
                    a.swap_with_slice(b);
                    j -= 1;
                }
            }
        }
        let mut boxes = [None; MAX_BOXES];
        boxes[..self.n_boxes].copy_from_slice(st.boxes());
        for g in &self.box_groups {
            let mut anchors = [None; MAX_BOXES];
            for (a, &i) in anchors.iter_mut().zip(g) {
                *a = boxes[i];
            }
            anchors[..g.len()].sort_unstable();
            for (a, &i) in anchors.iter().zip(g) {
                boxes[i] = *a;
            }
        }
        for b in &boxes[..self.n_boxes] {
            out[p..p + 2].copy_from_slice(&b.unwrap_or(0xFFFF).to_le_bytes());
            p += 2;
        }
        out[p..p + self.fruit_bytes].copy_from_slice(&st.fruit.to_le_bytes()[..self.fruit_bytes]);
        p += self.fruit_bytes;
        out[p..p + self.n_portals].copy_from_slice(st.recv());
    }

    pub fn decode(&self, k: &[u8]) -> State {
        let mut st = State::blank(self.n_snakes, self.n_boxes, self.n_portals);
        let mut p = 0;
        for s in 0..self.n_snakes {
            let head = u16::from_le_bytes([k[p], k[p + 1]]);
            let mut body = Body::EMPTY;
            if head != 0xFFFF {
                let len = k[p + 2] as usize;
                let mut c = head;
                body.push(c);
                for i in 1..len {
                    let bit = (i - 1) * 2;
                    let code = (k[p + 3 + bit / 8] >> (bit % 8)) & 3;
                    let d = [self.w, -self.w, -1, 1][code as usize];
                    c = (c as i32 + d) as Cell;
                    body.push(c);
                }
            }
            st.snakes_mut()[s] = body;
            p += 3 + self.link_bytes;
        }
        for b in 0..self.n_boxes {
            let a = u16::from_le_bytes([k[p], k[p + 1]]);
            st.boxes_mut()[b] = if a == 0xFFFF { None } else { Some(a) };
            p += 2;
        }
        let mut fb = [0u8; 8];
        fb[..self.fruit_bytes].copy_from_slice(&k[p..p + self.fruit_bytes]);
        p += self.fruit_bytes;
        st.fruit = u64::from_le_bytes(fb);
        st.recv_mut().copy_from_slice(&k[p..p + self.n_portals]);
        st
    }
}
