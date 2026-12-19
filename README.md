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
  Jedi Academy. Play stays disabled until kjk finds all three games.
- Under the Setup list, the Play page shows the release notes of the
  selected version.
- "Choose folder" lets you pick a game's folder. kjk checks the folder
  first. The launcher saves it in kjk's settings only when kjk finds the game
  there.
- Each version of kjk is installed in its own folder, so you can go back to
  an older one on the Versions page of Settings. The launcher never deletes
  a version by itself. "Delete older versions" on that page deletes every
  installed version except the selected one.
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

The Mods tab and the Mods lines on Play talk to kjk's mod service,
`kjk mod serve`, of the version selected for Play. The launcher starts the
service when it opens and when you select another version, and stops the old
one. The service tells the launcher about every change to the mods, also the
changes an AI or the command line makes, so the window shows them at once.

- Play has a line for each installed game with its active profile and its
  health, such as "Ready · 2 warnings". When a game has two profiles or more,
  a click on the profile's name picks another profile. A pill beside Play
  counts the problems and warnings, and a click on it opens Mods.
- When someone else changed the mods while the launcher was closed, Play
  says who and how many changes, such as "Claude Code made 3 changes while
  the launcher was closed." The launcher remembers the newest change it
  showed for each profile in `launcher.json`.
- When the service stops, the launcher starts it again, up to 3 times within
  a minute. After that, Mods offers "Restart mod service" and "Copy report".
- No release of kjk has the mod service yet. With such a version, Mods says
  that the mod manager needs a newer kjk.

The AI page of Settings sets what AIs may do with the mods (Allow, Ask first
or Off) and has Pause AI. It also shows how to connect an AI tool. Every
setup uses the kjk command in the kjk folder, `bin/kjk` (`bin\kjk.exe` on
Windows). The launcher points that command at the version selected for Play,
and points it again when you select another version. On macOS and Linux the
command is a small shell script. On Windows it is a copy of
`kjk-launcher-cli.exe` that reads the selected version from `bin\kjk.target`.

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

## Steam Deck

The launcher can be used with the Steam Deck's controls alone. Add the
launcher to Steam as a non-Steam game. Open its controller settings in Steam
and pick a layout for keyboard and mouse, then set the buttons like this:

- The D-pad sends the arrow keys.
- The A button sends Enter.
- The B button sends Escape.
- The right trackpad moves the mouse.

When the launcher opens, Play has the focus, so pressing A starts the game.
When no version is installed yet, the install button has the focus instead.
The arrow keys move the focus between the buttons, and Tab and Shift+Tab do
the same in a fixed order. A white outline shows which button has the focus.
Enter or Space presses it. Escape closes the version menu or the open dialog.

Gaming Mode has no folder dialog. When the launcher cannot open one, it asks
you to type or paste the folder's full path instead. On Linux, a "Type a
path" button sits next to each button that chooses a folder, because the
launcher cannot always tell a missing folder dialog from a closed one.

## Where things are

Everything is in one folder, the kjk folder. It is `%APPDATA%\kjk` on
Windows, `~/Library/Application Support/kjk` on macOS and
`~/.config/kjk` on Linux.

| What | Where in the kjk folder |
|---|---|
| kjk's saves, settings and logs | `saves\`, `settings.json` and kjk's own files. `KJK_SAVES` and `KJK_SETTINGS` are honoured, as kjk honours them. |
| Backups | `backups\` |
| Installed versions | `versions\`, one folder per version, such as `versions\0.19.0\`. Settings has a button to choose another install folder. |
| The launcher's settings, release lists and downloads | `launcher\` |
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
installed versions and whether an update is offered. `kjk-launcher -- <args>`
passes `<args>` to kjk when you press Play.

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
| `KJK_LAUNCHER_TAB=mods` | The window opens on that tab (play, mods or settings). `versions` opens the Versions page of Settings. |
| `KJK_LAUNCHER_PAGE=ai` | Settings opens on that page (general, games, mods, saves, versions or ai). |
| `KJK_LAUNCHER_WAIT=20` | With `KJK_LAUNCHER_SHOT`, the picture is taken no sooner than 20 seconds after the window opened, so a change made meanwhile shows in it. |
| `KJK_LAUNCHER_MENU=1` | The version menu is open. `move:<folder>` opens the dialog that asks to move the kjk folder there instead. `type:<text>` opens the dialog for a typed folder path with that text in it. |
| `KJK_LAUNCHER_KEYS="tab tab enter"` | With `KJK_LAUNCHER_SHOT`, the launcher presses these keys one after another and saves a numbered picture after each. It knows tab, shift+tab, up, down, left, right, enter, space and escape. |
| `KJK_LAUNCHER_TYPE_PATHS=1` | Every button that chooses a folder opens the launcher's dialog for a typed path instead of the system's folder dialog. |
| `KJK_LAUNCHER_SCROLL=400` | The Mods tab or the open page of Settings is scrolled down that many points. |
| `KJK_LAUNCHER_FRAME=windows` | The window has the Windows frame on any system. |
| `KJK_LAUNCHER_SELF_PRERELEASE=1` | The launcher offers its own pre-releases as updates. |

`tests/stub_kjk.sh` stands in for kjk's `installs` command in the tests. It
refuses `mod serve` as every released kjk does. `tests/stub_serve.sh` stands in
for `kjk mod serve` in the tests of the service client.

Set `KJK_LAUNCHER_GITHUB_TOKEN` if you reach GitHub's limit for anonymous
checks (60 an hour). An unchanged list does not count against the limit,
because the launcher keeps the list's ETag.

## Fonts

The window uses Jost, Geist and Geist Mono. The font files are built into
the program. Their licence texts, `OFL-Jost.txt` and `OFL-Geist.txt`, are in
`assets/fonts` and in each package.
