# CityTweaker

Inspector for Midnight Club 3 (PS2) cities. Run with `cargo run --release`.
Targets Bevy 0.18 + bevy_egui 0.39. **Not compiled yet**: expect a few errors on the first build.

Game folder: any folder that contains, extracted, `<city>_<time>_<weather>.pck` + `.ppf`
and, for props, `<city>_<time>_<weather>_props.pck` and `..._garage_props.pck` (props may be in a neighbouring folder such as `prop/`).
The garage can be hidden in View > Garage props.

Controls: WASD move, Q/E down/up, Shift faster, wheel changes speed, right mouse rotates,
Alt + right mouse pans, left click opens the piece menu.
The cursor is locked and hidden while the right button is held.
On some Linux desktops Alt+drag belongs to the window manager.

Editing: Left click a piece. "Browse textures", then right click a texture to export or
replace it. "View model..." exports the model or replaces it with a .gltf/.glb.
Replacements live in memory only: reloading the city restores the originals.

PCSX2: right click a texture > "Export PCSX2 replacement" (or PCSX2 > Export all replaced
textures). Files go to the folder set in Options (`textures/SLUS-21355/replacements`).
Enable texture replacement in PCSX2.

Config: `%APPDATA%\CityTweaker\config.json` or `~/.config/CityTweaker/config.json`.

Not included: light glow sprites (no geometry in the data), fog, collision.
Road detail textures are not written to glTF. No road reflections or specular.

## Lighting

Each city reads `assets/city/<city>/<time_weather>/global_lighting.gt`, searched for in the folders
above its `.pck`. The View menu turns it on or off for props and for the city.

## AI paths

Road lanes and train lines come from `assets/city/<city>/<city>_city.aib`, pedestrian paths from
`<city>.graph`. Arrows show the direction; pedestrians walk both ways. Toggle them in the View menu.

## Shared textures

If a city's own `.ppf` lacks pages its `.pck` refers to (the Tokyo dawn and dusk files, for one),
the largest `.ppf` of the same city in the same folder is used.

## Asset browser

"Search" in the menu bar lists every texture and model in a grid, with a fuzzy search and filters.
Textures are also found by the names of the models that use them. Click an asset for its actions.

## Effects

The colour filter, sun, star brightness and lamp glow settings come from `assets/tune/effects`.
The lamps themselves (position, colour, size) come from the props .pck. View menu toggles each.

Wet roads use a mirrored camera (`reflect.rs`), light cones are the game's light cards plus the
same card under street lamps, and streaks are screen-space trails behind lamps (`streaks.rs`).

Lamp glows use `fx_hlight_glow.tex` and `fx_glowstar.tex` from `assets/texture`.

PCSX2 replacements also cover the 16x16 stand-ins the game draws in the distance (see `tile_name`
in `texture.rs`). Export again to get them.

## Release builds

`cargo build --release` uses O3 and fat LTO. Fat LTO is slow and needs several GB of memory.
`.github/workflows/release.yml` also turns on nightly flags and, on Linux, the mold linker. It runs
on pushes to `v*` tags or by hand from the Actions tab. The binaries need a CPU with AVX2
(x86-64-v3): remove `-Ctarget-cpu` there to support older ones.

## Replacements and sky

Opening a city applies any PNG in the replacements folder (subfolders included) whose name matches
one of a texture's PCSX2 names. DDS is not read. "Sky" in the menu bar replaces the dome textures.
