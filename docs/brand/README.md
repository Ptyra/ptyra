# ptyra brand

The mark is four panes in the pane state colors, on a dark tile. The wordmark is "ptyra" in JetBrains Mono Bold, turned into outlines, followed by a cursor block.

| File | Use |
|---|---|
| `mark.svg` | The mark at 64 px and up |
| `mark-small.svg` | The mark at 32 px and below: thicker strokes, edge-to-edge tile |
| `lockup-dark.svg`, `lockup-light.svg` | Mark and wordmark, for dark or light backgrounds |
| `wordmark-dark.svg`, `wordmark-light.svg` | Wordmark only |
| `png/` | Icons at 16 to 1024 px and `apple-touch-icon.png` (180 px) |

The tile stays dark on both backgrounds. Keep the panes in this order: free top left (with the dot), busy top right, done bottom left, needs attention bottom right.

| Name | Hex |
|---|---|
| Ink (page) | `#0b1020` |
| Tile | `#151c33` |
| Text on dark | `#e8ecf4` |
| Text on light | `#141a2a` |
| Free | `#24db86` (on light: `#0f9d5c` for the cursor) |
| Busy | `#f5c84c` |
| Done | `#a77bf3` |
| Needs attention | `#ff5263` |

The website, in `site/`, uses Schibsted Grotesk for text and JetBrains Mono for code. Both are under the SIL Open Font License, which is included in `site/fonts/`.

`options/` holds the four directions that were considered.
