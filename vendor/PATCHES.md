# Vendored crates

`layershellev` 0.19.1 (MIT), copied unchanged except for `src/lib.rs`: it adds the statics
`XDG_APP_ID` and `XDG_WINDOW_TITLE` and calls `xdg_toplevel.set_app_id` / `set_title` with them
when an xdg window is created. Without it the window has no app id, so niri window rules,
the launcher entry and the DMS dock cannot match it. Drop this when upstream has an option for it.

`iced_layershell` 0.19.1 (MIT), copied unchanged except for one line in `src/conversion.rs`: the cursor for
`Interaction::ResizingDiagonallyUp` was mapped to the same shape as `ResizingDiagonallyDown` (`NwseResize`).
It now uses `NeswResize`, so dragging a selection by its top-right or bottom-left corner shows the right arrow.
Drop this when upstream maps the two shapes separately.

`layershellev` also has a second change in `src/strtoshape.rs`: the name of `Shape::NwseResize` was
`"nesw_resize"`, so asking for the north-west/south-east arrow produced the other diagonal, and
`Shape::NeResize` had no name. Both are fixed and a test checks every shape's name leads back to it.

`layershellev` has a third change in `src/lib.rs`: `request_toplevel(ToplevelRequest)` queues Minimize, ToggleMaximize, Move and
Resize(edge) for the xdg window the pointer is in, and the event loop applies them (`apply_toplevel_requests`), using the
pointer serial the library already records. The maximized state is read from each configure event. Halvex needs this where
the desktop (KDE) is asked for no title bar and Halvex draws its own. Drop it if upstream gains window actions.

`iced_layershell` has two further changes. In `src/conversion.rs` the cursor for `Interaction::Idle` (the ordinary arrow)
was the busy cursor, and several types (progress, context menu, alias, no-drop, column and row resize, all-scroll) fell
back to the arrow; they now map to their own shapes. In `src/multi_window.rs` the last cursor shape sent is forgotten
when the pointer enters a window, so the shape is sent again and the compositor's own arrow cannot stay.
