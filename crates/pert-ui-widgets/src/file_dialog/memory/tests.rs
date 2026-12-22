use super::*;
use crate::FileDialogRequest;

#[test]
fn the_least_recently_used_gives_way_at_capacity() {
    let memory = FileDialogMemory::new();
    for index in 0..=FileDialogMemory::MAX_CONTEXTS {
        let folder = format!("/r/{index}");
        assert!(memory.record(Some(&format!("c{index}")), Path::new(&folder), None, None));
    }
    assert_eq!(memory.last_folder(Some("c0")), None, "the oldest context");
    assert_eq!(memory.last_folder(Some("c1")), Some("/r/1".into()));
    let recent = memory.recent_folders();
    assert_eq!(recent.len(), FileDialogMemory::MAX_RECENT);
    assert_eq!(
        recent[0],
        PathBuf::from(format!("/r/{}", FileDialogMemory::MAX_CONTEXTS))
    );
    // A folder used again moves to the front and is listed once.
    let again = recent[3].clone();
    assert!(memory.record(None, &again, None, None));
    let recent = memory.recent_folders();
    assert_eq!(recent[0], again);
    assert_eq!(recent.iter().filter(|folder| **folder == again).count(), 1);
    assert_eq!(recent.len(), FileDialogMemory::MAX_RECENT);
    // Every memory the dialog can build is one it can read back.
    assert_eq!(FileDialogMemory::decode(&memory.encode()).unwrap(), memory);
    assert!(memory.encode().len() < FileDialogMemory::MAX_DOCUMENT_BYTES);
}

#[test]
fn a_context_used_again_is_not_the_one_dropped() {
    let memory = FileDialogMemory::new();
    for index in 0..FileDialogMemory::MAX_CONTEXTS {
        assert!(memory.record(Some(&format!("c{index}")), Path::new("/r"), None, None));
    }
    // The oldest is used again, then one more context arrives.
    assert!(memory.record(Some("c0"), Path::new("/r/again"), None, None));
    assert!(memory.record(Some("new"), Path::new("/r"), None, None));
    assert_eq!(memory.last_folder(Some("c0")), Some("/r/again".into()));
    assert_eq!(memory.last_folder(Some("c1")), None, "now the oldest");
    assert_eq!(memory.last_folder(Some("new")), Some("/r".into()));
}

#[test]
fn one_folder_under_two_spellings_is_one_recent_folder() {
    let memory = FileDialogMemory::new();
    assert!(memory.record(None, Path::new("/r/a"), None, None));
    assert!(memory.record(None, Path::new("/r/b"), None, None));
    assert!(memory.record(None, Path::new("/r/./a"), None, None));
    assert_eq!(
        memory.recent_folders(),
        [PathBuf::from("/r/./a"), PathBuf::from("/r/b")]
    );
    assert_eq!(FileDialogMemory::decode(&memory.encode()).unwrap(), memory);
}

#[test]
fn the_fullest_memory_fits_its_document_and_reads_back() {
    // Every character of every value needs an escape.
    let memory = FileDialogMemory::new();
    let key = |index: usize| {
        let tail = format!("{index:02}");
        format!(
            "{}{tail}",
            "\\".repeat(FileDialogRequest::MAX_KEY_CHARS - tail.len())
        )
    };
    let folder = |index: usize| {
        let tail = format!("/{index:03}");
        format!(
            "{}{tail}",
            "\"".repeat(FileDialogMemory::MAX_PATH_BYTES - tail.len())
        )
    };
    assert!(memory.record(
        None,
        Path::new(&folder(900)),
        Some(&key(99)),
        Some(EntrySort::new(
            EntryColumn::Modified,
            SortDirection::Descending
        )),
    ));
    for index in 0..FileDialogMemory::MAX_CONTEXTS {
        assert!(memory.record(
            Some(&key(index)),
            Path::new(&folder(index)),
            Some(&key(index)),
            None,
        ));
    }
    let text = memory.encode();
    assert!(
        text.len() <= FileDialogMemory::MAX_DOCUMENT_BYTES,
        "{}",
        text.len()
    );
    assert_eq!(FileDialogMemory::decode(&text).unwrap(), memory);
}

