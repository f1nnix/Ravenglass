//! Journeys by a guide.

use std::collections::BTreeSet;

use ravenglass_guide::{Changed, Guide, Lines, check};
use ravenglass_text::Doc;

use super::*;

/// What the command does with a guide before it comes here.
fn checked(s: &Shell, text: &str) -> Checked {
    let guide = Guide::parse(text).unwrap();
    let bytes = |f: &Files, p: &str| f.get(p).map(|t| t.clone().into_bytes());
    let doc = |p: &str| Arc::new(Doc::bare(bytes(&s.main, p).as_deref(), bytes(&s.disk, p).as_deref()));
    let paths: BTreeSet<&str> = s.main.keys().chain(s.disk.keys()).copied().filter(|p| s.main.get(p) != s.disk.get(p)).collect();
    let files: Vec<Changed> = paths.iter().map(|p| Changed { path: (*p).into(), doc: doc(p) }).collect();
    let seats: Vec<_> = guide.places.iter().map(|p| Ok(p.address.clone())).collect();
    let report = check(&guide, &seats, &files);
    assert_eq!(report.errors, []);
    let lines = guide.places.iter().filter(|p| p.address.lines.is_some()).map(|p| (p.address.path.clone(), Numbers::of(&doc(&p.address.path)))).collect();
    Checked { text: text.into(), seats: guide.places.iter().map(|p| Seated::from(&p.address)).collect(), lines, parts: report.parts, ..Checked::default() }
}

fn guide(s: &mut Shell, text: &str) {
    let g = checked(s, text);
    s.send(Event::SetGuide { guide: Box::new(g), quiet: false });
}

/// `a.rs` has ten lines more after its first one, and another last line.
fn some() -> Shell {
    let new = format!("one\n{}two\nthree\n{}last!\n", lines(1..11), lines(100..120));
    let old = format!("one\ntwo\nthree\n{}last\n", lines(100..120));
    Shell::reading(&[("a.rs", &old), ("b/one.rs", "1\n"), ("b/two.rs", "2\n"), ("z.rs", "z\n")], &[("a.rs", &new), ("b/one.rs", "1!\n"), ("b/two.rs", "2!\n"), ("z.rs", "z!\n")])
}

const TWO: &str = "# The change\n\nHow it goes.\n\n## First\n\nSee [here](a.rs:2-6).\n\n```changes\na.rs:2-6\nb/\n```\n\n## Second\n\n```changes\na.rs\n```\n";

/// The rows by blocks: a block is `0 First 5`, its files are under it.
fn rows(s: &Shell) -> Vec<String> {
    s.view().rows.iter().map(|r| {
        let sign = if r.read { " +" } else if r.again { " ?" } else { "" };
        match r.block {
            Some(b) if r.folder => format!("{b} {} {}{sign}", r.name, r.added),
            Some(_) => format!("  {}{} +{} -{}{sign}", r.path, if r.picked { " <" } else { "" }, r.added, r.removed),
            None => r.path.to_string(),
        }
    }).collect()
}

fn part(s: &Shell) -> (String, Option<u32>, u32, u32) {
    let o = s.view().open.expect("an open file");
    (o.path.to_string(), o.part, o.nth, o.count)
}

#[test]
fn a_guide_is_shown_and_the_list_goes_by_its_blocks() {
    let mut s = some();
    assert!(!s.view().by_blocks);
    guide(&mut s, TWO);
    let v = s.view();
    assert!(v.guiding && v.by_blocks && v.open.is_none());
    assert_eq!(v.guided.as_ref().unwrap().guide.title, "The change");
    assert_eq!(rows(&s), ["/", "0 First 9", "1 Second 7", "2  2"]);

    // On from the page: the first block, in the order of the guide.
    s.send(Event::StepFile { forward: true });
    assert_eq!(part(&s), ("a.rs".into(), Some(0), 1, 1));
    assert_eq!(rows(&s)[1..5], ["0 First 9", "  a.rs < +5 -0", "  b/one.rs +1 -1", "  b/two.rs +1 -1"]);
    // What is of another block is folded, and says whose it is.
    assert_eq!(s.view().open.unwrap().aside, [(1, 1), (2, 1)]);
    s.send(Event::StepFile { forward: false });
    assert!(s.view().guiding);
}

