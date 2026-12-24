fn main() {
    let dist = "../../ui/dist";
    println!("cargo:rerun-if-changed={dist}");
    if !std::path::Path::new(dist).join("index.html").exists() {
        std::fs::create_dir_all(dist).expect("create ui/dist");
        println!("cargo:warning=the UI is not built. Run: npm --prefix ui run build");
    }
}
