use super::*;
use crate::checkout::Whole;

fn figures(size: u64, frees: Option<u64>, build: u64) -> Figures {
    let by_class = if build > 0 { [(Class::Build, build)].into() } else { BTreeMap::new() };
    Figures { size, frees, by_class, ..Figures::default() }
}

fn checkout(path: &str, repository: &str) -> Checkout {
    Checkout {
        path: path.into(),
        repository: repository.into(),
        is_main: path == repository,
        ..Checkout::default()
    }
}

struct List {
    known: Vec<Checkout>,
    figures: HashMap<PathBuf, Figures>,
    folded: HashSet<Group>,
    reading: HashSet<PathBuf>,
}

impl List {
    fn new() -> Self {
        let mut known = vec![
            checkout("/w/app", "/w/app"),
            checkout("/x/app-a", "/w/app"),
            checkout("/x/app-b", "/w/app"),
            checkout("/w/lib", "/w/lib"),
        ];
        known[1].tab_groups = vec!["api".to_owned(), "api".to_owned(), "web".to_owned()];
        let figures = [
            ("/w/app", figures(100, Some(90), 0)),
            ("/x/app-a", figures(300, Some(250), 200)),
            ("/x/app-b", figures(50, Some(50), 0)),
            ("/w/lib", figures(10, Some(10), 5)),
        ];
        Self {
            known,
            figures: figures.into_iter().map(|(path, one)| (path.into(), one)).collect(),
            folded: HashSet::new(),
            reading: HashSet::new(),
        }
    }

    fn rows(&self, grouping: Grouping, filter: &str, sort: Sort) -> Vec<Row> {
        let shown = Shown {
            known: &self.known,
            figures: &self.figures,
            reading: &self.reading,
            grouping,
            folded: &self.folded,
            filter: &Filter::new(filter),
            sort,
            now: "2026-12-01T12:00:00Z".parse().unwrap(),
        };
        shown.rows()
    }
}

/// The groups' names with `>`, the checkouts' below them.
fn names(rows: &[Row]) -> Vec<String> {
    let name = |row: &Row| match row.id {
        Id::Group(_) => format!("> {}", row.name),
        Id::Checkout { .. } => row.name.clone(),
    };
    rows.iter().map(name).collect()
}

#[test]
fn a_repositorys_checkouts_lie_together_and_what_they_free_is_never_a_sum() {
    let mut list = List::new();
    let rows = list.rows(Grouping::Repository, "", Sort::default());
    assert_eq!(names(&rows), ["> app", "app-a", "app", "app-b", "> lib", "lib"]);
    let app = rows[0].figures.as_ref().unwrap();
    assert_eq!((app.size, app.frees), (450, None));
    assert_eq!(rows[4].figures.as_ref().unwrap().frees, Some(10), "one alone frees its own");
    assert_eq!(rows[0].count, 3);

    list.folded.insert(Group::Repository("/w/app".into()));
    list.reading.insert("/x/app-b".into());
    let rows = list.rows(Grouping::Repository, "", Sort::default());
    assert_eq!(names(&rows), ["> app", "> lib", "lib"]);
    assert!(rows[0].is_folded && rows[0].is_reading && !rows[1].is_reading);
}

#[test]
fn by_class_a_group_says_what_there_is_of_it() {
    let rows = List::new().rows(Grouping::Class, "", Sort::default());
    assert_eq!(names(&rows), ["> Build output", "app-a", "lib"]);
    assert_eq!(rows[0].summary.as_deref(), Some("Build output — 205 bytes in 2 checkouts"));
    assert_eq!(rows[0].figures, None);
}

#[test]
fn by_tab_group_a_checkout_is_in_each_of_its_own() {
    let rows = List::new().rows(Grouping::TabGroup, "", Sort::default());
    let expected = ["> api", "app-a", "> web", "app-a", "> In no tab group", "app", "app-b", "lib"];
    assert_eq!(names(&rows), expected);
    assert_ne!(rows[1].id, rows[3].id);
}

#[test]
fn the_order_goes_by_the_column_and_what_isnt_known_comes_last() {
    let mut list = List::new();
    list.figures.remove(Path::new("/w/lib"));
    let sorted =
        |by, is_ascending| names(&list.rows(Grouping::Flat, "", Sort { by, is_ascending }));
    assert_eq!(sorted(Column::Size, false), ["app-a", "app", "app-b", "lib"]);
    assert_eq!(sorted(Column::Size, true), ["app-b", "app", "app-a", "lib"]);
    assert_eq!(sorted(Column::Name, true), ["app", "app-a", "app-b", "lib"]);
    assert_eq!(sorted(Column::Name, false), ["lib", "app-b", "app-a", "app"]);
    assert_eq!(sorted(Column::Build, false), ["app-a", "app", "app-b", "lib"]);
    let found = list.rows(Grouping::Repository, "app-", Sort::default());
    assert_eq!(names(&found), ["> app", "app-a", "app-b"]);
}

#[test]
fn a_main_checkout_that_holds_its_worktrees_knows_what_all_free() {
    let (outer, inner) = (Path::new("/w/app"), Path::new("/w/app/.worktrees/a"));
    let mut main = figures(100, None, 0);
    main.whole = Some(Whole { size: 400, frees: Some(380), others: [inner.into()].into() });
    let mut all: HashMap<PathBuf, Figures> =
        [(outer.into(), main), (inner.into(), figures(300, Some(290), 0))].into();
    let one = together(&[outer, inner], &all).unwrap();
    assert_eq!((one.size, one.frees, one.is_partial), (400, Some(380), false));
    // One of them that lies elsewhere wasn't seen by that reading.
    let other = Path::new("/x/b");
    all.insert(other.into(), figures(1, Some(1), 0));
    let three = together(&[outer, inner, other], &all).unwrap();
    assert_eq!((three.size, three.frees), (401, None));
    all.remove(inner);
    let one = together(&[outer, inner], &all).unwrap();
    assert_eq!((one.size, one.frees, one.is_partial), (400, None, true));
    assert_eq!(together(&[Path::new("/none")], &all), None);
}

#[test]
fn the_groupings_come_round() {
    let mut grouping = Grouping::default();
    for _ in 0..4 {
        grouping = grouping.next();
    }
    assert_eq!(grouping, Grouping::Repository);
}
