# Interface visual specification (2026-11-07)

Step 0 of the GUI redesign plan. **The style is Material 3 (dark), decided by the user on 2026-11-07; the "Wartime File" style and other candidates are no longer used.** The typesetting L3 + L4 was confirmed by the user on 2026-11-07.

<a id="效能優先的顯示方案"></a>
## Display plan with performance first

**Current path**: `Ui` composites the whole screen's interface on the CPU into one full-screen RGBA canvas, and then `Renderer::set_overlay` **creates** a new full-screen texture and uploads it on every redraw. When the map moves, the minimap triggers redraws up to 20 times per second. At 4K, each upload is about 33 MB, and the CPU compositing time grows with the number of elements on screen.

**Target path: GPU batched rectangles**

1. Each frame, the interface produces only one **list of rectangle instances**. Each instance contains position, size, color (optionally a two-color gradient), corner radius, border width and color, and atlas UV.
2. One instanced draw call draws the whole interface. Rounded corners, borders and shadows are computed in the shader with SDF, so no images are needed.
3. Text and icons live in the **same atlas**. Glyphs use BMFont (reusing `font.rs`), and icons are single-color masks whose color is set by the instance.
4. The instance list is rebuilt only when the content changes. The list is small (thousands of instances, about a few hundred KB), so no full-screen texture is uploaded any more.

**Two steps:**

| Step | Approach | Cost | Benefit |
| --- | --- | --- | --- |
| Can be done now | Change `set_overlay` to reuse the same texture and update it with `write_texture`, rebuilding only when the size changes; make the minimap viewport a separate small texture or a GPU rectangle | S | Removes the texture allocation on every redraw; moving the map no longer recomposites the whole interface |
| New interface | The new layout outputs rectangle instances directly, without going through the CPU canvas | Merged into step 4 of the redesign | CPU compositing and full-screen upload both disappear |

<a id="風格決定"></a>
## Style decision

The user selected **Material 3 (dark)** on 2026-11-07. The earlier A "Wartime File" and the B–E candidates are all abandoned, and their palettes and mockups are no longer maintained.

- The design principles come from [Material 3](https://m3.material.io/): color roles, shape, type-scale hierarchy, state layers, and accessible contrast. The principles themselves may be used freely; Google's logos and brand are not used.
- Icon sources: Material Symbols (Apache-2.0) for general UI icons, and game-icons.net for military-themed icons. The licensing rules are in [asset licensing](asset-licensing.md).
- The primary color is olive/amber (amber as the primary role, olive as the neutral surface), so the game keeps a war-themed character. If the primary color is changed later, only the palette below needs to change.

<a id="排版候選樣稿-targetuimockupslayout_png-為舊配色"></a>
## Layout candidates (mockups `target/ui/mockups/layout_*.png` show the old colors)

| Layout | Approach | Performance characteristics |
| --- | --- | --- |
| L1 Floating windows | Windows float over the map and may overlap | Window positions are not fixed; overlaps must be drawn in order; a fixed region cannot be redrawn alone |
| L2 Left dock | A fixed left navigation bar; panels dock at full height | Layout regions are fixed, so it is easiest to redraw only the changing regions; less of the map is visible |
| L3 Bottom command bar | The top bar shrinks to one line, functions move to the bottom, and panels expand upward from the bottom | Regions are fixed; the upper half of the map is always visible |
| L4 Full-screen management page | The management screen fills the display and map drawing is paused | No map is drawn while open, so GPU load is lowest; returning to the map takes one action |

**Revised 2026-11-14 (user decision): top tabs plus a right-hand drawer.** The earlier L3 + L4 choice (bottom command bar and full-screen management pages) is replaced by one skeleton:

| Region | Contents |
| --- | --- |
| Top bar (48 px) | Resources on the left; eight navigation tabs on the right (research, production, construction, diplomacy, army, navy, air force, politics), the open one highlighted |
| Right drawer (480 px) | One management panel at a time, docked to the right edge under the top bar; the map stays visible and clickable on its left. Pickers and sub-windows open to the left of the drawer |
| Bottom status bar (40 px) | Pause and speed controls and the date on the left; help and menu on the right |
| Always present | Notification column and minimap |

Drawer content is a single column of cards, one card per item, with the actions of an item on the card itself. A panel that truly needs the whole screen (the technology tree, the division designer) may still open as a centered or full-width page.



<a id="風格規則"></a>
## Style rules

These rules make every element drawable with GPU rectangles:

- Allowed primitives only: solid rounded rectangles, shadow rectangles (semi-transparent black, offset 4–10 px, not blurred), text, and single-color icons.
- No bitmap texture backgrounds, no nine-slice image frames, and no frosted glass.
- Icons are always **single-color silhouettes**; state and domain change only the color.
- Shapes (Material 3 hierarchy): panels and dialogs have a radius of 24; cards and notice cards 16; buttons, tabs and navigation indicators are capsules (radius = half the height); progress bars are 12 px high with a radius of 6.
- Button types: primary (filled with primary), secondary (filled with secondary container), and text (no background). The selected navigation item is a 32 px high capsule background; the others have no frame.
- States: the same shape changes only its fill. Hover = 8% foreground overlay on the base color, press = 12%, disabled = content at 38% opacity and background at 12%.
- Elevation: expressed by the lightness steps of the surface containers; add one shadow rectangle when needed, and do not stack multiple shadows.
- Font: Noto Sans TC (with SC supplementary glyphs, OFL), Regular/Bold; sizes 12/14/16/20/22 (corresponding to Material's label/body/title/headline).
- Spacing: in 4 px units. Panel padding 24, card gap 12, top bar height 48, bottom navigation bar height 84.
- Minimum clickable area 40×40 px (desktop); text against its background at least 4.5:1 contrast.
- Baseline resolution 1920×1080; other resolutions use the existing UI scaling.

<a id="色票material-3-深色橄欖琥珀"></a>
## Palette (Material 3 dark, olive/amber)

| Role | Value | Use |
| --- | --- | --- |
| surface container low | `#211F19` | Top bar, bottom navigation bar |
| surface container | `#2A2720` | Panels, dialogs |
| surface container high | `#35322A` | Cards, notice cards |
| surface container highest | `#4A4739` | Secondary buttons, progress bar track, selection indicator |
| on surface | `#E8E2D4` | Primary text, icons |
| on surface variant | `#B2AB9B` | Secondary text |
| primary | `#E9C16C` | Emphasis, primary buttons, progress bars |
| on primary | `#3E2E00` | Text on primary buttons |
| primary hover / press | `#F2CF86` / `#C9A55E` | Primary button states |
| disabled background | `#35322A` | Disabled buttons; text uses on surface variant |
| domain colors (land / air / sea / research) | `#78BE6E` / `#5AAAEB` / `#6482E6` / `#EBAF46` | Unit and domain markers |

Style does not affect drawing cost (gradients are computed in the shader and need no images). **Efficiency is decided by the drawing path, not by the style.** The following approaches become noticeably expensive, so avoid them in any style:

| Approach | Why it is expensive |
| --- | --- |
| Frosted glass / background blur | Each panel needs an extra full-screen blur pass |
| Bitmap texture backgrounds, nine-slice image frames | Take up atlas space; state cannot be shown by recoloring alone, so each state needs another image |
| Many stacked semi-transparent layers | Pixels are drawn repeatedly (overdraw); a single semi-transparent panel layer is fine |
| Constantly running animations (glows, scanlines, particles) | Must be rebuilt or redrawn every frame; the interface cannot skip drawing when nothing has changed |