#[test]
fn steps_go_through_the_changes_of_a_block() {
    let mut s = some();
    guide(&mut s, TWO);
    let mut seen = vec![];
    for _ in 0..6 {
        s.step(true, 0, 5);
        let (path, p, nth, _) = part(&s);
        seen.push(format!("{path} {} {nth}", p.unwrap()));
    }
    assert_eq!(seen, ["a.rs 0 1", "b/one.rs 0 1", "b/two.rs 0 1", "a.rs 1 1", "a.rs 1 2", "z.rs 2 1"]);
    s.step(false, 0, 5);
    assert_eq!(part(&s), ("a.rs".into(), Some(1), 2, 2));
    assert_eq!(s.at().1, Some(2));
}

#[test]
fn a_part_is_read_without_the_rest_of_its_file() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    s.send(Event::ReadAndNext);
    assert_eq!(part(&s).0, "b/one.rs");
    s.send(Event::ReadAndNext);
    s.send(Event::ReadAndNext);
    // The block is done and leaves the list; the next has the rest of the file.
    assert_eq!(part(&s), ("a.rs".into(), Some(1), 1, 2));
    assert!(!s.view().open.unwrap().read);
    assert_eq!(rows(&s), ["/", "1 Second 7", "  a.rs < +6 -1", "2  2"]);
    s.send(Event::ShowRead(true));
    assert_eq!(rows(&s)[1], "0 First 0 +");
    // By files it isn't read yet.
    s.send(Event::ByFiles(true));
    assert_eq!(s.rows(), ["/", "b +", "b/one.rs +", "b/two.rs +", "a.rs", "z.rs"]);
    s.send(Event::ByFiles(false));
    s.send(Event::ReadAndNext);
    s.send(Event::ByFiles(true));
    assert!(s.rows().contains(&"a.rs +".to_string()), "both parts are the file");
    // Not read any more: only this part.
    s.send(Event::ByFiles(false));
    s.send(Event::SetRead { path: "a.rs".into(), part: Some(1), read: false });
    assert_eq!(s.view().blocks.iter().map(|b| b.unread).collect::<Vec<_>>(), [0, 1, 1]);
}

#[test]
fn a_block_is_marked_at_once() {
    let mut s = some();
    guide(&mut s, TWO);
    s.send(Event::SetFolderRead { path: "/0".into(), read: true });
    assert_eq!(s.view().blocks.iter().map(|b| (b.files, b.left)).collect::<Vec<_>>(), [(3, 0), (1, 7), (1, 2)]);
    s.send(Event::SetFolderRead { path: "/0".into(), read: false });
    assert_eq!(s.view().blocks[0].left, 9);
}

#[test]
fn the_guide_goes_along_with_the_code() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    s.send(Event::ReadAndNext);
    // Two lines come before the lines of the first block.
    let new = s.disk["a.rs"].replace("one\n", "one\nnew\nnew too\n");
    s.write("a.rs", Some(&new));
    let v = s.view();
    // What was read is the same; what came is in the block that has the file.
    assert_eq!(v.blocks.iter().map(|b| (b.unread, b.is_other)).collect::<Vec<_>>(), [(2, false), (1, true), (1, false)]);
    s.send(Event::FollowLink(0));
    assert_eq!(s.at().2, Target::Line { old: false, line: 3, start: 0, len: 0, to: 8 });
    // A line of it is another now: to be read again.
    let new = new.replace("line 3\n", "line three\n");
    s.write("a.rs", Some(&new));
    let v = s.view();
    assert_eq!((v.blocks[0].unread, v.blocks[0].is_other), (3, true));
}

#[test]
fn another_guide_keeps_what_was_read() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    s.send(Event::ReadAndNext);
    let (path, ..) = part(&s);
    guide(&mut s, "## Only\n```changes\na.rs:2-4\n```\n## Rest\n```changes\na.rs:5-12\na.rs\nb/\nz.rs\n```\n");
    // The reader stays where they are, and is told.
    assert_eq!(part(&s).0, path);
    assert_eq!(s.view().toast.unwrap().1, Toast::Guided);
    assert_eq!(s.view().blocks.iter().map(|b| b.unread).collect::<Vec<_>>(), [0, 4, 0]);
    s.send(Event::ClearGuide);
    let v = s.view();
    assert!(v.guided.is_none() && !v.by_blocks);
    assert_eq!(s.rows(), ["b", "b/one.rs", "b/two.rs", "a.rs", "z.rs"]);
}

