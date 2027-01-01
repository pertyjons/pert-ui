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
}
