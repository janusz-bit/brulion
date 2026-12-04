//! tst_atrament_layout's browserScenes: every scene of `tests/atrament/layout/browser_scenes.html`
//! laid out and compared with Chromium's border boxes (read from the C++ test's rows), within
//! 0.02 px (the browser rounds to 1/64 px).

mod support;

use atrament_base::size;
use atrament_layout::LayoutEngine;
use support::*;

#[test]
fn as_chromium_lays_them_out() {
    let scenes = browser_scenes();
    assert!(scenes.len() >= 54, "{} scenes", scenes.len());
    let mut failures = Vec::new();
    for s in &scenes {
        let mut e = LayoutEngine::new();
        let mut parser = SceneParser::new(&mut e, &s.scene);
        let root = parser.parse();
        assert!(parser.error.is_empty(), "{}: {}", s.name, parser.error);
        let order = parser.preorder.clone();
        assert_eq!(order.len() * 4, s.rects.len(), "{}", s.name);
        e.compute(root, size(s.width, s.height));
        for (i, &n) in order.iter().enumerate() {
            let r = e.layout(n).rect;
            let want = &s.rects[i * 4..i * 4 + 4];
            let got = [r.left(), r.top(), r.width(), r.height()];
            if got.iter().zip(want).any(|(a, b)| (a - b).abs() > 0.02) {
                failures.push(format!(
                    "{}: node {i}: got {got:?}, Chromium {want:?}",
                    s.name
                ));
                break;
            }
        }
    }
    eprintln!(
        "{} of {} browser scenes as Chromium lays them out",
        scenes.len() - failures.len(),
        scenes.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}
