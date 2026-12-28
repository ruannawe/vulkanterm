Based on vt100 0.16.2 from crates.io under MIT (see LICENSE). The manifest omits development-only dependencies. VulkanTerm extends the primary grid in grid/reflow.rs and exposes resize and history controls through screen.rs. Alternate screens continue using the upstream sizing path. Run the regression tests in vt-shell before upgrading.

Local changes also cover OSC 8 metadata in perform.rs, screen.rs and row.rs, prompt markers, mouse pixel mode and a viewport counter for selection tracking.

OSC 133 metadata also stores the input column and optional exit status and duration on prompt rows. The renderer reads the live input independently of the scrollback viewport. Row::mark_input also keeps a signature of the prompt text. Row::input_start returns nothing while other text covers the prompt, as in a Readline incremental search, so the renderer shows the whole row. Row clearing drops the annotations and reflow carries them with the prompt where the column still fits.

Selection and reflow marks use retained row indices (usize) and cell columns (u16). Add the visible row to Screen::viewport_index() to obtain its index. Screen::selection_text reads inclusive endpoints without moving the viewport. Reflow remaps those indices and discards evicted marks. Screen::content_end_row bounds Select All at the last occupied row or cursor. Screen::clear_buffer retains the primary cursor row and leaves alternate screens untouched.

DEC private mode 1007 defaults to enabled. DECSET and DECRST toggle it, and both RIS and DECSTR restore this specific default. DECSTR also ends synchronized output. vt-shell answers the corresponding DECRQM query. vt-app translates wheel steps to cursor keys on the alternate screen when mouse reporting is inactive.

Wide characters that wrap one column early after occupied cells preserve the logical line during copy and reflow. In a single-row pane the previous row is already in scrollback when wrapping, so the wrap flag is recorded there if retained. The vt-shell tests cover both cases during resize.

The vttest regression covers HVP, IND, NEL and DECALN. Cursor reports account for the active origin and clamp pending wrap to the last column. Changing scrolling margins homes the cursor according to origin mode. Backspace and cursor left cancel pending wrap before moving.

The OSC color callback forwards BEL versus ST termination to vt-shell so replies use the same terminator. The default callback delegates to unhandled_osc. Each PTY owns its color overrides outside the screen model.

DECSET and DECRST 2026 notify the host through Callbacks::synchronized_output. RIS and DECSTR also end a block. Screen::presentation_snapshot copies the active grid and the visible portion of scrollback for rendering. vt-shell owns the frozen presentation and the 150 ms deadline. The live parser continues handling output and answering queries.

RIS calls Callbacks::hard_reset to clear both Kitty keyboard stacks in vt-shell. DECSTR preserves them. Private CSI u sequences use the existing unhandled_csi callback.

Screen::text writes characters of width 1 or 2 through Row::put when they fit on the line and do not split a wide character. Everything else takes the upstream path in Screen::text_slow. Both must leave the same grid. Scrolling reuses the evicted history row instead of allocating one.

Row::resize clears a wide character cut by the new width. Reflow reads the width of each history row, since a resize with an active scroll region keeps the old one.

Bash and Zsh integration emit OSC 133;B;k=s at the end of PS2. Screen::mark_continuation stores the input column without creating another prompt or command block. Selection across rows skips the secondary prompt while retaining the shell input's indentation. Reflow retains the boundary when it fits the new width.
