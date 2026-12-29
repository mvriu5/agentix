fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/agentix.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/agentix.ico")
            .set("ProductName", "Agentix")
            .set("FileDescription", "Agentix")
            .compile()
            .expect("Agentix Windows resources");
    }
}
