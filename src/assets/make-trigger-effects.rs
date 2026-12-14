// SPDX-License-Identifier: AGPL-3.0-or-later
// Draws how R2 pushes back per weapon, from the effects src/plugins/ps5-triggers sends, as an
// animated GIF: cargo run --release --bin make-trigger-effects -- <folder>, run in src/assets.
use render::{FONT, Renderer};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::LazyLock;
use std::{borrow::Cow, env, error::Error, fs::File, io::BufWriter, path::Path};

const W: f64 = 1200.0;
const H: f64 = 890.0;
const BG: &str = "#0d1b33";
const TEXT: &str = "#eef3fb";
const TEXT2: &str = "#b4c3da";
const MUTED: &str = "#8396b5";
const GRID: &str = "#1d3153";
const BASE: &str = "#566b8f";
const RESIST: &str = "#3987e5";
const PULSE: &str = "#d95926";
const X0: f64 = 360.0;
const X1: f64 = 1150.0;
const LEVEL: f64 = 24.0;
const AMP: f64 = 16.0;
const FRAME: u32 = 40;

// Effect positions as weapon() of ps5-triggers.c sends them, and the R2 reading (0 to 255) at which a
// test in the game saw each section end give way. Positions below 0x90 are placed on a line from 0.
const MEASURED: [(f64, f64); 5] = [
    (0.0, 0.0),
    (0x90 as f64, 171.0),
    (0xA0 as f64, 205.0),
    (0xB0 as f64, 225.0),
    (255.0, 255.0),
];
const FIRE: f64 = 232.0;
const EFFECTS: [(&str, u8, Option<u8>); 5] = [
    ("Pistols", 0x60, Some(0x90)),
    ("Shotguns", 0x50, Some(0xA0)),
    ("Sniper rifles", 0x70, Some(0xB0)),
    ("Rocket launcher", 0xA0, Some(0xB0)),
    ("Automatic guns", 0x28, None),
];

fn r2(p: u8) -> f64 {
    let p = p as f64;
    let ((a, ra), (b, rb)) = MEASURED
        .windows(2)
        .map(|w| (w[0], w[1]))
        .find(|&(_, (b, _))| p <= b)
        .unwrap();
    ra + (rb - ra) * (p - a) / (b - a)
}

static CLICKS: LazyLock<Vec<(&str, f64, Option<f64>)>> = LazyLock::new(|| {
    EFFECTS
        .iter()
        .map(|&(n, s, e)| (n, r2(s), e.map(r2)))
        .collect()
});
// shotGap() of ps5-triggers.c: each bullet pulses R2 at 2000/gap Hz for gap/2 ms.
const AUTOS: [(&str, i64); 3] = [
    ("Submachine guns", 66),
    ("Assault rifles", 133),
    ("Flamethrower, minigun", 36),
];
const T0: f64 = -60.0;
const T1: f64 = 400.0;
const YA: f64 = 214.0;
const YB: f64 = 632.0;
const ROW: f64 = 56.0;

fn pct(p: f64) -> i64 {
    (p * 100.0 / 255.0).round_ties_even() as i64
}

fn xa(p: f64) -> f64 {
    X0 + (X1 - X0) * p / 255.0
}

fn xb(t: f64) -> f64 {
    X0 + (X1 - X0) * (t - T0) / (T1 - T0)
}