#[test]
fn a_guide_is_there_again_when_the_review_is() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    s.send(Event::ReadAndNext);
    s.wake();
    let kept = s.kept.clone();
    let mut next = some_kept(&s, kept);
    next.send(Event::Open { path: "/r".into(), range: None });
    let v = next.view();
    assert!(v.guided.is_some() && v.by_blocks);
    assert_eq!(part(&next), ("b/one.rs".into(), Some(0), 1, 1));
    assert_eq!(v.blocks[0].unread, 2);
    // Another comparison has none.
    next.send(Event::SetRange(Range { from: Point::Head, to: Point::Now }));
    assert!(next.view().guided.is_none());
    next.send(Event::SetRange(Range { from: Point::Fork, to: Point::Now }));
    assert!(next.view().guided.is_some());
}

fn some_kept(s: &Shell, kept: BTreeMap<String, String>) -> Shell {
    let mut n = Shell::new(&[], &[]);
    (n.main, n.head, n.disk, n.kept) = (s.main.clone(), s.head.clone(), s.disk.clone(), kept);
    n
}

#[test]
fn a_place_of_another_block_is_shown_in_that_block() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    s.send(Event::GoTo { path: "a.rs".into(), folder: false, lines: Some(Lines { old: false, from: 8, to: 10 }) });
    assert_eq!(part(&s).1, Some(1));
    assert_eq!(s.at().2, Target::Line { old: false, line: 8, start: 0, len: 0, to: 10 });
    s.send(Event::Back);
    assert_eq!(part(&s).1, Some(0));
    // A file nobody changed has no part.
    s.disk.insert("c.rs", "c\n".into());
    s.main.insert("c.rs", "c\n".into());
    s.send(Event::Refresh);
    s.send(Event::Select("c.rs".into()));
    assert_eq!(part(&s), ("c.rs".into(), None, 0, 0));
    s.step(true, 0, 1);
    assert_eq!(part(&s), ("a.rs".into(), Some(0), 1, 1));
    s.send(Event::GoTo { path: "b".into(), folder: true, lines: None });
    assert_eq!(part(&s).0, "b/one.rs");
}

#[test]
fn what_is_folded_with_another_block_is_opened_when_somebody_goes_there() {
    let mut s = some();
    guide(&mut s, TWO);
    s.step(true, 0, 5);
    assert_eq!(s.view().open.unwrap().aside.len(), 2);
    // Between the two changes of the other block: nobody changed it.
    s.send(Event::GoTo { path: "a.rs".into(), folder: false, lines: Some(Lines { old: false, from: 20, to: 21 }) });
    let o = s.view().open.unwrap();
    assert_eq!((o.part, o.aside.len()), (Some(0), 0));
    s.send(Event::SelectPart { path: "a.rs".into(), part: 1 });
    assert_eq!(s.view().open.unwrap().aside, [(0, 0)]);
    s.send(Event::OpenAside { from: 0, to: 0 });
    assert_eq!(s.view().open.unwrap().aside, []);
}

const REMARKED: &str = "# R\n\n```remark problem a.rs:2-3\nThis is [slow](b/one.rs).\n```\n\n## First\n\n```remark note z.rs\nThe whole file.\n```\n\n```changes\na.rs\nb/\nz.rs\n```\n";

#[test]
fn a_remark_stands_in_the_code_and_goes_when_it_is_dismissed() {
    let mut s = some();
    guide(&mut s, REMARKED);
    s.send(Event::Select("a.rs".into()));
    let t = s.view().open.unwrap().threads;
    assert_eq!((t.len(), t[0].line, t[0].old, t[0].is_unfolded, t[0].of_file), (1, 2, false, true, false));
    assert!(t[0].remark.is_some());
    let id = t[0].id.clone();
    s.send(Event::ToggleThread(id.clone()));
    assert!(!s.view().open.unwrap().threads[0].is_unfolded);
    s.send(Event::Dismiss(id));
    assert!(s.view().open.unwrap().threads.is_empty());
    s.send(Event::Select("z.rs".into()));
    assert!(s.view().open.unwrap().threads[0].of_file);
    // The same guide once more: it stays away.
    guide(&mut s, REMARKED);
    s.send(Event::Select("a.rs".into()));
    assert!(s.view().open.unwrap().threads.is_empty());
}

#[test]
fn thousands_of_files_are_sorted_at_once() {
    // This shell answers each question within the one before.
    std::thread::Builder::new().stack_size(1 << 30).spawn(thousands).unwrap().join().unwrap();
}

