fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/mamabots.ico");
        res.set("ProductName", "MamaBots");
        res.set("FileDescription", "MamaBots");
        res.compile().expect("could not embed the app icon");
    }
}
