fn main() {
    // The fluent-light variant pins SlintInternal.color-scheme to light, so the standard
    // widgets keep the light palette this app's Theme is built around instead of following
    // the OS dark mode, whose translucent palette paints white text on light cards.
    slint_build::compile_with_config(
        "src/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent-light".into()),
    )
    .expect("Slint UI compilation failed");
}
