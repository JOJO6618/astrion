use super::{subtract, Scene};

#[test]
fn every_uncovered_pixel_stays_private() {
    for clip in [[1, 1, 4, 4], [0, 0, 5, 5], [3, 3, 8, 8], [5, 0, 8, 4]] {
        let scene = Scene {
            visible: vec![],
            masks: subtract([0, 0, 5, 5], clip),
            focus: None,
            foreground: None,
        };
        let mut pixels = [0u8; 100];
        scene.redact(&mut pixels, 5);
        for y in 0..5 {
            for x in 0..5 {
                let covered = x >= clip[0] && y >= clip[1] && x < clip[2] && y < clip[3];
                assert_eq!(
                    pixels[((y * 5 + x) * 4) as usize],
                    if covered { 0 } else { 104 }
                );
            }
        }
    }
}
