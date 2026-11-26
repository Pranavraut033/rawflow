# rawflow desktop app: rules for UI work

Stack: Tauri 2 + SvelteKit (SPA) + Tailwind CSS v4. Polish and new UI follow the `ui-builder` skill.

## Reusable components (required)

- **Build screens from `src/lib/ui/`.** Import from `$lib/ui`: `Button`, `Badge`, `Card`, `FilterChip`, `Dialog`, `EmptyState`, `Progress`, `PhotoTile`, `ThumbGrid`, `Field`, `Split`, `Panel`, `inputCls`, `cn`.
- **Every screen uses one frame:** `Split` (content left, 320 px `Panel` right). The `Panel` footer holds the view's one primary action, so it's always in the same place. Content panes scroll; the window doesn't.
- **Extract, don't copy.** When the same markup appears twice, or carries a11y wiring (focus, ARIA, keys), make it a component in `src/lib/ui/` (one per file), export it from `index.ts`, and use it everywhere.
- **Variants are few and named for intent.** Button: `primary | secondary | ghost | danger` × `sm | md | icon`. Badge tones: `neutral | muted | info | success | warning | danger`. Add a variant to the component instead of overriding classes at the call site. `cn()` doesn't merge conflicting utilities.
- **One primary button per view.** Everything else is secondary or ghost. `danger` is only for actions that destroy files (Free SD card). Reject is reversible, so it isn't danger.

## Tokens

- Colours come only from `../design/themes.json`, applied as `--rf-*` by `src/lib/theme.ts` and mapped in `src/lib/global.css` (`@theme inline`). Utilities: `bg-bg`, `bg-surface`, `border-line`, `text-fg`, `text-muted`, `bg-surround`, `bg-accent`/`text-accent-fg`, `text-info|warning|danger|success`, `bg-danger-button`/`text-danger-fg`.
- The stock Tailwind palette is switched off (`--color-*: initial`), so there are no hex values, arbitrary colours or opacity-derived text colours.
- Type: `text-xs|sm|base|lg|xl` (12/13/14/16/20 px). Radius: `rounded-sm|md|lg|full`. Shadows: `shadow-raised`, `shadow-modal`. Spacing is the default 4 px scale.
- Anything behind a photo uses `bg-surround` (neutral grey) and nothing else. Status text sits on a `Badge` chip, never straight on a photo.
- Run `python3 design/check_contrast.py` (repo root) after touching `themes.json`.

## Behaviour and a11y

- Status is icon + text, never colour alone.
- Keyboard:
  - `:focus-visible` gets a 2 px ring in `text` colour. Never remove it.
  - Toolbars use one tab stop with arrow keys (see `StepBar.svelte`).
  - Single-key shortcuts fire only in their focused view.
- `Dialog` is the native `<dialog>`. On destructive prompts, put `autofocus` on Cancel. Focus returns to the opener even on WebKit, where a click doesn't focus a button.
- Reversible actions use `change()` + Undo (`app.svelte.ts`), shown on screen and in the toast. Only Free SD card confirms.
- Every list or panel has empty, loading and error states (`EmptyState`, skeletons in `+page.svelte`).
- Desktop feel:
  - The body never scrolls; panes do (`data-overscroll`).
  - Arrow cursor on controls; chrome isn't selectable, content is (`.selectable`, inputs, code).
  - The header carries `data-tauri-drag-region`.

## Data

`src/lib/core.ts` is the only data source (fixtures now, `rawflow --json` sidecar later). Screens never read fixtures directly.

## Checks

`npm run check` (types and a11y), `npm test` (fixtures), then `npm run tauri dev` and look at light, dark and high contrast.
