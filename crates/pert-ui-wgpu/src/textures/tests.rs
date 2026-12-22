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
fn equal_content_from_other_allocations_uploads_once_across_bindings() {
    let mut pool = Pool::<Fake, usize>::default();
    let mut uploads = 0;
    let mut upload = |_: &Fake| {
        uploads += 1;
        uploads
    };
    let first = pool.bind(&[Fake::new(1, 2, 7)], &mut upload);
    // Another renderer, scene or window binds equal content.
    let second = pool.bind(&[Fake::new(1, 2, 7), Fake::new(2, 2, 9)], &mut upload);
    assert_eq!(uploads, 2);
    assert!(Rc::ptr_eq(&first[0], &second[0]));
    assert_eq!(second[1].gpu, 2);
    assert_eq!(pool.live(), 2);
}

#[test]
fn colliding_keys_are_confirmed_by_equality() {
    let mut pool = Pool::<Fake, ()>::default();
    let mut uploads = 0;
    let bound = pool.bind(&[Fake::new(5, 1, 1), Fake::new(5, 1, 2)], |_| uploads += 1);
    assert_eq!(uploads, 2, "different content under one key uploads twice");
    assert!(!Rc::ptr_eq(&bound[0], &bound[1]));
    assert_eq!(bound[1].image.pixels, [2]);
}

#[test]
fn content_no_binding_holds_is_released_and_uploaded_again() {
    let mut pool = Pool::<Fake, ()>::default();
    let mut uploads = 0;
    let bound = pool.bind(&[Fake::new(1, 1, 1)], |_| uploads += 1);
    drop(bound);
    assert_eq!(pool.live(), 0);
    let empty = pool.bind(&[], |_| uploads += 1);
    assert!(empty.is_empty());
    assert!(pool.entries.is_empty(), "binding prunes dead entries");
    let _bound = pool.bind(&[Fake::new(1, 1, 1)], |_| uploads += 1);
    assert_eq!(uploads, 2);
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
