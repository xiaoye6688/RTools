use super::*;

#[test]
fn frozen_frame_keeps_every_pixel_in_top_down_order_and_ignores_reserved_bytes() {
    let mut data = [1, 2, 3, 0, 4, 5, 6, 9, 7, 8, 9, 128, 10, 11, 12, 255];
    make_opaque_rgba(&mut data);
    assert_eq!(
        data,
        [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]
    );
}

#[test]
fn preview_stays_inside_a_shorter_offset_monitor() {
    let monitor = Area {
        x: 1920,
        y: 200,
        w: 1920,
        h: 1080,
    };
    for point in [(1920, 200), (3839, 200), (1920, 1279), (3839, 1279)] {
        for selecting in [false, true] {
            let panel = overlay::preview_panel(monitor, point, selecting);
            assert!(panel.x >= monitor.x && panel.y >= monitor.y);
            assert!(panel.x + panel.w <= 3840 && panel.y + panel.h <= 1280);
            assert!(panel.x > point.0 || panel.x + panel.w < point.0);
            assert!(panel.y > point.1 || panel.y + panel.h < point.1);
        }
    }
}

#[test]
fn reversed_drag_and_negative_monitor_origin() {
    let desktop = Area {
        x: -1920,
        y: -1080,
        w: 4480,
        h: 2520,
    };
    let p = desktop.local(POINT { x: -1800, y: -1060 });
    assert_eq!(p, (120, 20));
    let q = desktop.local(POINT { x: -1900, y: -1070 });
    assert_eq!(
        Area::between(p, q),
        Area {
            x: 20,
            y: 10,
            w: 101,
            h: 11
        }
    );
    assert_eq!(desktop.local(POINT { x: 4000, y: 2200 }), (4479, 2519));
}

#[test]
fn png_uses_snapshot_channel_order_and_top_to_bottom_rows() {
    let data = [1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 128, 10, 11, 12, 0];
    let size = Area {
        x: 0,
        y: 0,
        w: 2,
        h: 2,
    };
    assert_eq!(pixel(&data, 2, (1, 1)), [12, 11, 10]);
    let bytes = encode(
        &data,
        size,
        Area {
            x: 1,
            y: 0,
            w: 1,
            h: 2,
        },
    )
    .unwrap();
    let png = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!(png.dimensions(), (1, 2));
    assert_eq!(png.as_raw(), &[6, 5, 4, 12, 11, 10]);
}

#[test]
fn invalid_or_oversized_bounds_are_rejected() {
    let size = Area {
        x: 0,
        y: 0,
        w: 1,
        h: 1,
    };
    assert!(encode(&[1, 2, 3, 0], size, Area { x: 1, ..size }).is_err());
    assert!(encode(&[1, 2, 3], size, size).is_err());
    assert!(
        Area {
            w: i32::MAX,
            h: i32::MAX,
            ..size
        }
        .pixel_count()
        .is_err()
    );
    assert!(Area { h: 0, ..size }.pixel_count().is_err());
}
