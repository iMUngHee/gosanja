# Code Atlas pictograms

The app mark takes the banner's angular route and square waypoints into the viewer.
The same square marks indicate graph endpoints and rule-list items. Gaps interrupt the
path between two outline waypoints. The originals ship under MIT OR Apache-2.0, the
repository's license.

| Role | Files |
| --- | --- |
| Brand | [App mark](app-mark.svg), [favicon](favicon.svg) |
| Viewer sections | [Overview](overview.svg), [structure](structure.svg), [cycle](cycle.svg), [rules](rules.svg), [confidence](confidence.svg), [compare](compare.svg) |
| Definitions | [Definition location](definition.svg), [module or directory](module.svg), [file](file.svg), [function](function.svg), [type](type.svg), [constant or value](value.svg), [external package](external-package.svg) |
| Relations and status | [Reference](reference.svg), [call](call.svg), [incoming](incoming.svg), [outgoing](outgoing.svg), [cycle](cycle.svg), [rule violation](violation.svg), [gap or unobserved relation](gap.svg), [tests](tests.svg) |
| Actions | [Open snapshot](open-snapshot.svg), [filter](filter.svg), [search](search.svg), [back](back.svg), [forward](forward.svg), [zoom in](zoom-in.svg), [zoom out](zoom-out.svg), [zoom to fit](zoom-fit.svg), [open source](open-source.svg), [copy](copy.svg) |

Use confidence for the viewer section and gap for relation status. Keep them out of
the same icon group because their open waypoints look similar at 16 px.

## Drawing and use

- Draw on the `0 0 24 24` viewBox with 2-unit strokes and round caps and joins.
  Keep the painted shape inside the grid. Use filled square waypoints sparingly
  and keep their shape distinguishable from outline waypoints at 16 px.
- Inline the SVG into the page at 16, 20 or 24 CSS px. Set the foreground with
  CSS `color` on the host. Inline SVG inherits that foreground through
  `currentColor`. An SVG loaded through an HTML `img` has its own style context.
- Set `--gosanja-icon-accent` on the host to tint the route on the app mark and
  the exclamation mark on a violation. Both inherit the foreground when the
  variable is unset. Shape carries the meaning in both modes. Keep essential
  strokes at least 3:1 against their background.
- Pair section and relationship icons with a visible label or a tooltip.
  Give icon-only controls an accessible name. When a control or its adjacent text
  already names the icon, mark the inline SVG with `aria-hidden="true"`. Match the
  control's hit area to the host UI independently of the drawing size.
- Link `favicon.svg` as a standalone `image/svg+xml` favicon. It contains its
  own foreground and route colours for light and dark browser chrome.

The relationship drawings use four cues. Reference has a dotted horizontal
trace. Call has a solid bent arrow. Incoming and outgoing use opposite
straight arrows relative to the same selected-definition square. A gap leaves
a wider opening between two outline endpoints.

## Review the sizes

Render every drawing at 16, 20 and 24 CSS px, at native scale on paper and in
dark themes. At 16 px, check the waypoints and the interrupted gap first. Compare
reference with call, definition location with zoom to fit, and value with rule
violation. Repeat with the accent unset and keep the two browser colour schemes
for the standalone favicon.

| Preview palette | Background | Ink | Accent |
| --- | --- | --- | --- |
| Paper | `#f7d6a1` | `#243b4a` | `#a53625` |
| Tokyo Night | `#1a1b26` | `#c0caf5` | `#ff9279` |
| Catppuccin Mocha | `#1e1e2e` | `#cdd6f4` | `#ff9279` |
| Dracula | `#282a36` | `#f8f8f2` | `#ff9279` |
