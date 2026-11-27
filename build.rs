const APP_ICON: &str = "assets/icon/app.ico";

fn main() {
    println!("cargo:rerun-if-changed={APP_ICON}");
    slint_build::compile("ui/view.slint").expect("compile ui/view.slint");
    winresource::WindowsResource::new()
        .set_icon(APP_ICON)
        .compile()
        .expect("embed Windows app icon");
}
