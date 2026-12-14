# Installing gta-iv-ps3-purist

What the mod puts where, what it changes in the game folder and on the
desktop, and how each part comes out again. A coding agent such as Claude
Code can install or remove it from this page, in a clone of this repository.
GTA IV has to be closed first.

## The game folder

The game folder is the `GTAIV` folder that holds `GTAIV.exe`, under
`steamapps/common/Grand Theft Auto IV/` of a Steam library. The libraries are
the `"path"` entries of `~/.local/share/Steam/steamapps/libraryfolders.vdf`.
Its `plugins` folder comes with an ASI loader, such as the one
[Gillian's GTA IV Modding Guide](https://gillian-guide.github.io/) installs;
without it, the game loads none of the plugins below.

## What goes where

| What | Where | From |
| --- | --- | --- |
| The three plugins | `plugins/console-loading.asi`, `ps3-rumble.asi` and `ps5-triggers.asi` | `src/build.sh` builds them into `src/build/` with clang, lld and llvm |
| The trigger service | `~/.local/bin/gta-iv-triggers`, mode 755 | `cargo build --release --manifest-path src/linux/triggers/Cargo.toml` builds it into `src/linux/triggers/target/release/` |
| Its systemd units | `~/.config/systemd/user/gta-iv-triggers.socket` and `.service`, with the socket enabled and started | `src/linux/` |
| The window rule, on KDE Plasma | the group `gta-iv-ps3-purist` of `~/.config/kwinrulesrc` | the keys below |
| For Xbox pads: xone with the `trigger_rumble` file and its udev rule | the kernel's modules, the rule in `/usr/lib/udev/rules.d` or `/etc/udev/rules.d` | [TaitoUnited/xone](https://github.com/TaitoUnited/xone): its `src/arch` package on Arch Linux, or `src/xone/install.sh` |

A plugin is replaced by copying the new file next to the old one under another
name and moving it over the old file, so a file the game holds is never
written in place. The trigger service goes in the same way, with `install`,
which replaces the file where `cp` would stop at "Text file busy" while the
service runs:

```bash
install -Dm755 src/linux/triggers/target/release/gta-iv-triggers \
  ~/.local/bin/gta-iv-triggers
```

The window rule has these keys, and KWin reads it after
`qdbus6 org.kde.KWin /KWin reconfigure`:

| Key | Value |
| --- | --- |
| `Description` | `Gamescope on the primary screen (gta-iv-ps3-purist)` |
| `wmclass` | `gamescope` |
| `wmclassmatch` | `1` |
| `position` | the primary screen's `x,y` |
| `positionrule` | `3` |
| `screen` | `0` |
| `screenrule` | `2` |

The primary screen is the enabled output with the lowest `priority` in
`kscreen-doctor -j`, so the rule needs writing again after a change of
screens. KWin opens a new window on the screen that has focus and reads a
screen rule only when a window moves, so the position rule is what puts
gamescope on the primary screen; the screen rule keeps it there.

TaitoUnited/xone gives each Xbox pad a `trigger_rumble` file, which only root
can write, and its udev rule lets the trigger service, which runs as the user,
write it. xone takes Xbox One and Series pads over from the kernel's xpad
driver, and its install turns xpad off, which leaves Xbox 360 pads without a
driver, as [xone's README](https://github.com/dlundqvist/xone) says.

## What changes in the game folder

Each file below gets a `.orig` copy beside it before it first changes, and an
existing `.orig` copy is the game's original, so it is kept.

- **Loading screens.** The PS3 paintings come from
  [Loading screens from PS3 version of the game](https://libertycity.net/files/gta-4/128603-loading-screens-from-ps3-version-of-the-game.html),
  whose archive downloads only through that page, by hand. Its
  `loadingscreens.wtd` lacks three of the six paintings the consoles show
  while the game starts: the woman with the lollipop, the police with the
  shotgun and the car with the police car behind it. They come from the
  3840x2160 preview images of
  [HD Xbox 360 Loading Screens](https://www.nexusmods.com/gta4/mods/329) by
  ValentynL, and `add-paintings` in `src/loading-screens/` writes them into
  slots `3_1`, `7_1` and `9_1` of a copy of that file. The previews are WebP
  files despite their `.jpeg` names, and it reads them either way:

  ```bash
  cargo run --release --manifest-path src/loading-screens/Cargo.toml \
    --bin add-paintings -- loadingscreens.wtd loadingscreens-console.wtd \
    3_1=lollipop.jpeg 7_1=police.jpeg 9_1=car.jpeg
  ```

  | Slot | Painting | Preview image |
  | --- | --- | --- |
  | `3_1` | woman with the lollipop | [https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873241-766608311.jpeg](https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873241-766608311.jpeg) |
  | `7_1` | police with the shotgun | [https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873236-528948681.jpeg](https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873236-528948681.jpeg) |
  | `9_1` | car with the police car | [https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873246-2007335947.jpeg](https://staticdelivery.nexusmods.com/mods/253/images/329/329-1692873246-2007335947.jpeg) |

  The result replaces both `pc/textures/loadingscreens.wtd` and
  `pc/textures/loadingscreens_ingame.wtd`, and
  `console-dat` in `src/loading-screens/` writes
  `common/data/loadingscreens_pc.dat` and
  `common/data/loadingscreens_ingame_pc.dat` from their `.orig` copies, one
  painting per screen in the order the PS3 shows them, with the Rockstar
  Games, Rockstar North and GTA IV logos before them at the start and without
  the PC's two legal text screens. Its arguments are the original and the new
  file of each list, in that order:

  ```bash
  cargo run --release --manifest-path src/loading-screens/Cargo.toml \
    --bin console-dat -- loadingscreens_pc.dat.orig loadingscreens_pc.dat \
    loadingscreens_ingame_pc.dat.orig loadingscreens_ingame_pc.dat
  ```
- **FusionFix.** `SkipIntro = 0` in `plugins/GTAIV.EFLC.FusionFix.cfg` lets
  the game show those logos, about 11 seconds, which FusionFix otherwise
  skips. The Steam overlay's notification and the Rockstar Games overlay's
  sign-in notification come and go during them, before the first painting.
- **Proper Cover and Drive-by.** Where `plugins/ProperCoverandDrive-By.ini`
  exists, `Enable=0` in its `[DriveBy]` section turns off its GTA V style
  drive-bys, so L1 fires at once as on the PS3.
- **Console Select Menu.** Where `plugins/ConsoleSelectMenuIV.asi` exists, it
  and `ConsoleSelectMenuIV.ini` are renamed to end in `.off`, since its plugin
  can keep the game from quitting.

## In Steam and in the game

Two settings are made by hand:

- GTA IV's launch options, in its Properties in Steam, with the screen's size
  after `-W` and `-H`:

  ```text
  WINEDLLOVERRIDES="dinput8=n,b" gamescope -w 1152 -h 640 -W 2560 -H 1440 -f -- %command% -norestrictions -nomemrestrict
  ```

  The game then renders at 1152x640, the PS3 version's resolution, and
  gamescope scales it to the screen.
- Video Mode 1152x640, in the game's graphics settings.

## Removing it

- Delete the three plugins and their `.log` files from `plugins`.
- Stop and disable `gta-iv-triggers.socket`, stop `gta-iv-triggers.service`,
  delete the program and both units, and reload systemd's user units.
- Move each `.orig` copy back over its file, and rename the Console Select
  Menu files back from `.off`.
- Delete every key of the window rule's group with `kwriteconfig6 --delete`,
  then reconfigure KWin. KWin 6.8 reads every group of `kwinrulesrc` as a
  rule, so a rule goes only when its keys do.
- Clear GTA IV's launch options in Steam.
- TaitoUnited/xone can stay, since Xbox pads work under it without the mod.
  Removing its package, or running its `uninstall.sh`, takes it out.

## Checking it

Each plugin writes a `.log` file beside itself in `plugins`.
`gta-iv-triggers test 01 28 80` sets one effect on both DualSense triggers,
prints what the controller reports and turns it off again.
`gta-iv-triggers xbox 25 80` buzzes RT three times at 25 of 100 for 80 ms on
every Xbox pad whose `trigger_rumble` file it can write, and says so when it
finds none.
