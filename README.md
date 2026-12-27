# kjk launcher

The kjk launcher is an optional program that installs and starts
[kjk](https://github.com/kjk-engine/kjk). It checks GitHub for a new version
of kjk each time it opens. It never installs or updates anything until you
click a button.

[dansan96](https://github.com/dansan96) started the launcher and wrote version
0.1.0. The kjk project rebuilt it as version 0.2.0 and maintains it from there.
It is released under the MIT licence (see `LICENSE`).

Version 0.1.0 cannot update itself. Replace it with 0.2.0 by hand once.

## What the launcher does

- The Play page shows the selected version of kjk and a Play button. A click
  on the version opens a menu of releases and pre-releases. A click on a
  version that is not installed downloads it and selects it.
- When a new version of kjk is out, the Play page says so. You can read the
  release notes, skip the version, or update.
- The "Setup" list shows whether kjk finds KOTOR, KOTOR II and
  Jedi Academy. Play stays disabled until kjk finds KOTOR and KOTOR II.
  From kjk 0.26 on, Jedi Academy is optional. Without it, the game uses
  Classic combat. Versions of kjk before 0.26 also need Jedi Academy
  before Play is enabled.
- When kjk 0.26 or later does not find Jedi Academy, the Play page shows a
  notice with "Choose folder" and "Dismiss". A player who dismisses it can
  still choose the folder under "Show details" in the Setup list.
- Under the Setup list, the Play page shows the release notes of the
  selected version.
- "Choose folder" lets you pick a game's folder. kjk checks the folder
  first. The launcher saves it in kjk's settings only when kjk finds the game
  there.
- Each version of kjk is installed in its own folder, so you can go back to
  an older one on the Versions page of Settings. The launcher never deletes
  a version by itself. "Delete older versions" on that page deletes every
  installed version except the selected one.
- A version stays while kjk, its save editor or its kjk Studio is open. The
  launcher asks you to close the program first.
- When an install stops, for example because the computer goes off, the files
  that were there before stay. The launcher puts them back the next time it
  starts. Two launchers never change the same version at the same time.
- Before a version starts for the first time, the launcher makes a backup of
  kjk's saves and settings. A newer version can change a save so that an
  older version cannot read it. The Saves page of Settings lists the backups
  and restores one. The save editor opens from that page too.
- Settings has six pages: General, Games, Mods, Saves, Versions and AI. It
  opens on the page you used last.
- With "Keep launcher open after Play" on the General page, the window stays
  open while kjk runs. Play then reads "Running" until kjk exits.
- Each download is checked against the release's `SHA256SUMS` before it is
  unpacked.
- When a new version of the launcher is out, the bottom of the window says
  so. "Update launcher" downloads it, puts it in place of the old one, and
  starts it.
- The launcher works offline. It then says that it could not check GitHub
  for updates, and Play still works.

## Mods

The Mods page and the Mods lines on Play talk to kjk's mod service,
`kjk mod serve`, of the version selected for Play. The launcher starts the
service when it opens and when you select another version, and stops the old
one. The service tells the launcher about every change to the mods, also the
changes an AI or the command line makes, so the window shows them at once.

- Play has a line for each installed game with its active profile and its
  health, such as "Ready · 2 warnings". When a game has two profiles or more,
  a click on the profile's name picks another profile. A pill beside Play
  counts the problems and warnings, and a click on it opens Mods.
- When two mods set the same fields to different values, Mods shows a warning
  with the button `Choose the value of each field`. A sheet then lists the fields
  with the value of each mod, and the value that the game uses now is selected.
  A click on the name of a mod selects its value for every field in the list.
  `Make patch` makes a small mod with the values that you chose, and you can undo
  it. When one of the two mods changes later, Mods offers to make the patch
  again with the same choices or to remove it.
- When someone else changed the mods while the launcher was closed, Play
  says who and how many changes, such as "Claude Code made 3 changes while
  the launcher was closed." The launcher remembers the newest change it
  showed for each profile in `launcher.json`.
- kjk Studio can open Mods with a profile that is not the active one. A line
  under the header then names both profiles. Your changes go to the profile that
  you are looking at, and Play still starts the active one. `Set as active`
  switches to the profile that you are looking at, and `Show active profile` goes
  back. A profile that you make then with `New profile…` or `Copy profile…` does
  not become the active one.
- When the service stops, the launcher starts it again, up to 3 times within
  a minute. After that, Mods offers "Restart mod service" and "Copy report".
- kjk 0.26.0 is the first version with the mod service. With an older version,
  Mods says that the mod manager needs a newer kjk.

The AI page of Settings sets what AIs may do with the mods (Allow, Ask first
or Off) and has Pause AI. With Off, and while AI is paused, an AI can only read
and check your mods. It cannot change, make, build, try or pack a mod, or make
pictures of one. An AI with access can also work in kjk Studio, but only while
the switch "AI access" in kjk Studio is on.

The AI page also shows how to connect an AI tool. Every setup uses the kjk
command in the kjk folder, `bin/kjk` (`bin\kjk.exe` on Windows). The launcher
points that command at the version selected for Play,
and points it again when you select another version. On macOS and Linux the
command is a small shell script. On Windows it is a copy of
`kjk-launcher-cli.exe` that reads the selected version from `bin\kjk.target`.

## Create

The Create page shows the mods that you and your AIs made. It uses the same mod
service as the Mods page. When the selected version of kjk is too old for it,
Create says so and shows how to switch to a newer one.

- Each mod has one row with its name, its game, and the profiles that have it.
  The filter at the top shows the mods for one game. A mod for Jedi Academy
  shows under All.
- `Playtest` starts the game with that mod, and the launcher stays open. A window
  asks two things first, and it remembers your answers for each mod.
  - `Start from` has `New game` and `Test area`. `New game` opens the main menu
    of the game. `Test area` is a small area with an enemy, where your character
    has the item or the Force power of the mod. `Test area` is selected first
    for a mod with items or Force powers, and `New game` for every other mod.
  - `Mods` chooses between the mods of your active profile together with this
    mod, and only this mod with the mods that it needs.
  - Playtests have saves of their own, so your real saves stay as they are. When
    a playtest fails, the launcher says why and can open the folder with the
    game's log.
  - A version of kjk without these choices starts the game at once.
- `Open in kjk Studio` on a row opens that mod in kjk Studio. A row has this
  button when kjk Studio can show the mod.
- The button with three dots at the end of a row opens the menu of the mod. A
  right-click on the row opens the same menu.
  - `Open folder` opens the folder of the mod. `Open folder` at the top of the
    list opens the folder of all your mods.
  - `Show in Mods` selects the mod on the Mods page.
  - `Add to` adds the mod to the active profile of its game, and you can undo it.
- The folder of a mod is the mod, and the game loads it from there. To share a
  mod, send its folder to other players as a `.zip` file, or put it on GitHub.
- On the Mods page, the details of one of your own mods have the link `Show in
  Create`, which goes to the row of that mod.
- When kjk cannot read a mod, its row says so. The reason is in the menu and
  in the text that shows when you point at the row.
- The panel at the top is for kjk Studio. `Open kjk Studio` opens it without a
  mod, and `Install kjk Studio` downloads it first.
- The list follows changes by itself. A mod that an AI makes appears within a
  second. You never need to load the list again.
- The links after `Guides` open kjk's modding guide on GitHub, for the version of
  kjk that you selected.
- `AI tools` shows the command that connects Claude Code to kjk, and `Copy` copies
  it. `Other tools` opens the AI page of Settings, which has the setup of the
  other AI tools.

## kjk Studio

kjk Studio is the 3D editor for areas, conversations and quests. It is an
optional download, and the launcher never installs it by itself. Each version of
kjk has its own kjk Studio, because the two must fit together.

- `Open kjk Studio` is on Create and beside `Setup` on Play. `Open in kjk Studio`
  is on the rows of your mods on Create, and in the menu and the details of your
  own mods on Mods. When the selected version has no kjk Studio, the launcher asks
  whether to install it.
- The launcher stays open while kjk Studio runs, and you can play at the same
  time. When you open a second mod, kjk Studio shows it in the window that is
  open.
- When kjk Studio closes with an error in its first 15 seconds, the launcher says
  so. `Open log folder` opens the folder with `studio.log`.
- The Versions page of Settings has a line for kjk Studio for the selected
  version, with its size and `Install` or `Remove`. The page also lists kjk Studio
  for every other installed version.
- The launcher checks the download against the release's `SHA256SUMS` before it
  unpacks it. A download that fails or that you cancel leaves nothing behind.
- When you update kjk, the older version keeps its kjk Studio. The launcher then
  offers kjk Studio for the new version. When you uninstall a version, kjk Studio
  for that version is deleted too.
- Your mods and projects are in kjk's folder. When you remove kjk Studio, they are
  not deleted.
- kjk Studio may not be available for your computer in a release. The page then
  says so, and names a newer version that has it.
- A kjk that you added under `Your builds` uses the kjk Studio in its own folder.
  The launcher does not install one there.
- kjk Studio needs a mouse, a keyboard and a window of its own, so it does not
  open in Steam Deck Game Mode. Open it in Desktop Mode.

`kjk-launcher-cli studio` lists which versions have kjk Studio.
`kjk-launcher-cli studio install` and `studio remove` do the same as the buttons,
for the selected version or for the version that you name.

## New lighting

The new lighting is an optional download for KOTOR and KOTOR II. It is made
for KOTOR with the K1 Community Patch installed, and for KOTOR II with TSLRCM
installed. The General page of Settings has a "New lighting" section with a row
for each of the two games that kjk finds.

1. The launcher first downloads only a small list of the download's areas.
   kjk compares that list with your game files.
2. When no area matches, kjk says why, and the launcher downloads nothing
   more. A kjk older than the one that reads the second list (see below)
   also says why when fewer than 90% of the areas match.
3. Otherwise the launcher downloads the zip, checks it against the
   release's `SHA256SUMS`, and kjk installs it. The launcher then says how
   many areas show the new lighting in full, how many show it in part, and
   how many keep the game's own lighting.
4. To use the new lighting, start kjk again, open Options, and set Lighting
   to Enhanced Lightmaps.

A cancelled or failed download deletes what it downloaded, so nothing is left
half installed. The next try starts the download again from the beginning.
When the launcher was closed during a download, it deletes what was left the
next time it starts. kjk unpacks into a separate folder and puts it in place
only when every area is unpacked, so the lighting you had before stays as it
was until then. "Remove" removes the new lighting of that game.

The launcher writes what the download did into its log,
`launcher\logs\launcher.log` in the kjk folder: where each file came from,
its size and its SHA-256, each command the launcher gave kjk with kjk's whole
answer and its exit code, how many areas match, and how long each step took.
Send that log with a report about the new lighting.

The downloads are on the kjk releases whose tag starts with `lighting-`.
`KJK_LIGHTING_SOURCE=<folder>` takes the same files from a folder instead:
`kjk-lighting-<k1|tsl>-<label>.zip`, the list `kjk-lighting-<k1|tsl>-<label>.txt`
and `SHA256SUMS`.

A release may also hold a second list, `kjk-lighting-<k1|tsl>-<label>.manifest-2.txt`,
for the same zip. With it, kjk checks each area one lightmap at a time, so an
area where only some rooms differ shows the new lighting in the other rooms.
The launcher uses the second list when kjk knows the command
`kjk lighting refresh` and `SHA256SUMS` lists the file. Otherwise it uses the
first list, as before. When the lighting was installed from the first list,
the launcher adds the second list to it once, without downloading the zip
again. If that fails, the lighting installed before keeps working.

`kjk-launcher-cli lighting` shows the state, and
`kjk-launcher-cli lighting download k1` and `lighting remove k1` do the same as
the buttons.

## Steam play time

Steam can count the time you play kjk under KOTOR or KOTOR II. Open the
General page of Settings and copy the line under "Steam play time". In Steam, open that
game's Properties and paste the line into Launch options. The line looks
like this:

```text
"C:\Games\kjk launcher\kjk-launcher.exe" --play %command%
```

When you press Play on that game in Steam, Steam starts the launcher. The
launcher starts kjk at once and opens no window. It waits until kjk exits, so
Steam counts the whole session. The launcher opens its window instead when
no version is installed, when a new version is offered, or when a game
folder is missing.

## ReShade

ReShade works on Windows. Set it up once, and it stays set up when kjk
updates.

1. Run ReShade's setup.
2. When it asks for a game, choose `kjk-launcher.exe`.
3. When it asks for the rendering API, choose Vulkan. kjk draws with
   Vulkan, so the other choices do nothing in kjk.
4. Start kjk with the launcher's Play button.

ReShade's setup puts `ReShade.ini`, your presets and the `reshade-shaders`
folder beside `kjk-launcher.exe`. When that `ReShade.ini` is there, the
launcher tells ReShade to use that folder for kjk, and the launcher and kjk
draw with Vulkan alone. ReShade also draws in the launcher's own window.

ReShade writes two logs in that folder: `ReShade.log` for the launcher, and
one for kjk (`ReShade2.log` with ReShade 5, `ReShade.log1` with ReShade 6).

ReShade 5.8.0 and 6.8.0 work with kjk. If ReShade stops kjk from starting,
send both logs with your report.

## Controllers, Steam Deck and Couch Mode

The launcher has native controller support on Windows, macOS and Linux for
Xbox, PlayStation, Nintendo and Steam Deck controllers. Connect a controller
and press any button or move a stick at any time: button prompts matching
your controller appear at the bottom of the window, and `LB`/`RB` (`L1`/`R1`
on Steam Deck and PlayStation) badges appear around the tabs.

- **D-pad / Left stick:** move between controls.
- **A (Cross / South):** press a button, toggle a setting, or pick a version.
  On the row of a mod on the Create page it opens the menu of that mod.
- **B (Circle / East):** close the open dialog or version menu, collapse
  Setup details, or go back to Play.
- **LB / RB (L1 / R1):** switch between Play, Mods, Create and Settings.
- **Y (Triangle / North):** open or close the version menu on the Play page.
  On the Mods page it turns the selected mods on or off. The mod whose row
  has the focus is selected.
- **X (Square / West):** open Steam's on-screen keyboard while a text field
  is focused.
- **Right stick:** scroll release notes, the Versions list, Settings, or the
  version menu.

### Steam Deck and Steam Big Picture (Couch Mode)

Add `kjk-launcher` to Steam as a non-Steam game and keep Steam's default
**Gamepad** controller layout (do **not** switch it to Keyboard and Mouse,
so `kjk` keeps full native controller support too).

When started from Steam Deck Game Mode or Steam Big Picture, the launcher
automatically opens in **Couch Mode**:

- Fullscreen with automatic 10-foot UI scaling for the Steam Deck's 1280×800
  screen and living-room TVs.
- Stays running quietly in the background while `kjk` plays (releasing the
  gamepad while `kjk` runs), then exits with `kjk` when you finish so Steam
  keeps tracking your session.
- The buttons that choose a game folder, a mod, a profile file or the mod
  library open the launcher's in-window path dialog with Steam's on-screen
  keyboard instead of a desktop file dialog, and desktop-only
  external windows are hidden under gamescope.

You can also force Couch Mode on any computer with `kjk-launcher --couch`
(or `--gamepad`, `--big-picture`, `KJK_LAUNCHER_COUCH=1`, or **Settings →
Controller and Couch Mode → Always on**), or force a regular desktop window
with `kjk-launcher --desktop`.

## Start options

One launcher runs at a time. When you start the launcher again, the window that
is open comes to the front, and the second launcher ends. kjk Studio uses the
option `--mods` to open the launcher.

| Command | What it does |
|---|---|
| `kjk-launcher --mods` | Opens the Mods page. |
| `kjk-launcher --mods --game tsl --profile dark-side` | Opens the Mods page with the profile `dark-side` of KOTOR II. The game is `k1` or `tsl`. You can leave out `--game` or `--profile`. The profile does not become the active one. |
| `kjk-launcher --couch`, `kjk-launcher --desktop` | Starts in Couch Mode or in a regular window (see above). |
| `kjk-launcher --play` | Starts kjk at once, for Steam's launch options (see Steam play time). |
| `kjk-launcher -- <args>` | Passes `<args>` to kjk when you press Play. |

- When the profile does not exist, Mods shows the active one.
- A second window opens when the first launcher does not show the request in its
  window within 5 seconds, or when another user of the computer runs it.
- A launcher that Steam starts always opens its own window, because Steam counts
  the time of that launcher.

## Where things are

Everything is in one folder, the kjk folder. It is `%APPDATA%\kjk` on
Windows, `~/Library/Application Support/kjk` on macOS and
`~/.config/kjk` on Linux.

| What | Where in the kjk folder |
|---|---|
| kjk's saves, settings and logs | `saves\`, `settings.json` and kjk's own files. `KJK_SAVES` and `KJK_SETTINGS` are honoured, as kjk honours them. |
| Backups | `backups\` |
| Installed versions | `versions\`, one folder per version, such as `versions\0.19.0\`. Settings has a button to choose another install folder. |
| kjk Studio | `studio\` in the folder of its version, such as `versions\0.27.0\studio\` |
| Your mods and projects | `studio\projects\` |
| The launcher's settings, release lists and downloads | `launcher\` |
| Where the launcher and the selected kjk Studio are, for kjk and kjk Studio | `launcher.json`. The launcher writes it when one of the two paths changed. |
| How a second start reaches the launcher that runs | `launcher\running.json`. It is there only while the launcher runs. |
| The launcher's log | `launcher\logs\launcher.log`, and the one before it in `launcher.old.log` |
| The kjk command for AI tools | `bin\kjk.exe` on Windows, with `bin\kjk.target` beside it, and `bin/kjk` elsewhere |

Settings has a "Move" button that moves the whole kjk folder to another
place, and the launcher then writes the new place into `moved-to.txt` in the
default folder. "Use the default folder" moves everything back.

The launcher 0.1.0 kept its files in `%LOCALAPPDATA%\kjk-launcher`. The
first time a newer launcher starts, it moves them into the kjk folder. When
`KJK_LAUNCHER_HOME` is set, the launcher keeps its files in that folder as
0.1.0 did. `KJK_HOME` sets the kjk folder for both kjk and the launcher.

A kjk package that you unzipped by hand into the install folder (as
`0.18.4\` or `kjk-v0.18.4-windows-x86_64\`) is listed too. The launcher never
removes such a folder by itself.

## Build

```bash
cargo build --release
```

The build makes `kjk-launcher` (the window) and `kjk-launcher-cli` (the same
actions for scripts and tests). `kjk-launcher-cli status` shows the
installed versions and whether an update is offered.

## Testing without touching your own install

Point these variables at scratch folders before a test run:

| Variable | What it changes |
|---|---|
| `KJK_LAUNCHER_HOME` | The launcher's versions, backups and `launcher.json`. |
| `KJK_HOME` | The kjk folder. The "Move" button is off while it is set. |
| `KJK_SETTINGS` | kjk's settings file. |
| `KJK_SAVES` | kjk's saves folder. |
| `KJK_LIGHTING_SOURCE=<folder>` | The new lighting comes from this folder instead of the `lighting-` releases. |
| `KJK_LAUNCHER_OFFLINE=1` | The launcher acts as if GitHub could not be reached. |
| `KJK_LAUNCHER_SHOT=<file.png>` | The launcher saves a picture of its window and closes. |
| `KJK_LAUNCHER_TAB=mods` | The window opens on that page (play, mods, create or settings). `versions` opens the Versions page of Settings. |
| `KJK_LAUNCHER_PAGE=ai` | Settings opens on that page (general, games, mods, saves, versions or ai). |
| `KJK_LAUNCHER_WAIT=20` | With `KJK_LAUNCHER_SHOT`, the picture is taken no sooner than 20 seconds after the window opened, so a change made meanwhile shows in it. |
| `KJK_LAUNCHER_MENU=1` | The version menu is open. `move:<folder>` opens the dialog that asks to move the kjk folder there instead. `type:<text>` opens the dialog for a typed folder path with that text in it. |
| `KJK_LAUNCHER_KEYS="tab tab enter"` | With `KJK_LAUNCHER_SHOT`, the launcher presses these keys one after another and saves a numbered picture after each. It knows tab, shift+tab, up, down, left, right, enter, space and escape. |
| `KJK_LAUNCHER_PAD="rb down a b"` | Emulates native controller input through `PadState` (`a`, `b`, `x`, `y`, `lb`/`l1`, `rb`/`r1`, `up`/`down`/`left`/`right`, `ls_*`, `rs_down[:N]`, `rs_up[:N]`, `hold:<btn>:<frames>`, `wait:<frames>`). With `KJK_LAUNCHER_SHOT`, saves a numbered picture after each step. |
| `KJK_LAUNCHER_PAD_KIND=deck` | Chooses the emulated controller's glyph family (`xbox`, `playstation`, `nintendo`, `deck`). |
| `KJK_LAUNCHER_COUCH=1` | Forces Couch Mode on (`1`) or off (`0`) for the run. |
| `KJK_LAUNCHER_TYPE_PATHS=1` | Every button that chooses a folder opens the launcher's dialog for a typed path instead of the system's folder dialog. |
| `KJK_LAUNCHER_SCROLL=400` | The Mods page or the open page of Settings is scrolled down that many points. |
| `KJK_LAUNCHER_FRAME=windows` | The window has the Windows frame on any system. |
| `KJK_LAUNCHER_SELF_PRERELEASE=1` | The launcher offers its own pre-releases as updates. |

`tests/stub_kjk.sh` stands in for kjk's `installs` command in the tests. It
refuses `mod serve` as kjk before 0.26.0 does. `tests/stub_serve.sh` stands in
for `kjk mod serve` in the tests of the service client.

Set `KJK_LAUNCHER_GITHUB_TOKEN` if you reach GitHub's limit for anonymous
checks (60 an hour). An unchanged list does not count against the limit,
because the launcher keeps the list's ETag.

## Fonts

The window uses Jost, Geist and Geist Mono. The font files are built into
the program. Their licence texts, `OFL-Jost.txt` and `OFL-Geist.txt`, are in
`assets/fonts` and in each package.
