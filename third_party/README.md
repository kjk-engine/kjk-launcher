# Crates of others

`kjk-launcher` builds the crates in this folder instead of the ones on
crates.io, via `[patch.crates-io]` in `Cargo.toml`. They are the same patched
copies carried by [kjk](https://github.com/kjk-engine/kjk) (`Apache-2.0/MIT`):

## gilrs 0.11.2 & gilrs-core 0.6.8

1. Honours `SDL_GAMECONTROLLER_IGNORE_DEVICES`,
   `SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT` and
   `SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD` (keeping Steam Virtual
   Gamepad active in Steam Deck Game Mode while ignoring hidden raw physical
   pads to prevent duplicate inputs).
2. Strips SDL 2.26+ CRC16 bytes on hardware GUIDs, supports inverted (`~`) and
   half-axis (`+aN`/`-aN`) SDL mappings, and carries an updated
   `gamecontrollerdb.txt`.
3. Fixes Windows 11 WGI `RawGameController::NonRoamableId()` failures
   (upstream gilrs issue #208), removes `.unwrap()` panics on WGI readings,
   fixes unfocused zero-reading stick slams, and fixes the hot-plug race in
   `handle_event`.
4. Fixes macOS D-pad HID usages for controllers with more than 15 buttons and
   skips redundant zero-magnitude force-feedback writes.

The copies can be removed once upstream `gilrs` and `gilrs-core` release these
fixes on crates.io.