#[test]
fn a_folder_that_cannot_be_stored_leaves_the_earlier_one() {
    let memory = FileDialogMemory::new();
    assert!(memory.record(Some("c"), Path::new("/r/a"), Some("txt"), None));
    for folder in [
        "/r/a\nb",
        "",
        &"a".repeat(FileDialogMemory::MAX_PATH_BYTES + 1),
    ] {
        assert!(!memory.record(Some("c"), Path::new(folder), None, None));
    }
    assert_eq!(memory.last_folder(Some("c")), Some("/r/a".into()));
    assert_eq!(memory.last_filter(Some("c")).as_deref(), Some("txt"));
    assert_eq!(memory.recent_folders(), [PathBuf::from("/r/a")]);
    // Nothing storable under a new context adds no context.
    assert!(!memory.record(Some("d"), Path::new(""), None, None));
    assert!(!memory.encode().contains("\"d\""));
}

#[test]
fn a_version_1_document_is_read_by_its_own_grammar() {
    let stored = "pert-ui-file-dialog-memory 1\n\
                      default folder=\"/r\"\n\
                      context \"c\" filter=\"txt\"\n\
                      recent \"/r\"\n";
    let memory = FileDialogMemory::decode(stored).unwrap();
    assert_eq!(memory.last_folder(None), Some("/r".into()));
    assert_eq!(memory.last_filter(Some("c")).as_deref(), Some("txt"));
    assert_eq!(memory.recent_folders(), [PathBuf::from("/r")]);
    assert_eq!(memory.last_sort(), None);
    // It is written back as the current version, holding the same.
    let current = memory.encode();
    assert!(current.starts_with("pert-ui-file-dialog-memory 2\n"));
    assert_eq!(FileDialogMemory::decode(&current).unwrap(), memory);
    // Version 1 never had a sort line, so it is an unknown line there.
    assert!(matches!(
        FileDialogMemory::decode("pert-ui-file-dialog-memory 1\nsort size ascending\n"),
        Err(FileDialogMemoryError::Malformed(message)) if message.contains("unknown line `sort`")
    ));
    assert_eq!(
        FileDialogMemory::decode("pert-ui-file-dialog-memory 0\n"),
        Err(FileDialogMemoryError::UnsupportedVersion {
            found: 0,
            supported: 2
        })
    );
}

#[test]
fn a_sort_line_has_one_place_and_spelling() {
    let header = "pert-ui-file-dialog-memory 2\n";
    for (column, direction) in [
        (EntryColumn::Name, SortDirection::Descending),
        (EntryColumn::Size, SortDirection::Ascending),
        (EntryColumn::Modified, SortDirection::Descending),
    ] {
        let memory = FileDialogMemory::new();
        let sort = EntrySort::new(column, direction);
        assert!(memory.record(None, Path::new("/r"), None, Some(sort)));
        assert_eq!(memory.last_sort(), Some(sort));
        assert_eq!(FileDialogMemory::decode(&memory.encode()).unwrap(), memory);
    }
    for text in [
        "sort size\n",
        "sort size upward\n",
        "sort type ascending\n",
        "sort size ascending extra\n",
        "sort size ascending\nsort name ascending\n",
        "default folder=\"/r\"\nsort size ascending\n",
        "sort Size ascending\n",
    ] {
        assert!(
            matches!(
                FileDialogMemory::decode(&format!("{header}{text}")),
                Err(FileDialogMemoryError::Malformed(_))
            ),
            "{text:?}"
        );
    }
    // A session that leaves the sort alone keeps the remembered one.
    let memory = FileDialogMemory::new();
    let sort = EntrySort::new(EntryColumn::Size, SortDirection::Descending);
    assert!(memory.record(None, Path::new("/r"), None, Some(sort)));
    assert!(memory.record(Some("c"), Path::new("/s"), None, None));
    assert_eq!(memory.last_sort(), Some(sort));
}