fn thousands() {
    let names: Vec<&'static str> = (0..3000).map(|i| &*Box::leak(format!("src/{}/f{i}.rs", i / 50).into_boxed_str())).collect();
    let old: Vec<_> = names.iter().map(|n| (*n, "a\n")).collect();
    let new: Vec<_> = names.iter().map(|n| (*n, "b\n")).collect();
    let mut s = Shell::reading(&old, &new);
    let text: String = (0..60).map(|i| format!("## Block {i}\n```changes\nsrc/{i}/\n```\n")).collect();
    let g = checked(&s, &text);
    let start = std::time::Instant::now();
    s.send(Event::SetGuide { guide: Box::new(g), quiet: false });
    let set = start.elapsed();
    let start = std::time::Instant::now();
    s.send(Event::ReadAndNext);
    s.view();
    let next = start.elapsed();
    println!("set {set:?}, next {next:?}");
    assert_eq!(s.view().blocks.len(), 61);
    assert!(next.as_millis() < 60, "{next:?}");
}

fn left(s: &Shell) -> Vec<u32> {
    s.view().blocks.iter().map(|b| b.left).collect()
}

#[test]
fn to_have_read_one_of_three_alike_is_not_to_have_read_the_others() {
    let mut s = Shell::reading(&[("a.rs", "a\nb\nc\nd\n")], &[("a.rs", "a\n}\nb\n}\nc\n}\nd\n")]);
    guide(&mut s, "## A\n```changes\na.rs:2\n```\n## B\n```changes\na.rs:4\n```\n## C\n```changes\na.rs:6\n```\n");
    for (block, then) in [(1, [1, 0, 1, 0]), (2, [1, 0, 0, 0]), (0, [0, 0, 0, 0])] {
        s.send(Event::SetRead { path: "a.rs".into(), part: Some(block), read: true });
        assert_eq!(left(&s), then);
    }
    assert_eq!(s.view().read, 1);
}

#[test]
fn the_page_leads_to_the_code_of_a_block() {
    let mut s = some();
    guide(&mut s, TWO);
    assert!(s.view().guiding);
    s.send(Event::SelectPart { path: "/0".into(), part: 0 });
    assert_eq!((s.view().guiding, part(&s).0, part(&s).1), (false, "a.rs".into(), Some(0)));
    s.send(Event::SetRead { path: "a.rs".into(), part: Some(0), read: true });
    s.send(Event::Select("/".into()));
    s.send(Event::SelectPart { path: "/0".into(), part: 0 });
    assert_eq!(part(&s).0, "b/one.rs");
    // When all is read, to its beginning.
    s.send(Event::SetFolderRead { path: "/0".into(), read: true });
    s.send(Event::SelectPart { path: "/0".into(), part: 0 });
    assert_eq!(part(&s).0, "a.rs");
}

/// Whether the guide is alone, or beside a file, and which.
fn stands(s: &Shell) -> (bool, bool, String) {
    let v = s.view();
    (v.guiding, v.beside, v.open.map(|o| o.path.to_string()).unwrap_or_default())
}

#[test]
fn the_guide_stays_beside_the_code_its_links_lead_to() {
    let mut s = some();
    guide(&mut s, TWO);
    s.send(Event::FollowLink(0));
    assert_eq!(stands(&s), (false, true, "a.rs".into()));
    assert!(matches!(s.view().reveal.target, Target::Line { line: 1, to: 6, .. }));
    // It stays, wherever the reader goes from there.
    s.send(Event::Select("z.rs".into()));
    s.send(Event::StepFile { forward: false });
    s.send(Event::StepFile { forward: false });
    assert_eq!(stands(&s), (false, true, "b/two.rs".into()));
    // Before the first file is the guide, and it is here.
    for _ in 0..4 {
        s.send(Event::StepFile { forward: false });
    }
    assert_eq!((stands(&s), part(&s).1), ((false, true, "a.rs".into()), Some(0)));
    // Till it is put away, or is to be seen alone.
    s.send(Event::Beside(false));
    assert_eq!(stands(&s), (false, false, "a.rs".into()));
    s.send(Event::Beside(true));
    assert_eq!(stands(&s), (false, true, "a.rs".into()));
    s.send(Event::Select("/".into()));
    assert_eq!(stands(&s), (true, false, String::new()));
    // To go on from the page is no link: the code has all the room.
    s.send(Event::StepFile { forward: true });
    assert_eq!(stands(&s), (false, false, "a.rs".into()));
}

