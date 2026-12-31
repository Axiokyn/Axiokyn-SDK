fn main() {
    axiokyn_gui_build::build(&axiokyn_gui_build::Sources {
        main: std::path::PathBuf::from("ui/view.ui"),
        i18n: Vec::new(),
        libraries: Vec::new(),
        also: None,
        code: String::new(),
    });
}
