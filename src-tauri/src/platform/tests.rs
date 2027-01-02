use super::*;

fn pixel_at(buf: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let idx = (y * width + x) * 4;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[test]
fn right_edge_handle_rounds_inner_corners_keeps_outer_edge_flush_and_premultiplies() {
    let visual = DockHandleVisual {
        x: 1914,
        y: 200,
        width: 6,
        height: 52,
        edge: DockEdge::Right,
        corner_radius_px: 4,
        colors_rgb: vec![(0xF5, 0xED, 0xC0)],
        border_rgb: (0xE7, 0xDD, 0xB0),
    };
    let buf = render_dock_handle_bgra(&visual);
    assert_eq!(buf.len(), 6 * 52 * 4);

    // Screen-inner corners (top-left, bottom-left) are rounded out (transparent).
    assert_eq!(pixel_at(&buf, 6, 0, 0)[3], 0);
    assert_eq!(pixel_at(&buf, 6, 0, 51)[3], 0);

    // Screen-outer corners (top-right, bottom-right) stay 100% flush opaque with border cap.
    assert_eq!(pixel_at(&buf, 6, 5, 0), [0xB0, 0xDD, 0xE7, 255]);
    assert_eq!(pixel_at(&buf, 6, 5, 51), [0xB0, 0xDD, 0xE7, 255]);

    // Middle outer pixel keeps pure headerBg RGB (stored as BGRA); inner 1px edge uses border_rgb.
    let outer_mid = pixel_at(&buf, 6, 5, 26);
    assert_eq!(outer_mid, [0xC0, 0xED, 0xF5, 255]);
    let inner_mid = pixel_at(&buf, 6, 0, 26);
    assert_eq!(inner_mid, [0xB0, 0xDD, 0xE7, 255]);

    // Every pixel obeys premultiplied alpha invariant (B, G, R <= A).
    for px in buf.chunks_exact(4) {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
}

#[test]
fn left_and_top_edge_handles_render_multicolor_stripes_and_correct_inner_corners() {
    // Left edge: vertical stripes along height, inner corners are top-right & bottom-right.
    let left = DockHandleVisual {
        x: 0,
        y: 100,
        width: 4,
        height: 40,
        edge: DockEdge::Left,
        corner_radius_px: 4,
        colors_rgb: vec![(0xF5, 0xED, 0xC0), (0xC9, 0xEB, 0xD9)],
        border_rgb: (0xE7, 0xDD, 0xB0),
    };
    let left_buf = render_dock_handle_bgra(&left);
    assert_eq!(pixel_at(&left_buf, 4, 0, 0)[3], 255); // outer top-left flush
    assert_eq!(pixel_at(&left_buf, 4, 0, 39)[3], 255); // outer bottom-left flush
    assert_eq!(pixel_at(&left_buf, 4, 3, 0)[3], 0); // inner top-right rounded
    assert_eq!(pixel_at(&left_buf, 4, 3, 39)[3], 0); // inner bottom-right rounded
    // Top half yellow headerBg, bottom half mint headerBg (on outer column x=0 without border).
    assert_eq!(pixel_at(&left_buf, 4, 0, 10), [0xC0, 0xED, 0xF5, 255]);
    assert_eq!(pixel_at(&left_buf, 4, 0, 30), [0xD9, 0xEB, 0xC9, 255]);
    // Inner edge x=3 uses border_rgb.
    assert_eq!(pixel_at(&left_buf, 4, 3, 20), [0xB0, 0xDD, 0xE7, 255]);

    // Top edge: horizontal stripes along width, inner corners are bottom-left & bottom-right.
    let top = DockHandleVisual {
        x: 400,
        y: 0,
        width: 40,
        height: 4,
        edge: DockEdge::Top,
        corner_radius_px: 4,
        colors_rgb: vec![(0xF8, 0xCE, 0xDD), (0xCA, 0xE5, 0xFC)],
        border_rgb: (0xEC, 0xB0, 0xC6),
    };
    let top_buf = render_dock_handle_bgra(&top);
    assert_eq!(pixel_at(&top_buf, 40, 0, 0)[3], 255); // outer top-left flush
    assert_eq!(pixel_at(&top_buf, 40, 39, 0)[3], 255); // outer top-right flush
    assert_eq!(pixel_at(&top_buf, 40, 0, 3)[3], 0); // inner bottom-left rounded
    assert_eq!(pixel_at(&top_buf, 40, 39, 3)[3], 0); // inner bottom-right rounded
    // Left half pink headerBg, right half sky headerBg (on outer row y=0 without border).
    assert_eq!(pixel_at(&top_buf, 40, 10, 0), [0xDD, 0xCE, 0xF8, 255]);
    assert_eq!(pixel_at(&top_buf, 40, 30, 0), [0xFC, 0xE5, 0xCA, 255]);
    // Inner edge y=3 uses border_rgb.
    assert_eq!(pixel_at(&top_buf, 40, 20, 3), [0xC6, 0xB0, 0xEC, 255]);
}

#[test]
fn tooltip_position_defaults_below_and_flips_above_near_bottom() {
    // Normal middle position: bottom-preferred places 6px below window bottom.
    let (x, y) = compute_native_tooltip_position(
        500,
        24,
        200,
        244,
        100,
        28,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::Center,
        NativeTooltipSide::Bottom,
    );
    assert_eq!(x, 462);
    assert_eq!(y, 250);

    // Near bottom of work area: flips above window top (`win_top - tip_h - gap`).
    let (x2, y2) = compute_native_tooltip_position(
        500,
        24,
        990,
        1034,
        100,
        28,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::Center,
        NativeTooltipSide::Left,
    );
    assert_eq!(x2, 462);
    assert_eq!(y2, 990 - 28 - 6);
}

#[test]
fn tooltip_position_respects_top_preference_and_flips_below_near_top() {
    // Enough room above: places above window top.
    let (_, y_above) = compute_native_tooltip_position(
        400,
        24,
        200,
        244,
        80,
        26,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::Center,
        NativeTooltipSide::Top,
    );
    assert_eq!(y_above, 200 - 26 - 6);

    // Too close to top edge: flips below window bottom.
    let (_, y_flipped) = compute_native_tooltip_position(
        400,
        24,
        10,
        54,
        80,
        26,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::Center,
        NativeTooltipSide::Top,
    );
    assert_eq!(y_flipped, 54 + 6);
}

#[test]
fn tooltip_position_aligns_start_center_end_and_clamps_horizontally() {
    let (x_start, _) = compute_native_tooltip_position(
        500,
        24,
        200,
        244,
        100,
        28,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::Start,
        NativeTooltipSide::Bottom,
    );
    assert_eq!(x_start, 500);

    let (x_end, _) = compute_native_tooltip_position(
        500,
        24,
        200,
        244,
        100,
        28,
        0,
        0,
        1920,
        1040,
        1.0,
        NativeTooltipAlign::End,
        NativeTooltipSide::Bottom,
    );
    assert_eq!(x_end, 424);

    // Clamp left edge with 6px * scale margin (scale 1.5 -> 9px).
    let (x_left_clamped, _) = compute_native_tooltip_position(
        2,
        20,
        200,
        244,
        120,
        36,
        0,
        0,
        1920,
        1040,
        1.5,
        NativeTooltipAlign::Center,
        NativeTooltipSide::Bottom,
    );
    assert_eq!(x_left_clamped, 9);

    // Clamp right edge with 9px margin.
    let (x_right_clamped, _) = compute_native_tooltip_position(
        1900,
        20,
        200,
        244,
        120,
        36,
        0,
        0,
        1920,
        1040,
        1.5,
        NativeTooltipAlign::Start,
        NativeTooltipSide::Bottom,
    );
    assert_eq!(x_right_clamped, 1920 - 120 - 9);
}

#[test]
fn tooltip_background_and_alpha_recovery_handles_corners_border_badge_and_premultiply() {
    let w = 80;
    let h = 28;
    let badge = TooltipBadgeRect {
        x: 48,
        y: 5,
        width: 24,
        height: 18,
        radius: 4.0,
    };
    let (mut buf, alpha_mask) = render_native_tooltip_background(w, h, 8.0, Some(badge));
    assert_eq!(buf.len(), w * h * 4);
    assert_eq!(alpha_mask.len(), w * h);

    // Four outer corners are outside the 8px rounded rect -> transparent.
    assert_eq!(alpha_mask[0], 0);
    assert_eq!(alpha_mask[w - 1], 0);
    assert_eq!(alpha_mask[(h - 1) * w], 0);
    assert_eq!(alpha_mask[(h - 1) * w + (w - 1)], 0);

    // Interior has target opacity 242 (~95%).
    assert_eq!(alpha_mask[14 * w + 20], 242);

    // Border pixel at top-center is brighter than plain interior background.
    let border_px = pixel_at(&buf, w, 40, 0);
    let interior_px = pixel_at(&buf, w, 20, 14);
    assert!(border_px[2] > interior_px[2] && border_px[1] > interior_px[1]);

    // Shortcut badge interior is brighter than plain interior background.
    let badge_px = pixel_at(&buf, w, 60, 14);
    assert!(badge_px[2] > interior_px[2] && badge_px[1] > interior_px[1]);

    // Simulate GDI DrawTextW writing crisp white text `#FBF7EC` while clearing alpha to 0.
    let text_idx = (14 * w + 20) * 4;
    buf[text_idx] = 0xEC;
    buf[text_idx + 1] = 0xF7;
    buf[text_idx + 2] = 0xFB;
    buf[text_idx + 3] = 0;

    apply_alpha_mask_and_premultiply(&mut buf, &alpha_mask);

    // Text pixel alpha is restored to 242 and premultiplied accurately.
    let recovered = pixel_at(&buf, w, 20, 14);
    assert_eq!(recovered[3], 242);
    assert_eq!(recovered[0], ((0xECu16 * 242 + 127) / 255) as u8);
    assert_eq!(recovered[1], ((0xF7u16 * 242 + 127) / 255) as u8);
    assert_eq!(recovered[2], ((0xFBu16 * 242 + 127) / 255) as u8);

    // Every pixel strictly satisfies premultiplied alpha invariant (B, G, R <= A).
    for px in buf.chunks_exact(4) {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
}
