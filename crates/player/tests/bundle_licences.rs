//! What the player embeds is credited in the app that carries it.

#[test]
fn the_app_bundle_carries_the_brush_fonts_licence() {
    let script = include_str!("../../../scripts/bundle.sh");
    assert!(
        script.contains(r#"cp crates/player/assets/YujiBoku-OFL.txt "$app/Contents/Resources/""#)
    );
}
