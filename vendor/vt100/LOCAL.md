Based on vt100 0.16.2 from crates.io under MIT (see LICENSE). The manifest omits development-only dependencies. VulkanTerm extends the primary grid in grid/reflow.rs and exposes resize and history controls through screen.rs. Alternate screens continue using the upstream sizing path. Run the regression tests in vt-shell before upgrading.

Local changes also cover OSC 8 metadata in perform.rs, screen.rs and row.rs, prompt markers, mouse pixel mode and a viewport counter for selection tracking.

OSC 133 metadata also stores the input column and optional exit status and duration on prompt rows. The renderer reads the live input independently of the scrollback viewport. Row clearing drops the annotations and reflow carries them with the prompt where the column still fits.