#[test]
fn the_way_back_has_the_guide_as_it_stood() {
    let mut s = some();
    guide(&mut s, TWO);
    s.send(Event::SelectPart { path: "/0".into(), part: 0 });
    assert_eq!(stands(&s), (false, true, "a.rs".into()));
    s.send(Event::Select("z.rs".into()));
    s.send(Event::Back);
    assert_eq!(stands(&s), (false, true, "a.rs".into()));
    s.send(Event::Back);
    assert_eq!(stands(&s), (true, false, String::new()));
    s.send(Event::Forward);
    assert_eq!(stands(&s), (false, true, "a.rs".into()));
    // Who put it away doesn't get it again by going back in the code.
    s.send(Event::Select("z.rs".into()));
    s.send(Event::Beside(false));
    s.send(Event::Back);
    assert_eq!(stands(&s), (false, false, "a.rs".into()));
}

#[test]
fn a_link_in_the_code_brings_no_guide_and_no_guide_stays_without_one() {
    let mut s = some();
    guide(&mut s, TWO);
    s.send(Event::StepFile { forward: true });
    s.send(Event::FollowLink(0));
    assert_eq!(stands(&s), (false, false, "a.rs".into()));
    s.send(Event::Beside(true));
    s.send(Event::ClearGuide);
    assert_eq!(stands(&s), (false, false, "a.rs".into()));
    s.send(Event::Beside(true));
    assert!(!s.view().beside);
    // The next one comes with its page, as the first did.
    guide(&mut s, TWO);
    assert_eq!(stands(&s), (true, false, String::new()));
}

#[test]
fn who_writes_is_not_led_away() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n"), ("b.rs", "1\n")], &[("a.rs", "1\ntwo\n3\n"), ("b.rs", "2\n")]);
    s.send(Event::Comment { old: false, line: 1 });
    s.send(Event::TypeComment("half a sent".into()));
    let to = || Event::GoTo { path: "b.rs".into(), folder: false, lines: Some(Lines { old: false, from: 0, to: 1 }) };
    s.send(to());
    assert_eq!((s.comment().map(|c| c.text), part(&s).0, s.view().is_writing), (Some("half a sent".into()), "a.rs".into(), true));
    s.send(Event::CloseComment);
    s.send(to());
    assert_eq!((part(&s).0, s.view().is_writing), ("b.rs".into(), false));
    // Nor is somebody who types elsewhere: the guide is there without its page.
    let g = checked(&s, "## A\n```changes\na.rs\nb.rs\n```\n");
    s.send(Event::SetGuide { guide: Box::new(g), quiet: true });
    assert_eq!((s.view().guided.is_some(), s.view().guiding, part(&s).0), (true, false, "b.rs".into()));
}

#[test]
fn the_same_words_twice_are_two_remarks() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n4\n5\n6\n")], &[("a.rs", "1\ntwo\n3\n4\nfive\n6\n")]);
    guide(&mut s, "# T\n```remark problem a.rs:2\nThe error is dropped.\n```\n```remark problem a.rs:5\nThe error is dropped.\n```\n## A\n```changes\na.rs\n```\n");
    s.send(Event::Select("a.rs".into()));
    let there = |s: &Shell| s.view().open.unwrap().threads.iter().map(|t| (t.id.clone(), t.line)).collect::<Vec<_>>();
    let second = there(&s)[1].0.clone();
    s.send(Event::Discuss(second.clone()));
    assert_eq!(s.comment().map(|c| c.line), Some(4));
    s.send(Event::CloseComment);
    s.send(Event::Dismiss(second));
    assert_eq!(there(&s).iter().map(|t| t.1).collect::<Vec<_>>(), [1]);
}

#[test]
fn a_block_is_marked_before_its_texts_are_here() {
    let mut s = Shell::new(&[("a.rs", "a\n"), ("b.rs", "a\n"), ("c.rs", "a\n")], &[("a.rs", "b\n"), ("b.rs", "b\n"), ("c.rs", "b\n")]);
    s.hold = true;
    s.send(Event::Open { path: "/r".into(), range: None });
    s.send(Event::Begin);
    guide(&mut s, "## A\n```changes\na.rs\nb.rs\n```\n## B\n```changes\nc.rs\n```\n");
    s.send(Event::SetFolderRead { path: "/0".into(), read: true });
    s.send(Event::SetFolderRead { path: "/1".into(), read: true });
    s.send(Event::SetFolderRead { path: "/1".into(), read: false });
    s.release();
    assert_eq!((s.view().read, left(&s)), (2, vec![0, 2, 0]));
}

