# ui components

Reusable pieces for the app. Drop this folder into `src/components/` and add
`mod ui; pub use ui::*;` to `src/components/mod.rs` (already done in the copy
that came with it).

To see them all: put `ComponentGallery {}` in any screen, then flip dark mode
and language in the settings drawer.

## How every component works

- **Theme and language come from settings.** `use_theme()` reads your
  `AppSettings` (`dark_mode`, `language`) and hands back ready-made Tailwind
  classes and text. Components never write a colour class themselves:
  `theme.surface()`, `theme.line()`, `theme.muted()`, `theme.tone(Tone::Gold).solid`,
  and `theme.t("Back")` for words the component shows on its own: write the
  English, and add the Italian to `data/strings/it.json`.
- **Props aware.** Anything that differs between two uses (text, icon, tone,
  size, variant, child elements) is a prop with a sensible default. Icons are
  passed in as elements: `icon: rsx! { Volume2 { class: "size-5" } }`.
- **State aware.** Per-use state (selected, active, playing, value, progress)
  comes in as props from the screen. Changes go back out through `EventHandler`
  props. Only brief UI state (pressed, focused, tapped) lives inside, in `use_signal`.
- **No data loading.** Screens read the database and pass data down.

## Tones and sizes

`Tone`: Neutral, Gold, Green, Coral, Blue, Purple, Pink. Each has `solid`,
`soft`, `wash`, `fg`, `border`, `fill`, `ring` classes for light and dark.
`Size`: Sm, Md, Lg.

## The pieces

| Component | What it's for |
| --- | --- |
| `Button` | every press: text, round speaker / mic, full-width actions |
| `Pill` | chips, badges, coin count, stat chips |
| `Progress` | Bar, Ring, Segments (6 / 10), Split (80 / 20) |
| `Card` | drop, hot deal, loot box, phrase of the day, any boxed content |
| `Tile` | shelves, games, bag items, characters (Normal / Selected / Complete / Locked) |
| `ListRow` | books, songs, example sentences |
| `MediaCard` | series and episodes with a picture |
| `Sentence` | words with states: scores, gaps, highlights, new words |
| `ChatBubble` | chat lines, yours scored Green / Amber / Red |
| `ScreenHeader` | screen titles with back and a right-hand slot |
| `SearchField` | the Vault search, controlled by the screen |
| `Wave` | voice bars, native vs you |
| `Calendar` | days you showed up |
| `TermHero`, `YourTurnBar`, `SongHeader`, `MediaActions` | built from the ones above |

## Icons

The icons components draw themselves are listed in `glyphs.rs`. If your
`icons` crate names one differently, change it there.

## Adding a new component

Copy the shape of an existing one (`pill.rs` is the smallest): call
`use_theme()` first, take data and state as props, build class strings from
the theme with `format!`, and keep every Tailwind class written out in full.
