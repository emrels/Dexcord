//! The message boxes: when plugins' items beside one are drawn and pressed.

use dexnative::ui::composer::Composers;
use dexnative::ui::quad::Rect;
use std::collections::HashMap;

/// The row of a box's own buttons, and the room after them.
const ROW: Rect = Rect::new(1826.0, 967.0, 112.0, 56.0);
const ROOM: Rect = Rect::new(1906.0, 986.0, 32.0, 18.0);
const BOX_LAYER: u32 = 3;
const OVER: u32 = 9;

fn rect(fields: &mut HashMap<usize, f32>, at: usize, [x, y, w, h]: [f32; 4]) {
    for (i, value) in [x, y, w, h].into_iter().enumerate() {
        fields.insert(at + i * 4, value);
    }
}

fn observe(boxes: &mut Composers, kind: u32, order: u32, fields: &HashMap<usize, f32>) {
    let field = |at| fields.get(&at).copied().unwrap_or(0.0);
    boxes.observe(kind, field);
    boxes.filed(kind, order, field);
}

/// The emoji button's picture as Discord paints it, at `scale`.
fn emoji(boxes: &mut Composers, scale: f32) {
    let mut fields = HashMap::new();
    let bounds = [1833.0, 986.0, 18.0, 18.0].map(|v| v * scale);
    rect(&mut fields, 0x38, bounds);
    rect(&mut fields, 0x48, [0.0, 0.0, 4000.0, 2000.0]);
    observe(boxes, 8, BOX_LAYER, &fields);
}

fn quad(boxes: &mut Composers, order: u32, bounds: [f32; 4]) {
    let mut fields = HashMap::from([(0x44, 1.0)]);
    rect(&mut fields, 0x10, bounds);
    rect(&mut fields, 0x20, [0.0, 0.0, 4000.0, 2000.0]);
    observe(boxes, 3, order, &fields);
}

fn placed(scale: f32) -> Composers {
    let mut boxes = Composers::default();
    boxes.begin(scale);
    boxes.place(1, ROW, ROOM);
    boxes
}

#[test]
fn a_box_is_on_screen_while_its_own_icons_are_painted() {
    for scale in [1.0, 1.5] {
        let mut boxes = placed(scale);
        // The box's background, then its icon.
        quad(&mut boxes, 1, [0.0, 0.0, 4000.0, 2000.0]);
        emoji(&mut boxes, scale);
        let [shown] = boxes.finish() else {
            panic!("the box is there at {scale}");
        };
        assert_eq!(shown.room(), ROOM);
        assert_eq!(shown.area(), Rect::new(1906.0, 979.0, 32.0, 32.0));
        assert!(shown.reachable());
        assert_eq!(shown.layer(), Some(BOX_LAYER));

        // A later frame may replay the box without laying it out.
        boxes.begin(scale);
        emoji(&mut boxes, scale);
        assert_eq!(boxes.finish().len(), 1);
    }
}

#[test]
fn a_box_that_is_gone_is_forgotten() {
    let mut boxes = placed(1.0);
    // Something else painted where the box was: not an icon of the row.
    quad(&mut boxes, 1, [1826.0, 967.0, 112.0, 56.0]);
    let mut elsewhere = HashMap::new();
    rect(&mut elsewhere, 0x30, [20.0, 986.0, 18.0, 18.0]);
    observe(&mut boxes, 6, 1, &elsewhere);
    assert!(boxes.finish().is_empty());

    // It does not come back by itself.
    boxes.begin(1.0);
    emoji(&mut boxes, 1.0);
    assert!(boxes.finish().is_empty());
}

#[test]
fn what_lies_over_the_items_keeps_presses_from_them() {
    let mut boxes = placed(1.0);
    emoji(&mut boxes, 1.0);
    // A dialog's backdrop.
    quad(&mut boxes, OVER, [0.0, 0.0, 4000.0, 2000.0]);
    let [shown] = boxes.finish() else {
        panic!("still painted");
    };
    assert!(!shown.reachable());
    // Drawn on the box's own layer, so the dialog stays over them.
    assert_eq!(shown.layer(), Some(BOX_LAYER));
}

#[test]
fn there_are_only_a_few_boxes() {
    let mut boxes = Composers::default();
    boxes.begin(1.0);
    for key in 0..5u8 {
        // Side by side.
        let x = 200.0 * f32::from(key);
        boxes.place(
            u64::from(key),
            Rect::new(x, 967.0, 112.0, 56.0),
            Rect::new(x + 80.0, 986.0, 32.0, 18.0),
        );
        let mut fields = HashMap::new();
        rect(&mut fields, 0x30, [x + 7.0, 986.0, 18.0, 18.0]);
        observe(&mut boxes, 6, 1, &fields);
    }
    // The first two, placed longest ago, are not followed any more.
    assert_eq!(boxes.finish().len(), 3);
    boxes.clear();
    assert!(boxes.finish().is_empty());
}

#[test]
fn a_box_where_another_was_replaces_it() {
    let mut boxes = placed(1.0);
    // The same row under a new key, as another channel's might be.
    boxes.place(2, ROW, ROOM);
    emoji(&mut boxes, 1.0);
    assert_eq!(boxes.finish().len(), 1);
}
