// SPDX-License-Identifier: AGPL-3.0-or-later
// Rewrites loadingscreens_pc.dat and loadingscreens_ingame_pc.dat into the PS3's order: cargo run
// --release --manifest-path src/loading-screens/Cargo.toml --bin console-dat -- <boot.dat>
// <new boot.dat> <ingame.dat> <new ingame.dat>, each original list and then its new file.
use std::{env, fs, process::ExitCode};

fn entry(n: usize, label: usize, tex: &str, flag: &str) -> String {
    format!(
        "#
# {n} - Main Screen{label}
#

[BEGIN]

Flag : {flag}

Objects : 1

Duration : 8000

Fade : IN_OUT

Texture 1 : {tex} BEFORE

StartTime 1 : 0

EndTime 1 : 8000

MoveTime 1 : 20

ScaleTime 1 : 20

StartPos 1 : 0.5 0.5

MoveAmount 1 : 0.000 0.000

StartSize 1 : 1.0 1.0

ScaleAmount 1 : 0.0001 0.0001

[END]


"
    )
}

fn number<'a>(line: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let rest = line.strip_prefix(prefix)?;
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    (digits > 0).then(|| rest.split_at(digits))
}

fn heading<'a>(line: &'a str, title: &str) -> Option<&'a str> {
    number(line, "# ")
        .filter(|(_, rest)| rest.starts_with(title))
        .map(|(n, _)| n)
}

fn main_texture(line: &str) -> bool {
    number(line, "Texture 1 : ").is_some_and(|(_, rest)| {
        rest.strip_prefix('_')
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    })
}

fn rewrite(
    src: &str,
    dst: &str,
    textures: &[&str],
    flags: [(usize, &str); 2],
) -> Result<(), String> {
    let text = fs::read_to_string(src)
        .map_err(|e| format!("{src}: {e}"))?
        .replace("\r\n", "\n");
    let mut out: Vec<String> = Vec::new();
    let (mut block, mut in_block, mut first_no) = (Vec::new(), false, false);
    let mut out_num = 1;
    for line in text.split('\n') {
        if line.starts_with('[') && matches!(line.trim(), "[16:9]" | "[4:3]") {
            first_no = false;
        }
        if line.trim() == "[BEGIN]" {
            (in_block, block) = (true, vec![line]);
            continue;
        }
        if in_block {
            block.push(line);
            if line.trim() == "[END]" {
                in_block = false;
                if block
                    .iter()
                    .any(|l| matches!(l.trim(), "Flag : LEGAL" | "Flag : LEGAL2"))
                {
                    while out
                        .last()
                        .is_some_and(|l| heading(l, " - Legal Screen").is_none())
                    {
                        out.pop();
                    }
                    out.truncate(out.len().saturating_sub(2));
                    continue;
                }
                if !block.iter().any(|l| main_texture(l)) {
                    out.extend(block.iter().map(|l| l.to_string()));
                } else if !first_no {
                    first_no = true;
                    for (i, t) in textures.iter().enumerate() {
                        let flag = flags
                            .iter()
                            .find(|(at, _)| *at == i)
                            .map_or("NONE", |f| f.1);
                        out.push(entry(out_num + i, i + 1, t, flag));
                    }
                }
            }
            continue;
        }
        if let Some(n) = heading(line, " - Main Screen") {
            if !first_no {
                out_num = n.parse().map_err(|e| format!("{src}: {e}"))?;
            }
            if out.last().is_some_and(|l| l == "#") {
                out.pop();
            }
            continue;
        }
        if first_no && line == "#" && out.last().is_some_and(|l| l.ends_with("\n\n")) {
            continue;
        }
        out.push(line.to_string());
    }
    let text = out
        .join("\r\n")
        .replace('\n', "\r\n")
        .replace("\r\r\n", "\r\n");
    fs::write(dst, text).map_err(|e| format!("{dst}: {e}"))
}

// The paintings in the order the PS3 and Xbox 360 show them while the game starts, as captures of
// both show it: warehouse, woman with the lollipop, dominoes, woman at the car, police with the
// shotgun, car with the police car behind it. The PS3 texture file holds the first, third and
// fourth in slots 6_1, 4_1 and 5_1; add-paintings puts the other three into 3_1, 7_1 and 9_1, which
// otherwise repeat 1_1, 6_1 and 8_1. In-game loads start at the second, since the boot shows the
// first, and end the in-game loop on the last screen as the PC list does. The boot list loses the
// PC's two legal text screens, which the PS3 capture does not show, and keeps the Rockstar Games,
// Rockstar North and GTA IV logos before the paintings, which FusionFix shows with SkipIntro = 0.
const SIX: [&str; 6] = ["6_1", "3_1", "4_1", "5_1", "7_1", "9_1"];

fn run(args: &[String]) -> Result<(), String> {
    let [_, boot, new_boot, ingame, new_ingame, ..] = args else {
        return Err(
            "usage: console-dat <boot.dat> <new boot.dat> <ingame.dat> <new ingame.dat>".into(),
        );
    };
    let ingame_order = [&SIX[1..], &SIX[..1]].concat();
    rewrite(
        boot,
        new_boot,
        &SIX,
        [(0, "INITIAL_MAIN"), (2, "LAST_INGAME")],
    )?;
    rewrite(
        ingame,
        new_ingame,
        &ingame_order,
        [(0, "INITIAL_MAIN"), (5, "LAST_INGAME")],
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
