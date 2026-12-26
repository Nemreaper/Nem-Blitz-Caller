fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon_64.rgba");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("CompanyName", "Nemreaper");
        res.set("ProductName", "Nem: Blitz Caller");
        res.set("FileDescription", "Nem: Blitz Caller");
        res.compile()
            .expect("failed to compile Windows icon resource");
    }
}
