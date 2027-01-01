use super::*;

#[test]
fn a_typed_path_is_resolved_in_its_text() {
    let home = Path::new("/home/ada");
    for (text, path) in [
        ("/etc/fonts/", "/etc/fonts"),
        ("src", "/r/a/src"),
        ("./src//deep/", "/r/a/src/deep"),
        ("..", "/r"),
        ("../../../..", "/"),
        ("/x/./y/../z", "/x/z"),
        ("~", "/home/ada"),
        ("~/", "/home/ada"),
        ("~//notes", "/home/ada/notes"),
        ("~bob", "/r/a/~bob"),
        ("a~/b", "/r/a/a~/b"),
        ("", "/r/a"),
    ] {
        let resolved = resolve(text, Path::new("/r/a"), Some(home));
        assert_eq!(resolved, Path::new(path), "{text:?}");
    }
    assert_eq!(resolve("~/x", Path::new("/r"), None), Path::new("/r/~/x"));
    // A browser may have relative roots.
    for (current, text, path) in [
        (".", "", "."),
        (".", "src", "src"),
        ("projects", "a/..", "projects"),
        ("projects", "..", "."),
        ("projects", "../..", ".."),
        ("../projects", "../a", "../a"),
    ] {
        let resolved = resolve(text, Path::new(current), None);
        assert_eq!(resolved, Path::new(path), "{text:?} in {current:?}");
    }
}

#[cfg(windows)]
#[test]
fn drives_and_network_paths_are_resolved_as_windows_reads_them() {
    let current = Path::new(r"C:\Users\ada");
    for (text, path) in [
        (r"D:\x\..\y", r"D:\y"),
        ("sub/deep", r"C:\Users\ada\sub\deep"),
        (r"\top", r"C:\top"),
        (r"\\server\share", r"\\server\share\"),
        (r"\\server\share\..\a", r"\\server\share\a"),
        // Without a share there is no folder to ask for.
        (r"\\server", ""),
        (r"\\server\", ""),
        ("//server", ""),
    ] {
        assert_eq!(resolve(text, current, None), Path::new(path), "{text:?}");
    }
}