#[test]
fn a_guide_that_comes_again_finds_what_was_read() {
    let mut s = Shell::reading(&[("a.rs", "one\ntwo\nthree\n"), ("z.rs", "1\n")], &[("a.rs", "one\nA\ntwo\nB\nthree\n"), ("z.rs", "2\n")]);
    let g = "## A\n```changes\na.rs:2\n```\n```remark note a.rs:2\nWell.\n```\n## B\n```changes\na.rs:4\nz.rs\n```\n";
    guide(&mut s, g);
    s.send(Event::SetRead { path: "a.rs".into(), part: Some(0), read: true });
    s.send(Event::SelectPart { path: "a.rs".into(), part: 0 });
    let id = s.view().open.unwrap().threads[0].id.clone();
    s.send(Event::Dismiss(id));
    let was = left(&s);
    s.send(Event::ClearGuide);
    assert_eq!(s.view().read, 0);
    guide(&mut s, g);
    assert_eq!(left(&s), was);
    s.send(Event::SelectPart { path: "a.rs".into(), part: 0 });
    assert_eq!(s.view().open.unwrap().threads.len(), 0);
}

#[test]
fn a_remark_stays_on_the_screen_when_the_end_goes() {
    let mut s = Shell::reading(&[("a.rs", "a\nb\n")], &[("a.rs", "a\nb\nc\nd\n")]);
    guide(&mut s, "# T\n```remark problem a.rs:4\nWhy?\n```\n## A\n```changes\na.rs\n```\n");
    s.send(Event::Select("a.rs".into()));
    let there = |s: &Shell| s.view().open.unwrap().threads.iter().map(|t| (t.line, t.old, t.moved)).collect::<Vec<_>>();
    assert_eq!(there(&s), [(3, false, false)]);
    s.write("a.rs", Some("a\nb\nc\n"));
    assert_eq!(there(&s), [(2, false, true)]);
}

#[test]
fn a_guide_from_the_other_window_comes_with_what_was_read() {
    let range = Range::new(Point::Branch("refs/remotes/origin/main".into()), Point::Now);
    let begin = |kept: BTreeMap<String, String>| {
        let mut s = Shell::new(&[("a.rs", "a\nx\nb\n")], &[("a.rs", "b\nx\nc\n")]);
        s.kept = kept;
        let request = crate::Request { address: "https://g.test".into(), project: "shop/web".into(), number: 1, is_open: true, ..crate::Request::default() };
        let mut saved = saved::Saved { root: "/r".into(), request: Some(request), ..saved::Saved::default() };
        saved.put(saved::Review::new(Some("fix".into()), range.clone()));
        s.kept.insert("/r".into(), serde_json::to_string(&saved).unwrap());
        s.send(Event::Open { path: "/r".into(), range: None });
        s
    };
    let mut other = begin(BTreeMap::new());
    guide(&mut other, "# The guide\n## A\n```changes\na.rs:1\n```\n## B\n```changes\na.rs:3\n```\n");
    other.send(Event::SetRead { path: "a.rs".into(), part: Some(0), read: true });
    other.wake();
    let mut s = begin(BTreeMap::new());
    s.kept.extend(other.kept.iter().filter(|(k, _)| k.contains("g.test")).map(|(k, v)| (k.clone(), v.clone())));
    s.send(Event::CatchUp);
    assert_eq!((s.view().guided.is_some(), left(&s)), (true, left(&other)));
    // A later one takes the place of the one that is here.
    guide(&mut other, "# A better one\n## All\n```changes\na.rs\n```\n");
    other.wake();
    s.kept.extend(other.kept.iter().filter(|(k, _)| k.contains("g.test")).map(|(k, v)| (k.clone(), v.clone())));
    s.send(Event::CatchUp);
    assert_eq!(s.view().guided.unwrap().guide.title, "A better one");
}

#[test]
fn lines_that_were_deleted_are_not_written_as_others() {
    let mut s = Shell::reading(&[("a.rs", "a\n")], &[("a.rs", "a\nbad one\nbad two\ngood one\ngood two\n")]);
    guide(&mut s, "# T\n```remark problem a.rs:2-3\nThese are bad.\n```\n## A\n```changes\na.rs:4-5\na.rs\n```\n");
    s.write("a.rs", Some("a\ngood one\ngood two\n"));
    let doc = Arc::new(Doc::bare(Some(b"a\n"), Some(s.disk["a.rs"].as_bytes())));
    let text = s.view().guided.unwrap().text_now(|_| Some(doc.clone()));
    assert!(text.contains("remark problem a.rs:gone\n") && text.contains("```changes\na.rs:2-3\na.rs\n"), "{text}");
}
