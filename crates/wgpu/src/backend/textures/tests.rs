use super::*;

// A resource whose content key the test chooses, so collisions are cheap.
#[derive(Clone, Debug, PartialEq)]
struct Fake {
    key: u64,
    size: u32,
    pixels: Vec<u8>,
}
impl Fake {
    pub(crate) fn new(key: u64, size: u32, fill: u8) -> Self {
        Self {
            key,
            size,
            pixels: vec![fill; (size * size) as usize],
        }
    }
}
impl Pixels for Fake {
    fn width(&self) -> u32 {
        self.size
    }
    fn height(&self) -> u32 {
        self.size
    }
    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn content_key(&self) -> u64 {
        self.key
    }
}

#[test]
fn equal_content_from_other_allocations_uploads_once_across_two_targets() -> Result<(), RenderError>
{
    let pool = Arc::new(Mutex::new(Pool::<Fake, usize>::default()));
    let uploads = std::cell::Cell::new(0usize);
    let mut upload = |_: &Fake| {
        let next = uploads.get() + 1;
        uploads.set(next);
        next
    };
    let target_a = bind_pool(&pool, &[Fake::new(1, 2, 7)], &mut upload)?;
    // A second target sharing the same pool binds equal content plus one new item.
    let target_b = bind_pool(
        &pool,
        &[Fake::new(1, 2, 7), Fake::new(2, 2, 9)],
        &mut upload,
    )?;
    assert_eq!(uploads.get(), 2);
    assert!(Arc::ptr_eq(&target_a[0], &target_b[0]));
    assert_eq!(target_b[1].gpu, 2);
    assert_eq!(pool.lock().expect("unpoisoned").live(), 2);

    // Dropping target A keeps the shared entry alive because target B holds it.
    drop(target_a);
    assert_eq!(pool.lock().expect("unpoisoned").live(), 2);

    // Dropping target B releases all unreferenced entries; the next bind prunes
    // them and uploads fresh content.
    drop(target_b);
    assert_eq!(pool.lock().expect("unpoisoned").live(), 0);
    let empty = bind_pool(&pool, &[], &mut upload)?;
    assert!(empty.is_empty());
    assert!(
        pool.lock().expect("unpoisoned").entries.is_empty(),
        "binding prunes dead entries"
    );
    let _target_c = bind_pool(&pool, &[Fake::new(1, 2, 7)], &mut upload)?;
    assert_eq!(uploads.get(), 3);
    Ok(())
}

#[test]
fn duplicate_items_in_one_table_upload_once() -> Result<(), RenderError> {
    let pool = Mutex::new(Pool::<Fake, usize>::default());
    let mut uploads = 0;
    let bound = bind_pool(&pool, &[Fake::new(9, 1, 4), Fake::new(9, 1, 4)], |_| {
        uploads += 1;
        uploads
    })?;
    assert_eq!(uploads, 1);
    assert!(Arc::ptr_eq(&bound[0], &bound[1]));
    assert_eq!(pool.lock().expect("unpoisoned").live(), 1);
    Ok(())
}

#[test]
fn colliding_keys_are_confirmed_by_equality() -> Result<(), RenderError> {
    let pool = Mutex::new(Pool::<Fake, ()>::default());
    let mut uploads = 0;
    let bound = bind_pool(&pool, &[Fake::new(5, 1, 1), Fake::new(5, 1, 2)], |_| {
        uploads += 1
    })?;
    assert_eq!(uploads, 2, "different content under one key uploads twice");
    assert!(!Arc::ptr_eq(&bound[0], &bound[1]));
    assert_eq!(bound[1].image.pixels, [2]);
    let again = bind_pool(
        &pool,
        &[Fake::new(5, 1, 2), Fake::new(5, 1, 1), Fake::new(5, 1, 3)],
        |_| uploads += 1,
    )?;
    assert_eq!(uploads, 3);
    assert!(Arc::ptr_eq(&again[0], &bound[1]));
    assert!(Arc::ptr_eq(&again[1], &bound[0]));
    assert_eq!(again[2].image.pixels, [3]);
    Ok(())
}

#[test]
fn upload_runs_outside_pool_lock_and_converges_on_concurrent_insert() -> Result<(), RenderError> {
    let pool = Mutex::new(Pool::<Fake, usize>::default());
    let mut race_entry: Option<Arc<Entry<Fake, usize>>> = None;
    let bound = bind_pool(&pool, &[Fake::new(7, 1, 3)], |image| {
        // The lock must not be held while uploading; simulate another thread
        // inserting the same resource concurrently before our commit.
        let mut guard = pool
            .try_lock()
            .expect("pool mutex must not be held during upload");
        race_entry = Some(guard.insert_or_get(image, 42).0);
        99
    })?;
    let race = race_entry.expect("upload closure ran");
    assert!(Arc::ptr_eq(&bound[0], &race));
    assert_eq!(bound[0].gpu, 42);
    assert_eq!(pool.lock().expect("unpoisoned").live(), 1);
    Ok(())
}

#[test]
fn poisoned_pool_returns_graphics_error() {
    let pool = Arc::new(Mutex::new(Pool::<Fake, ()>::default()));
    let poisoned = pool.clone();
    let _ = std::thread::spawn(move || {
        let _guard = poisoned.lock().expect("lock acquired");
        panic!("intentional poison");
    })
    .join();
    assert!(matches!(
        bind_pool(&pool, &[Fake::new(1, 1, 1)], |_| ()),
        Err(RenderError::Graphics(_))
    ));
}

#[test]
fn tables_beyond_the_texture_dimension_or_budget_are_typed_limits() {
    let kind = ResourceKind::Image;
    let table = [Fake::new(1, 4, 0), Fake::new(2, 4, 0)];
    assert_eq!(check_table(kind, 4, 32, &table), Ok(()));
    assert_eq!(
        check_table(kind, 3, 32, &table),
        Err(LimitError::ResourceExtent {
            kind,
            width: 4,
            height: 4,
            max: 3
        })
    );
    assert_eq!(
        check_table(kind, 4, 31, &table),
        Err(LimitError::SceneBudget { kind })
    );
}

#[test]
fn the_documented_budgets_hold() {
    assert_eq!(ResourceKind::Mask.scene_budget_bytes(), 64 << 20);
    assert_eq!(ResourceKind::Image.scene_budget_bytes(), 256 << 20);
    assert_eq!(MASKS.resource, ResourceKind::Mask);
    assert_eq!(IMAGES.resource, ResourceKind::Image);
}
