//! Compositors without a server-side title bar (including GNOME Wayland)
//! delegate dragging, the window menu, close and resize to the app.
use gpui::{CursorStyle, Decorations, Div, MouseButton, ResizeEdge, Window, div, prelude::*, px};

use super::controls::{row, strong};

pub(super) fn title(window: &Window) -> Div {
    row()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .child(strong("Bluetooth Key Sync").ml(px(5.)).text_size(px(16.)).truncate())
        .when(matches!(window.window_decorations(), Decorations::Client { .. }), |title| {
            title
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 && window.window_controls().maximize {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .on_mouse_down(MouseButton::Right, |event, window, _| {
                    if window.window_controls().window_menu {
                        window.show_window_menu(event.position);
                    }
                })
        })
}

pub(super) fn resize(window: &Window) -> Option<Div> {
    let Decorations::Client { tiling } = window.window_decorations() else { return None };
    if window.is_maximized() || window.is_fullscreen() {
        return None;
    }
    let mut handles = Vec::with_capacity(8);
    let mut add = |enabled, edge, cursor, area: Div| {
        if enabled {
            handles.push(area.absolute().occlude().cursor(cursor).on_mouse_down(
                MouseButton::Left,
                move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                },
            ));
        }
    };
    use CursorStyle::{ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft};
    use ResizeEdge::*;
    let horizontal = || div().w_full().h(px(5.));
    let vertical = || div().h_full().w(px(5.));
    let corner = || div().size(px(12.));
    add(!tiling.top, Top, ResizeUpDown, horizontal().top_0());
    add(!tiling.bottom, Bottom, ResizeUpDown, horizontal().bottom_0());
    add(!tiling.left, Left, ResizeLeftRight, vertical().left_0());
    add(!tiling.right, Right, ResizeLeftRight, vertical().right_0());
    add(!(tiling.top || tiling.left), TopLeft, ResizeUpLeftDownRight, corner().top_0().left_0());
    add(!(tiling.top || tiling.right), TopRight, ResizeUpRightDownLeft, corner().top_0().right_0());
    add(
        !(tiling.bottom || tiling.left),
        BottomLeft,
        ResizeUpRightDownLeft,
        corner().bottom_0().left_0(),
    );
    add(
        !(tiling.bottom || tiling.right),
        BottomRight,
        ResizeUpLeftDownRight,
        corner().bottom_0().right_0(),
    );
    Some(div().absolute().inset_0().children(handles))
}