fn styled(
    (x, y): (f64, f64),
    s: &str,
    size: u32,
    fill: &str,
    bold: bool,
    anchor: &str,
    opacity: f64,
) -> String {
    let weight = if bold { r#" font-weight="700""# } else { "" };
    format!(
        r#"<text x="{x:.1}" y="{y:.1}" font-family="{FONT}" font-size="{size}"{weight} fill="{fill}" text-anchor="{anchor}" opacity="{opacity:.2}">{s}</text>"#
    )
}

fn text(x: f64, y: f64, s: &str, size: u32, fill: &str) -> String {
    styled((x, y), s, size, fill, false, "start", 1.0)
}

fn bold(x: f64, y: f64, s: &str, size: u32, anchor: &str) -> String {
    styled((x, y), s, size, TEXT, true, anchor, 1.0)
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64, stroke: &str, width: f64, extra: &str) -> String {
    format!(
        r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{stroke}" stroke-width="{width}" stroke-linecap="round"{extra}/>"#
    )
}

fn bar(x0: f64, x1: f64, top: f64, base: f64) -> String {
    let r = 4.0;
    format!(
        r#"<path d="M {x0:.1} {base} V {} Q {x0:.1} {top} {:.1} {top} H {:.1} Q {x1:.1} {top} {x1:.1} {} V {base} Z" fill="{RESIST}"/>"#,
        top + r,
        x0 + r,
        x1 - r,
        top + r
    )
}

fn wave(t0: f64, length: f64, base: f64) -> String {
    let pts: Vec<String> = (0..33)
        .map(|i| {
            let t = t0 + length * i as f64 / 32.0;
            format!(
                "{:.1},{:.1}",
                xb(t),
                base - AMP * (2.0 * PI * i as f64 / 32.0).sin()
            )
        })
        .collect();
    format!(
        r#"<polyline points="{}" fill="none" stroke="{PULSE}" stroke-width="2.5" stroke-linejoin="round"/>"#,
        pts.join(" ")
    )
}

fn a_base(i: usize) -> f64 {
    YA + i as f64 * ROW + 40.0
}

fn b_base(i: usize) -> f64 {
    YB + i as f64 * ROW + 34.0
}

fn a_shapes() -> String {
    let mut parts = String::new();
    for (i, &(_, s, e)) in CLICKS.iter().enumerate() {
        let base = a_base(i);
        parts += &bar(xa(s), xa(e.unwrap_or(255.0)), base - LEVEL, base);
        if let Some(e) = e {
            parts += &line(xa(e), base - LEVEL - 7.0, xa(e), base, TEXT, 2.5, "");
        }
    }
    parts
}

fn b_shapes() -> String {
    let mut parts = String::new();
    for (i, &(_, gap)) in AUTOS.iter().enumerate() {
        let base = b_base(i);
        parts += &bar(xb(T0), xb(0.0), base - LEVEL, base);
        let mut k = 0;
        while ((k * gap) as f64) < T1 {
            parts += &wave((k * gap) as f64, (gap / 2) as f64, base);
            k += 1;
        }
    }
    parts
}

fn b_level(gap: i64, base: f64, t: f64) -> f64 {
    if t < 0.0 {
        return base - LEVEL;
    }
    let (dt, half) = (t % gap as f64, (gap / 2) as f64);
    if dt < half {
        base - AMP * (2.0 * PI * dt / half).sin()
    } else {
        base
    }
}

fn static_part() -> String {
    let mut p = vec![
        format!(r#"<rect width="{W}" height="{H}" fill="{BG}"/>"#),
        bold(40.0, 52.0, "How R2 pushes back, per weapon", 30, "start"),
        text(
            40.0,
            84.0,
            "R2's own spring always pushes back. The effects add the lightest level on top: \
              force 0, vibration strength 1.",
            17,
            TEXT2,
        ),
    ];
    let mut lx = 40.0;
    p.push(line(lx, 129.0, lx + 34.0, 129.0, BASE, 2.0, ""));
    p.push(text(lx + 44.0, 128.0, "R2's own spring only", 16, TEXT2));
    lx += 230.0;
    p.push(bar(lx, lx + 34.0, 112.0, 130.0));
    p.push(text(lx + 44.0, 128.0, "Light resistance on top", 16, TEXT2));
    lx += 250.0;
    p.push(line(lx + 10.0, 110.0, lx + 10.0, 130.0, TEXT, 2.5, ""));
    p.push(text(
        lx + 24.0,
        128.0,
        "Click: the resistance gives way",
        16,
        TEXT2,
    ));
    lx += 300.0;
    let pts: Vec<String> = (0..17)
        .map(|i| {
            format!(
                "{:.1},{:.1}",
                lx + 34.0 * i as f64 / 16.0,
                121.0 - 8.0 * (2.0 * PI * i as f64 / 16.0).sin()
            )
        })
        .collect();
    p.push(format!(
        r#"<polyline points="{}" fill="none" stroke="{PULSE}" stroke-width="2.5"/>"#,
        pts.join(" ")
    ));
    p.push(text(lx + 44.0, 128.0, "Pulse, one per bullet", 16, TEXT2));

    p.push(bold(
        40.0,
        178.0,
        "Pressing R2: resistance by how far it is pressed in",
        20,
        "start",
    ));
    let last = YA + CLICKS.len() as f64 * ROW;
    for q in [0.0, 64.0, 128.0, 191.0, 255.0] {
        p.push(line(xa(q), YA, xa(q), last, GRID, 1.0, ""));
        p.push(styled(
            (xa(q), last + 22.0),
            &format!("{}%", pct(q)),
            15,
            MUTED,
            false,
            "middle",
            1.0,
        ));
    }
    p.push(text(40.0, last + 22.0, "R2 pressed in", 15, MUTED));
    let fire_end = a_base(CLICKS.len() - 2) + 6.0;
    p.push(line(
        xa(FIRE),
        YA,
        xa(FIRE),
        fire_end,
        TEXT,
        2.0,
        r#" stroke-dasharray="5 5""#,
    ));
    p.push(bold(xa(FIRE), last + 22.0, "game fires", 15, "middle"));
    p.push(text(
        40.0,
        last + 48.0,
        "Clicks and where the game fires measured in GTA IV; \
                where each resistance starts is placed between them.",
        15,
        MUTED,
    ));
    for (i, &(name, s, e)) in CLICKS.iter().enumerate() {
        let top = YA + i as f64 * ROW;
        p.push(text(40.0, top + 24.0, name, 18, TEXT));
        let note = match e {
            Some(e) => format!("resists from about {}%, clicks at {}%", pct(s), pct(e)),
            None => format!("from about {}%, until the first bullet", pct(s)),
        };
        p.push(text(40.0, top + 45.0, &note, 15, TEXT2));
        p.push(line(X0, a_base(i), X1, a_base(i), BASE, 2.0, ""));
    }

    p.push(bold(
        40.0,
        572.0,
        "Holding R2 on an automatic gun: spring only, with one pulse per bullet",
        20,
        "start",
    ));
    p.push(text(
        40.0,
        598.0,
        "Shown 10 times slower. The light resistance comes back 400 ms after the last bullet.",
        15,
        TEXT2,
    ));
    let last = YB + AUTOS.len() as f64 * ROW;
    for t in [0, 100, 200, 300, 400] {
        p.push(line(xb(t as f64), YB, xb(t as f64), last, GRID, 1.0, ""));
        p.push(styled(
            (xb(t as f64), last + 22.0),
            &format!("{t} ms"),
            15,
            MUTED,
            false,
            "middle",
            1.0,
        ));
    }
    p.push(text(40.0, last + 22.0, "After the first bullet", 15, MUTED));
    for (i, &(name, gap)) in AUTOS.iter().enumerate() {
        let top = YB + i as f64 * ROW;
        p.push(text(40.0, top + 24.0, name, 18, TEXT));
        p.push(text(
            40.0,
            top + 45.0,
            &format!("{} Hz for {} ms, every {gap} ms", 2000 / gap, gap / 2),
            15,
            TEXT2,
        ));
        p.push(line(X0, b_base(i), X1, b_base(i), BASE, 2.0, ""));
    }

    p.push(text(
        40.0,
        866.0,
        "Spring only: unarmed, melee weapons, grenades, molotovs, an empty clip, vehicles, menus, \
                cutscenes, and L2 always.",
        15,
        TEXT2,
    ));
    p.concat()
}

static STATIC: LazyLock<String> = LazyLock::new(static_part);
static A_SHAPES: LazyLock<String> = LazyLock::new(a_shapes);
static B_SHAPES: LazyLock<String> = LazyLock::new(b_shapes);

struct Press {
    marker: f64,
    reveal: f64,
    clicks: Vec<(usize, f64)>,
}

fn frame(a: Option<&Press>, b: Option<f64>) -> String {
    let mut defs = format!(
        r#"<defs><g id="a">{}</g><g id="b" clip-path="url(#pb)">{}</g>"#,
        *A_SHAPES, *B_SHAPES
    );
    defs += &format!(
        r#"<clipPath id="pb"><rect x="{X0}" y="0" width="{}" height="{H}"/></clipPath>"#,
        X1 - X0
    );
    let mut body = Vec::new();
    match a {
        Some(a) => {
            defs += &format!(
                r#"<clipPath id="ca"><rect x="0" y="0" width="{:.1}" height="{H}"/></clipPath>"#,
                xa(a.reveal)
            );
            body.extend([
                r##"<use href="#a" opacity="0.35"/>"##.to_string(),
                r##"<use href="#a" clip-path="url(#ca)"/>"##.to_string(),
            ]);
        }
        None => body.push(r##"<use href="#a"/>"##.to_string()),
    }
    match b {
        Some(t) => {
            defs += &format!(
                r#"<clipPath id="cb"><rect x="0" y="0" width="{:.1}" height="{H}"/></clipPath>"#,
                xb(t)
            );
            body.extend([
                r##"<use href="#b" opacity="0.35"/>"##.to_string(),
                r##"<use href="#b" clip-path="url(#cb)"/>"##.to_string(),
            ]);
        }
        None => body.push(r##"<use href="#b"/>"##.to_string()),
    }

    if let Some(a) = a {
        let m = a.marker;
        let x = xa(m);
        body.push(line(
            x,
            YA - 6.0,
            x,
            YA + CLICKS.len() as f64 * ROW,
            TEXT,
            2.0,
            r#" opacity="0.8""#,
        ));
        body.push(bold(
            x.clamp(X0 + 40.0, X1 - 40.0),
            YA - 12.0,
            &format!("R2 {}%", pct(m)),
            15,
            "middle",
        ));
        for (i, &(_, s, e)) in CLICKS.iter().enumerate() {
            let base = a_base(i);
            let y = if s <= m && m <= e.unwrap_or(255.0) {
                base - LEVEL
            } else {
                base
            };
            body.push(format!(r#"<circle cx="{x:.1}" cy="{y}" r="6" fill="{TEXT}" stroke="{BG}" stroke-width="2"/>"#));
        }
        for &(i, opacity) in &a.clicks {
            let e = CLICKS[i].2.unwrap();
            body.push(styled(
                (xa(e) - 6.0, a_base(i) - LEVEL - 6.0),
                "click",
                15,
                TEXT,
                true,
                "end",
                opacity,
            ));
        }
    }
    if let Some(t) = b {
        let x = xb(t);
        body.push(line(
            x,
            YB - 6.0,
            x,
            YB + AUTOS.len() as f64 * ROW,
            TEXT,
            2.0,
            r#" opacity="0.8""#,
        ));
        let label = if t < 0.0 {
            "R2 held, no bullet yet".to_string()
        } else {
            format!("{t:.0} ms")
        };
        body.push(bold(
            x.clamp(X0 + 80.0, X1 - 40.0),
            YB - 12.0,
            &label,
            15,
            "middle",
        ));
        for (i, &(_, gap)) in AUTOS.iter().enumerate() {
            let y = b_level(gap, b_base(i), t);
            body.push(format!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="6" fill="{TEXT}" stroke="{BG}" stroke-width="2"/>"#));
        }
    }
    defs += "</defs>";
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">{defs}{}{}</svg>"#,
        *STATIC,
        body.concat()
    )
}

fn ease(u: f64) -> f64 {
    u * u * (3.0 - 2.0 * u)
}

fn timeline() -> Vec<(String, u32)> {
    let mut frames = vec![(frame(None, None), 1500)];
    let press = (0..40)
        .map(|i| 255.0 * ease(i as f64 / 39.0))
        .chain([255.0; 12]);
    let release = (0..25).map(|i| 255.0 * (1.0 - ease(i as f64 / 24.0)));
    let mut crossed: [Option<usize>; 5] = [None; 5];
    for (f, m) in press.chain(release).enumerate() {
        let reveal = if f < 40 { m } else { 255.0 };
        let mut clicks = Vec::new();
        for (i, &(_, _, e)) in CLICKS.iter().enumerate() {
            if e.is_some_and(|e| f < 40 && m >= e) && crossed[i].is_none() {
                crossed[i] = Some(f);
            }
            let j = f as i64 - crossed[i].map_or(-99, |c| c as i64);
            if (0..15).contains(&j) {
                clicks.push((
                    i,
                    if j < 9 {
                        1.0
                    } else {
                        1.0 - (j - 8) as f64 / 7.0
                    },
                ));
            }
        }
        frames.push((
            frame(
                Some(&Press {
                    marker: m,
                    reveal,
                    clicks,
                }),
                None,
            ),
            FRAME,
        ));
    }
    frames.push((frame(None, None), 600));
    for i in 0..115 {
        frames.push((frame(None, Some(T0 + (460 * i) as f64 / 114.0)), FRAME));
    }
    frames.push((frame(None, Some(T1)), 600));
    frames
}

// Pillow's median cut (src/libImaging/Quant.c), which the GIF's palette came from before: split the
// box with the most pixels at its median on the channel whose range, weighted 77/150/29, is widest.
fn median_cut(pixels: &[[u8; 3]], colors: usize) -> Vec<[u8; 3]> {
    let mut counts: HashMap<[u8; 3], u64> = HashMap::new();
    for p in pixels {
        *counts.entry(*p).or_default() += 1;
    }
    let shift = |p: [u8; 3], s: u32| p.map(|c| c >> s);
    let mut scale = 0;
    let mut hist: HashMap<[u8; 3], u64>;
    loop {
        hist = HashMap::new();
        for (&p, &n) in &counts {
            *hist.entry(shift(p, scale)).or_default() += n;
        }
        if hist.len() <= 65536 {
            break;
        }
        scale += 1;
    }
    let hist: Vec<([u8; 3], u64)> = hist.into_iter().collect();

    struct Node {
        members: Vec<usize>,
        count: u64,
        children: Option<(usize, usize)>,
    }
    let mut nodes = vec![Node {
        members: (0..hist.len()).collect(),
        count: pixels.len() as u64,
        children: None,
    }];
    let range = |members: &[usize], axis: usize| {
        let values = members.iter().map(|&m| hist[m].0[axis] as i64);
        values.clone().max().unwrap() - values.min().unwrap()
    };
    // QuantHeap.c's binary heap, as ties between boxes of equal pixel counts fall by its order.
    let mut heap: Vec<usize> = vec![0, 0];
    let mut remaining = colors;
    'split: loop {
        remaining -= 1;
        if remaining == 0 {
            break;
        }
        let node = loop {
            if heap.len() == 1 {
                break 'split;
            }
            let top = heap[1];
            let v = heap.pop().unwrap();
            let count = heap.len() - 1;
            if count > 0 {
                let mut k = 1;
                while k * 2 <= count {
                    let mut l = k * 2;
                    if l < count && nodes[heap[l]].count < nodes[heap[l + 1]].count {
                        l += 1;
                    }
                    if nodes[v].count > nodes[heap[l]].count {
                        break;
                    }
                    heap[k] = heap[l];
                    k = l;
                }
                heap[k] = v;
            }
            if (0..3)
                .map(|axis| range(&nodes[top].members, axis) + 1)
                .product::<i64>()
                != 1
            {
                break top;
            }
        };
        let weighted = [77, 150, 29]
            .into_iter()
            .enumerate()
            .map(|(axis, w)| range(&nodes[node].members, axis) * w);
        let axis = weighted
            .enumerate()
            .fold(
                (0, -1),
                |best, (a, f)| if f > best.1 { (a, f) } else { best },
            )
            .0;
        let mut members = std::mem::take(&mut nodes[node].members);
        members.sort_by_key(|&m| std::cmp::Reverse(hist[m].0[axis]));
        let mut sum = 0;
        let median = members.iter().map(|&m| hist[m]).find(|&(_, n)| {
            sum += n;
            sum * 2 > nodes[node].count
        });
        let median = median.unwrap().0[axis];
        let low = hist[*members.last().unwrap()].0[axis];
        let cut = if members.iter().any(|&m| hist[m].0[axis] < median) {
            median
        } else {
            low + 1
        };
        let (left, right): (Vec<usize>, Vec<usize>) =
            members.into_iter().partition(|&m| hist[m].0[axis] >= cut);
        for side in [left, right] {
            let count = side.iter().map(|&m| hist[m].1).sum();
            nodes.push(Node {
                members: side,
                count,
                children: None,
            });
            let id = nodes.len() - 1;
            heap.push(id);
            let mut k = heap.len() - 1;
            while k != 1 && nodes[id].count > nodes[heap[k / 2]].count {
                heap[k] = heap[k / 2];
                k >>= 1;
            }
            heap[k] = id;
        }
        nodes[node].children = Some((nodes.len() - 2, nodes.len() - 1));
    }

    let mut boxes = HashMap::new();
    let mut stack = vec![0];
    let mut leaves = 0;
    while let Some(n) = stack.pop() {
        match nodes[n].children {
            Some((l, r)) => stack.extend([r, l]),
            None => {
                for &m in &nodes[n].members {
                    boxes.insert(hist[m].0, leaves);
                }
                leaves += 1;
            }
        }
    }
    let mut sums = vec![[0u64; 4]; leaves];
    for (&p, &n) in &counts {
        let s = &mut sums[boxes[&shift(p, scale)]];
        for c in 0..3 {
            s[c] += p[c] as u64 * n;
        }
        s[3] += n;
    }
    sums.iter()
        .map(|s| [0, 1, 2].map(|c| (0.5 + s[c] as f64 / s[3] as f64) as u8))
        .collect()
}

// Pillow maps each pixel to the palette entry nearest to it with its two low bits cleared, the first
// such entry on a tie.
struct Nearest {
    palette: Vec<[u8; 3]>,
    cache: Vec<u16>,
}

impl Nearest {
    fn index(&mut self, [r, g, b]: [u8; 3]) -> u8 {
        let slot = (r >> 2) as usize + (g >> 2) as usize * 64 + (b >> 2) as usize * 4096;
        if self.cache[slot] == 0x100 {
            let q = [r & !3, g & !3, b & !3].map(|c| c as i32);
            let dist = |p: &[u8; 3]| (0..3).map(|c| (q[c] - p[c] as i32).pow(2)).sum::<i32>();
            let best = (0..self.palette.len())
                .min_by_key(|&i| (dist(&self.palette[i]), i))
                .unwrap();
            self.cache[slot] = best as u16;
        }
        self.cache[slot] as u8
    }
}

fn rgb(renderer: &Renderer, svg: &str) -> Vec<[u8; 3]> {
    renderer
        .render(svg, 1.0)
        .pixels()
        .iter()
        .map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue()]
        })
        .collect()
}

// Each frame after the first stores only the rectangle that changed, with the pixels in it that did
// not change made transparent, as gifsicle -O3 does.
fn delta(prev: &[u8], cur: &[u8], ms: u32) -> gif::Frame<'static> {
    let (w, h) = (W as usize, H as usize);
    let changed = |x: usize, y: usize| prev[y * w + x] != cur[y * w + x];
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| changed(x, y))).collect();
    let cols: Vec<usize> = (0..w)
        .filter(|&x| rows.iter().any(|&y| changed(x, y)))
        .collect();
    let (top, bottom, left, right) = (
        rows[0],
        *rows.last().unwrap(),
        cols[0],
        *cols.last().unwrap(),
    );
    let mut used = [false; 256];
    for y in top..=bottom {
        for x in left..=right {
            if changed(x, y) {
                used[cur[y * w + x] as usize] = true;
            }
        }
    }
    let transparent = used.iter().position(|&u| !u).map(|i| i as u8);
    let mut buffer = Vec::with_capacity((bottom - top + 1) * (right - left + 1));
    for y in top..=bottom {
        for x in left..=right {
            buffer.push(match transparent {
                Some(t) if !changed(x, y) => t,
                _ => cur[y * w + x],
            });
        }
    }
    gif::Frame {
        left: left as u16,
        top: top as u16,
        width: (right - left + 1) as u16,
        height: (bottom - top + 1) as u16,
        buffer: Cow::Owned(buffer),
        transparent,
        delay: (ms / 10) as u16,
        dispose: gif::DisposalMethod::Keep,
        ..gif::Frame::default()
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let out = env::args()
        .nth(1)
        .ok_or("usage: make-trigger-effects <folder>")?;
    let renderer = Renderer::default();
    let frames = timeline();
    let step = frames.len() / 6;
    let sample: Vec<[u8; 3]> = (0..6)
        .flat_map(|k| rgb(&renderer, &frames[k * step].0))
        .collect();
    let palette = median_cut(&sample, 256);
    let mut nearest = Nearest {
        palette,
        cache: vec![0x100; 64 * 64 * 64],
    };

    let file = BufWriter::new(File::create(Path::new(&out).join("trigger-effects.gif"))?);
    let mut encoder = gif::Encoder::new(
        file,
        W as u16,
        H as u16,
        nearest.palette.concat().as_slice(),
    )?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    // Like Pillow, a frame equal to the one before it only lengthens that one.
    let mut shown: Option<(Vec<u8>, gif::Frame)> = None;
    for (svg, ms) in &frames {
        let indices: Vec<u8> = rgb(&renderer, svg)
            .into_iter()
            .map(|p| nearest.index(p))
            .collect();
        let next = match &mut shown {
            Some((prev, pending)) if *prev == indices => {
                pending.delay += (ms / 10) as u16;
                continue;
            }
            Some((prev, pending)) => {
                encoder.write_frame(pending)?;
                delta(prev, &indices, *ms)
            }
            None => gif::Frame {
                width: W as u16,
                height: H as u16,
                buffer: Cow::Owned(indices.clone()),
                delay: (ms / 10) as u16,
                dispose: gif::DisposalMethod::Keep,
                ..gif::Frame::default()
            },
        };
        shown = Some((indices, next));
    }
    encoder.write_frame(&shown.unwrap().1)?;
    Ok(())
}
