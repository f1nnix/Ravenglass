//! What each language defines, and where a click goes.

use crate::define::Parsed;
use crate::*;

fn asked(lang: Lang, text: &str, at: usize) -> Option<Use> {
    look(lang, text, &Syntax::of(lang, text), at)
}

/// Everything that is defined in a text but the names of functions:
/// `function Order.pay`, with `~` if it is only promised.
fn said(lang: Lang, text: &str) -> String {
    all(lang, text).iter().filter(|(d, _)| d.kind != Kind::Local).map(|(d, name)| {
        let kind = format!("{:?}", d.kind).to_lowercase();
        format!("{}{kind} {}{name}", if d.has_body { "" } else { "~" }, d.within.as_ref().map(|w| format!("{w}.")).unwrap_or_default())
    }).collect::<Vec<_>>().join(", ")
}

/// The names of functions.
fn locals(lang: Lang, text: &str) -> String {
    all(lang, text).into_iter().filter(|(d, _)| d.kind == Kind::Local).map(|(_, name)| name).collect::<Vec<_>>().join(" ")
}

fn all(lang: Lang, text: &str) -> Vec<(Definition, String)> {
    let file = Parsed::new(lang, text);
    let mut names: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    let mut found: Vec<_> = names.iter().flat_map(|n| file.definitions(n)).map(|d| { let name = text[d.start..d.end].to_string(); (d, name) }).collect();
    found.sort_by_key(|(d, _)| d.start);
    // What is seen from other files is never passed over before parsing.
    for (d, name) in found.iter().filter(|(d, _)| d.kind != Kind::Local) {
        assert!(plain::may_be_defined(lang, text.as_bytes(), &(d.start..d.end)), "{name} in {:?} would be passed over", text[..d.end].lines().last());
    }
    found
}

/// Where a click at `‸` in the first file leads: `file:line name`; several
/// if none is the one that is meant.
fn goes(files: &[(&str, &str)]) -> Vec<String> {
    let (here, marked) = files[0];
    let at = marked.find('‸').expect("a mark");
    let text = marked.replace('‸', "");
    let lang = Lang::of(here, "").unwrap();
    let u = asked(lang, &text, at).expect("a name");
    let line = |t: &str, at: usize| t[..at].matches('\n').count() + 1;
    if let Some(d) = &u.local {
        return vec![format!("{here}:{} {}", line(&text, d.start), &text[d.start..d.end])];
    }
    let texts: Vec<(&str, String)> = files.iter().map(|(p, t)| (*p, t.replace('‸', ""))).collect();
    let mut found = Vec::new();
    for (p, t) in &texts {
        let l = Lang::of(p, "").unwrap();
        if l.family() == lang.family() && may_define(l, t.as_bytes(), &u.name) {
            found.extend(definitions(l, t, &u.name).into_iter().filter(|d| d.kind != Kind::Local).map(|d| (*p, t, d)));
        }
    }
    let ranks = rank(&u, here, &found.iter().map(|(p, _, d)| (*p, d)).collect::<Vec<_>>());
    let best = ranks.iter().max().copied().unwrap_or(0);
    let mut out: Vec<_> = ranks.iter().zip(&found).filter(|(r, _)| **r > best - CLEAR).collect();
    out.sort_by_key(|(r, _)| -**r);
    out.into_iter().map(|(_, (p, t, d))| format!("{p}:{} {}", line(t, d.start), &t[d.start..d.end])).collect()
}

const RUST: &str = r#"
use crate::place::{self, copy as copied};
mod inner { pub fn deep() {} }
pub struct Order<'a, T: Pay> { pub total: u32, name: &'a T }
enum Kind { One, Two(u32), Three { x: u32 } }
const MOST: usize = 1;
trait Pay { type Item; fn pay(&self, by: u32) -> bool; fn both(&self) {} }
impl<'a, T> Pay for Order<'a, T> where T: Pay { fn pay(&self, by: u32) -> bool {
  let rest = by; let (a, mut b) = (1, 2); let Kind::Two(n) = k else { return };
  if let Some(ref z) = q && let Some(v) = w { z; }
  for (i, item) in list { item; }
  match k { Kind::Three { x } => x, Kind::Three { x: y } => y, other @ Kind::One => other, None => 1 };
  list.map(|one, &two| one + two);
  fn local() {}
  true } }
macro_rules! say { ($a:expr) => { $a } }
bitflags! { pub struct Flags: u32 { const A = 1; } }
"#;

#[test]
fn rust() {
    assert_eq!(said(Lang::Rust, RUST), "module inner, function inner.deep, type Order, field Order.total, field Order.name, type Kind, case Kind.One, case Kind.Two, case Kind.Three, field Kind.x, value MOST, type Pay, ~type Pay.Item, ~function Pay.pay, function Pay.both, function Order.pay, macro say, type Flags, value A");
    assert_eq!(locals(Lang::Rust, RUST), "T by T by rest a b n z v i item x y other one two local");
}

const SWIFT: &str = r#"
struct Order: Codable {
    let total: Int
    static let empty = Order(total: 0)
    init(total: Int) { self.total = total }
    func pay(by card: Card, _ n: Int = 1) -> Bool {
        guard let x = card.limit, var y = card.next else { return false }
        if case let .some(z) = x { print(z) }
        for item in items where item > 0 { use(item) }
        items.map { (one: Int, two) -> Int in one }
        do { try go() } catch let e as Bad { print(e) }
        switch x { case .a(let w): print(w); case let .b(v, u): break }
        return true
    }
    enum Kind { case one, two(Int); case three = "x" }
    typealias Money = Int
    var area: Int { get { 1 } set(newer) { print(newer) } }
}
extension Order.Kind: Equatable { func again() {} }
protocol Payable { associatedtype Item; func pay(by c: Card) -> Bool; var total: Int { get } }
let global = 1
func free<T>(_ t: T) {}
"#;

#[test]
fn swift() {
    assert_eq!(said(Lang::Swift, SWIFT), "type Order, field Order.total, field Order.empty, function Order.pay, type Order.Kind, case Kind.one, case Kind.two, case Kind.three, type Order.Money, field Order.area, function Kind.again, type Payable, type Payable.Item, ~function Payable.pay, ~field Payable.total, value global, function free");
    assert_eq!(locals(Lang::Swift, SWIFT), "total card n x y z item one two e w v u newer c T t");
}

const SCRIPT: &str = r#"
import { Order, Kind as K } from "./orders";
export const MOST = 1, other = () => 1;
export default function main(a: number, { b, c: d, ...rest }: P, [e, f = 1]: Q, g = 2, h?: string) {
  const { x, y: { z } } = a;
  for (const i of a) i; for (let j = 0; j < 1; j++) j;
  try {} catch (err) { err }
  const go = (one, two) => one; const single = s => s;
  return <Shop name={x}>{b}</Shop>;
}
class Till<T> extends Base {
  count = 0; static #secret = 1; readonly go = () => 1;
  constructor(private till: Till, public open = 1) { super(); this.made = 1; }
  pay(by: string): boolean { this.made = 2; return true; }
}
interface Pay { total: number; pay(by: string): boolean }
type Shape = { width: number };
enum Size { Small, Big = 2 }
namespace Shops { export const inner = 1; }
const obj = { key: 1, method() {}, arrow: () => 1 };
call({ given: 1, done: () => 1 });
exports.bar = function() {}; Till.prototype.baz = function () {};
"#;

#[test]
fn typescript_and_javascript() {
    assert_eq!(said(Lang::Tsx, SCRIPT), "value MOST, function other, function main, type Till, field Till.count, field Till.secret, field Till.go, function Till.constructor, field Till.till, field Till.open, field Till.made, function Till.pay, type Pay, field Pay.total, ~function Pay.pay, type Shape, field Shape.width, type Size, case Size.Small, case Size.Big, module Shops, value Shops.inner, value obj, field obj.key, function obj.method, function obj.arrow, function done, function bar, function baz");
    assert_eq!(locals(Lang::Tsx, SCRIPT), "a b d rest e f g h x z i j err go one two single s T by by");
    assert_eq!(said(Lang::JavaScript, "class A { b = 1; #c = 2; d() {} }\nfunction e({ f }, g) {}\n"), "type A, field A.b, field A.c, function A.d, function e");
    assert_eq!(locals(Lang::JavaScript, "class A { b = 1; #c = 2; d() {} }\nfunction e({ f }, g) {}\n"), "f g");
}

const PYTHON: &str = r#"
from shop.orders import Order as O, Kind
MOST = 1
A, B = 1, 2
class Shop(Base):
    count: int = 0
    def __init__(self, till, *args, size=1, other: int = 2, **more):
        self.till = till
        self.a, self.b = 1, 2
        rest = till
        rest = 2
        for i, x in enumerate(args): print(i)
        with open("a") as f, go(): f.read()
        try: pass
        except Bad as e: raise e
        y = [z for z in more if z]
        l = lambda q, r=1: q + r
        match x:
            case Point(px, py): print(px)
            case [first, *others]: print(first)
    def later(self): self.till = 2
async def free(): pass
type Money = int
"#;

#[test]
fn python() {
    assert_eq!(said(Lang::Python, PYTHON), "value MOST, value A, value B, type Shop, field Shop.count, function Shop.__init__, field Shop.till, field Shop.a, field Shop.b, function Shop.later, function free, type Money");
    assert_eq!(locals(Lang::Python, PYTHON), "self till args size other more rest i x f e y z l q r px py first others self");
}

const GO: &str = r#"package shop
const Most = 1
const ( A = iota; B )
type Order struct { Total int; a, b string; Base }
type Pay interface { Pay(by string) bool }
type Money = int
func (o *Order[T]) Pay(by string, n ...int) (ok bool) {
  rest := by; a, b := 1, 2; var c = 3
  for i, x := range all { fmt.Println(i, x) }
  if v, err := go(); err != nil {}
  f := func(q int) int { return q }
  switch t := x.(type) { case int: t }
  select { case m := <-ch: m }
  return true
}
func Free[T any](a, b T) {}
"#;

#[test]
fn go() {
    assert_eq!(said(Lang::Go, GO), "value Most, value A, value B, type Order, field Order.Total, field Order.a, field Order.b, type Pay, ~function Pay.Pay, type Money, function Order.Pay, function Free");
    assert_eq!(locals(Lang::Go, GO), "by o by n ok rest a b c i x v err f q t m T a b");
}

const JAVA: &str = r#"
@interface Mark { int value(); }
public class Order<T> extends Base {
  private int total = 0, rest; static final int MOST = 1;
  public Order(int total) { this.total = total; }
  public boolean pay(String by, int... more) {
    int left = 1; for (int i = 0; i < 1; i++) {} for (Item x : all) {}
    try (Reader r = open()) {} catch (Bad | Worse e) {}
    all.map(a -> a); all.map((b, c) -> b);
    if (o instanceof Item it) {} return true; }
  enum Kind { ONE, TWO(1) { void in() {} } }
  record Point(int x, int y) {}
  interface Inner { boolean go(); }
}
"#;

#[test]
fn java_and_kotlin() {
    assert_eq!(said(Lang::Java, JAVA), "type Mark, function Mark.value, type Order, field Order.total, field Order.rest, field Order.MOST, function Order.pay, type Order.Kind, case Kind.ONE, case Kind.TWO, function Kind.in, type Order.Point, field Point.x, field Point.y, type Order.Inner, ~function Inner.go");
    assert_eq!(locals(Lang::Java, JAVA), "T total by more left i x r e a b c it");
    let kotlin = "const val MOST = 1\nclass Order<T>(val total: Int) : Base() {\n  var rest: Int = 0\n  fun pay(by: String): Boolean {\n    val left = by\n    for ((k, v) in map) {}\n    all.map { one, two -> one }\n    try {} catch (e: Bad) {}\n    return true\n  }\n}\nenum class Kind { ONE, TWO(1) }\nobject Shop { }\ntypealias Money = Int\nfun String.shout(): String = this\n";
    assert_eq!(said(Lang::Kotlin, kotlin), "value MOST, type Order, field Order.total, field Order.rest, function Order.pay, type Kind, case Kind.ONE, case Kind.TWO, type Shop, type Money, function String.shout");
    assert_eq!(locals(Lang::Kotlin, kotlin), "T by left k v one two e");
}

const CPP: &str = r#"
#define MOST 1
#define TWICE(x) ((x) * 2)
typedef struct { int x; } point_t;
typedef int (*callback)(int);
extern int outside(const char *by);
struct order *use(struct order *o) { return o; }
namespace shop {
template <typename T, int N> class Order : public Base { public:
  Order(int t) : total(t) {} ~Order(); int total = 0; int (*go)(int a);
  bool pay(const std::string &by) const; void in() { int q = 1; }
  using Money = int; enum class Kind { One, Two };
};
}
bool shop::Order::pay(const std::string &by) const { auto left = by; for (auto &x : all) {} auto [a, b] = two; auto f = [&](int z) { return z; }; try {} catch (const Bad &e) {} return true; }
int *make() { return nullptr; }
"#;

#[test]
fn c_and_cpp() {
    assert_eq!(said(Lang::Cpp, CPP), "macro MOST, macro TWICE, field point_t.x, type point_t, type callback, ~function outside, function use, module shop, type shop.Order, field Order.total, field Order.go, ~function Order.pay, function Order.in, type Order.Money, type Order.Kind, case Kind.One, case Kind.Two, function Order.pay, function make");
    assert_eq!(locals(Lang::Cpp, CPP), "by o T N t a by q by left x a b f z e");
    assert_eq!(said(Lang::C, "struct order { int total, *next; };\nenum kind { ONE, TWO };\nstatic int all = 0, *some;\nchar *named(void) { return 0; }\n"), "type order, field order.total, field order.next, type kind, case kind.ONE, case kind.TWO, value all, value some, function named");
}

const RUBY: &str = r#"
MOST = 1
module Shop
  class Order < Base
    attr_reader :total, :name
    KIND = :one
    def initialize(total, name = 1, *more, key: 2, **rest, &block)
      @total = total; left = 1
      all.each { |x, (y, z)| x }
      begin; rescue Bad => e; e; end
    end
    def self.make; end
    def pay?(by) = true
    has_many :lines
  end
end
"#;

#[test]
fn ruby_php_csharp_and_bash() {
    assert_eq!(said(Lang::Ruby, RUBY), "value MOST, module Shop, type Shop.Order, field Order.total, field Order.name, field Order.KIND, function Order.initialize, function Order.make, function Order.lines");
    assert_eq!(locals(Lang::Ruby, RUBY), "total name more key rest block left x y z e by");
    let php = "<?php\nconst MOST = 1;\nabstract class Order extends Base {\n  const KIND = 1; private int $total = 0;\n  public function __construct(private int $rest, $q = 1) { $left = 1; $left = 2; }\n  public function pay(string $by): bool { foreach ($all as $k => $v) {} [$a, $b] = $two; try {} catch (Bad $e) {} return true; }\n  abstract function go();\n}\nenum Kind: string { case One = 'a'; }\nfunction free($t) {}\n";
    assert_eq!(said(Lang::Php, php), "value MOST, type Order, field Order.KIND, field Order.total, function Order.__construct, field Order.rest, function Order.pay, ~function Order.go, type Kind, case Kind.One, function free");
    assert_eq!(locals(Lang::Php, php), "q left by k v a b e t");
    let cs = "namespace Shop.Orders;\npublic class Order<T> : Base {\n  private int total = 0; public int Area { get; set; }\n  public Order(int total) { this.total = total; }\n  public bool Pay(string by) { var (a, b) = two; foreach (var x in all) {} try {} catch (Bad e) {} all.Map(q => q); if (o is Item it) {} Go(out var n); return true; }\n  enum Kind { One, Two = 2 } delegate void Handler(int a);\n}\nrecord Point(int X, int Y);\n";
    assert_eq!(said(Lang::CSharp, cs), "type Order, field Order.total, field Order.Area, function Order.Pay, type Order.Kind, case Kind.One, case Kind.Two, type Order.Handler, type Point, field Point.X, field Point.Y");
    assert_eq!(locals(Lang::CSharp, cs), "T total by a b x e q it n a");
    assert_eq!(said(Lang::Bash, "MOST=1\nexport OTHER=2\npay() { local left=1; }\nfunction free { :; }\npay \"$MOST\"\n"), "value MOST, value OTHER, function pay, value left, function free");
}

#[test]
fn without_a_parser_the_word_before_says_it() {
    assert_eq!(said(Lang::Other, "message Order {\n  int32 total = 1;\n}\nservice Shop { rpc Pay (Order) returns (Order); }\n"), "type Order, type Shop, function Pay");
    assert_eq!(goes(&[("a.lua", "local x = ‸pay(1)\n"), ("b.lua", "function pay(by)\nend\n")]), ["b.lua:1 pay"]);
}

#[test]
fn a_name_of_the_function_is_found_in_it() {
    let at = |t: &str| goes(&[("a.rs", t)]);
    assert_eq!(at("fn a(x: u32) {\n    let x = x + 1;\n    use(‸x);\n}\n"), ["a.rs:2 x"]);
    // It isn't there yet.
    assert_eq!(at("fn a(x: u32) {\n    let x = ‸x + 1;\n}\n"), ["a.rs:1 x"]);
    assert_eq!(at("fn a(x: u32) {\n    if let Some(x) = b {\n        x;\n    }\n    ‸x;\n}\n"), ["a.rs:1 x"]);
    assert_eq!(at("fn a() {\n    list.map(|x| {\n        println!(\"{}\", ‸x)\n    });\n}\n"), ["a.rs:2 x"]);
    assert_eq!(goes(&[("a.py", "def a(x):\n    y = x\n    y = y + 1\n    return ‸y\n")]), ["a.py:2 y"]);
    assert_eq!(goes(&[("a.swift", "func a(_ b: Int?) {\n    if let b = b {\n        print(‸b)\n    }\n}\n")]), ["a.swift:2 b"]);
    assert_eq!(goes(&[("a.swift", "func a(_ b: Int?) {\n    if let b = ‸b {\n        print(b)\n    }\n}\n")]), ["a.swift:1 b"]);
    // A field that is called like it is something else.
    assert_eq!(goes(&[("a.rs", "struct Order { x: u32 }\nfn a(x: u32, o: Order) {\n    o.‸x;\n}\n")]), ["a.rs:1 x"]);
}

#[test]
fn what_stands_before_the_dot_says_whose_it_is() {
    let orders = "pub struct Order;\nimpl Order {\n    pub fn new() -> Order { Order }\n    pub fn pay(&self) {}\n}\n";
    let tills = "pub struct Till;\nimpl Till {\n    pub fn new() -> Till { Till }\n    pub fn pay(&self) {}\n}\n";
    let at = |t: &str| goes(&[("src/main.rs", t), ("src/order.rs", orders), ("src/till.rs", tills)]);
    assert_eq!(at("fn a() { Order::‸new(); }\n"), ["src/order.rs:3 new"]);
    assert_eq!(at("fn a(t: &mut Till) { t.‸pay(); }\n"), ["src/till.rs:4 pay"]);
    assert_eq!(at("fn a() { let t = Till::new(); t.‸pay(); }\n"), ["src/till.rs:4 pay"]);
    assert_eq!(at("fn a() { Order::new().‸pay(); }\n"), ["src/order.rs:4 pay"]);
    assert_eq!(at("struct A { left: Till }\nimpl A { fn b(&self) { self.left.‸pay(); } }\n"), ["src/till.rs:4 pay"]);
    // Nothing says it: both.
    assert_eq!(at("fn a() { go().‸pay(); }\n").len(), 2);
    assert_eq!(goes(&[("src/till.rs", "impl Till {\n    fn a(&self) { self.‸pay(); }\n    fn pay(&self) {}\n}\n"), ("src/order.rs", orders)]), ["src/till.rs:3 pay"]);
}

#[test]
fn a_file_is_a_module_and_an_import_a_path() {
    let one = ("shop/orders.py", "class Order:\n    pass\n\ndef make():\n    pass\n");
    let two = ("bank/orders.py", "class Order:\n    pass\n\ndef make():\n    pass\n");
    let at = |t: &str| goes(&[("main.py", t), one, two]);
    assert_eq!(at("from shop.orders import Order\n‸Order()\n"), ["shop/orders.py:1 Order"]);
    assert_eq!(at("from bank.orders import Order as O\n‸O()\n"), ["bank/orders.py:1 Order"]);
    assert_eq!(at("from bank import orders\norders.‸make()\n"), ["bank/orders.py:4 make"]);
    assert_eq!(goes(&[("main.go", "package main\nimport \"x/till\"\nfunc main() { till.‸Open() }\n"), ("till/open.go", "package till\nfunc Open() {}\n"), ("bank/open.go", "package bank\nfunc Open() {}\n")]), ["till/open.go:2 Open"]);
    assert_eq!(goes(&[("a/main.ts", "import { pay } from \"./till\";\n‸pay();\n"), ("a/till.ts", "export const pay = () => 1;\n"), ("b/bank.ts", "export function pay() {}\n")]), ["a/till.ts:1 pay"]);
}

#[test]
fn a_body_comes_before_a_promise_and_the_program_before_its_tests() {
    assert_eq!(goes(&[("main.c", "int main() { return ‸pay(1); }\n"), ("till.h", "int pay(int by);\n"), ("till.c", "int pay(int by) { return by; }\n")]), ["till.c:1 pay"]);
    assert_eq!(goes(&[("main.rs", "fn main() { ‸pay(); }\n"), ("tests/till.rs", "fn pay() {}\n"), ("till.rs", "pub fn pay() {}\n")]), ["till.rs:1 pay"]);
    // A type and a function that are called the same.
    assert_eq!(goes(&[("a.swift", "let x: ‸Order = y\n"), ("b.swift", "struct Order {}\nfunc order() {}\n")]), ["b.swift:1 Order"]);
}

#[test]
fn a_definition_knows_itself() {
    let u = asked(Lang::Rust, "pub fn pay() {}\n", 8).unwrap();
    assert!(u.is_definition && u.name == "pay" && u.local.is_none());
    let u = asked(Lang::Rust, "fn a() { let rest = 1; }\n", 14).unwrap();
    assert!(u.is_definition && u.local.is_some());
    assert!(asked(Lang::Rust, "let a = 15;\n", 9).is_none());
    // A word in a comment is a name too.
    assert_eq!(goes(&[("a.rs", "/// Like [`‸Order`].\nfn a() {}\nstruct Order;\n")]), ["a.rs:3 Order"]);
    assert_eq!(asked(Lang::Ruby, "def a\n  pay?(1)\nend\n", 9).unwrap().name, "pay?");
}

#[test]
fn a_file_that_only_uses_a_name_is_not_parsed() {
    assert!(!may_define(Lang::Rust, b"fn a() { pay(1); x.pay(); Till::pay() }", "pay"));
    assert!(may_define(Lang::Rust, b"impl A {\n    pub fn pay<T>(x: T) {} }", "pay"));
    assert!(may_define(Lang::Rust, b"struct A { pay: u32 }", "pay"));
    assert!(may_define(Lang::Python, b"self.pay = 1", "pay") && !may_define(Lang::Python, b"till.pay(1)", "pay"));
    assert!(may_define(Lang::Swift, b"case one, pay(Int)", "pay"));
    assert!(may_define(Lang::Go, b"type A interface {\n\tPay(by string)\n}", "Pay"));
    assert!(!may_define(Lang::Rust, b"fn payment() {}", "pay"));
    for use_ in ["x: Order", "Vec<Order>", "&Order", "-> Order", "(Order, u8)", "Order::new()", "impl Order {", "for Order {", "use a::Order;"] {
        assert!(!may_define(Lang::Rust, use_.as_bytes(), "Order"), "{use_}");
    }
    for use_ in ["x: Order", "[Order]", "-> Order?", "Order(1)", "pay(order, Order.self)", "extension Order {"] {
        assert!(!may_define(Lang::Swift, use_.as_bytes(), "Order"), "{use_}");
    }
}

#[test]
fn what_is_called_the_same_is_of_the_same_type() {
    let gpui = "struct Context;\nimpl Context {\n    fn notify(&self) {}\n}\nstruct Client;\nimpl Client {\n    fn notify(&self) {}\n}\n";
    let here = "fn a(cx: &mut Context<Self>) {}\nfn b(cx: &mut Context<Self>) {}\nfn c(cx: &App) {}\nfn d() {\n    listen(|_, cx| cx.‸notify());\n}\n";
    assert_eq!(goes(&[("a.rs", here), ("gpui.rs", gpui)]), ["gpui.rs:3 notify"]);
}

/// A part of a file says the same as all of it. On real code:
///
///     RAVENGLASS_CODE=~/dev/zed cargo test --release -p ravenglass-names -- --ignored --nocapture
#[test]
#[ignore = "needs a folder with code"]
fn a_part_says_what_the_whole_says() {
    use std::collections::BTreeMap;
    let mut folders = vec![std::path::PathBuf::from(std::env::var("RAVENGLASS_CODE").expect("RAVENGLASS_CODE"))];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() && e.file_name() != ".git" && e.file_name() != "target" => folders.push(e.path()),
                Ok(t) if t.is_file() => files.push(e.path()),
                _ => {}
            }
        }
    }
    files.retain(|f| f.metadata().is_ok_and(|m| (8 << 10..2 << 20).contains(&m.len())) && Lang::of(&f.to_string_lossy(), "").is_some_and(|l| l != Lang::Other));
    files.sort();
    // Enough to know, and done in a few seconds.
    let every = files.len() / 400 + 1;
    let files = files.into_iter().step_by(every);
    #[derive(Default)]
    struct Sum {
        files: usize,
        asked: usize,
        whole_again: usize,
        other: usize,
        was: std::time::Duration,
        is: std::time::Duration,
        longest: std::time::Duration,
    }
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    let mut shown = 0;
    for path in files {
        let name = path.to_string_lossy().into_owned();
        let Some(lang) = Lang::of(&name, "").filter(|l| *l != Lang::Other) else { continue };
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if text.len() < 8 << 10 || text.len() > 2 << 20 {
            continue;
        }
        let sum = sums.entry(format!("{lang:?}")).or_default();
        let start = std::time::Instant::now();
        let whole = Parsed::new(lang, &text);
        sum.was += start.elapsed();
        sum.files += 1;
        let mut names: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| w.len() > 2 && !w.starts_with(|c: char| c.is_ascii_digit())).collect();
        names.sort_unstable();
        names.dedup();
        let step = names.len() / 60 + 1;
        for n in names.into_iter().step_by(step).filter(|n| may_define(lang, text.as_bytes(), n)) {
            let start = std::time::Instant::now();
            let part = definitions(lang, &text, n);
            let took = start.elapsed();
            sum.is += took;
            sum.longest = sum.longest.max(took);
            sum.asked += 1;
            let places: Vec<usize> = define::places(text.as_bytes(), n).filter(|at| plain::may_be_defined(lang, text.as_bytes(), at)).map(|at| at.start).collect();
            if Parsed::only(lang, &text, &places).part == define::Part::All {
                sum.whole_again += 1;
                if std::env::var("WHY").is_ok() && sum.whole_again % 40 == 1 {
                    let r = part::around(lang, &text, &places).unwrap_or_default();
                    println!("---- {name} {n} {}\n{}", whole.tree.as_ref().is_some_and(|t| t.root_node().has_error()), r.iter().map(|r| &text[r.start_byte..r.end_byte]).collect::<Vec<_>>().join("~~~\n").lines().take(45).collect::<Vec<_>>().join("\n"));
                }
            }
            let mut all = whole.definitions(n);
            all.retain(|d| d.kind != Kind::Local);
            let say = |d: &[Definition]| d.iter().map(|d| (text[..d.start].matches('\n').count() + 1, d.kind, d.within.clone(), d.has_body)).collect::<Vec<_>>();
            if say(&part) != say(&all) {
                sum.other += 1;
                shown += 1;
                if shown <= 40 {
                    println!("{name} {n}\n   whole {:?}\n   part  {:?}", say(&all), say(&part));
                }
            }
        }
    }
    for (lang, s) in sums {
        println!("{lang}: {} files, {} names, {} parsed whole all the same, {} say something else; whole {:?}, part {:?} each, at most {:?}", s.files, s.asked, s.whole_again, s.other, s.was / s.files as u32, s.is / s.asked.max(1) as u32, s.longest);
    }
}

/// Code in quotes is indented as it likes, and what it defines isn't there.
#[test]
fn what_is_in_quotes_is_passed_over_without_the_whole_file() {
    let rest = "/// More.\nfn other() {\n    let a = 1;\n}\n\n".repeat(400);
    let quoted = "#[test]\nfn finds() {\n    let text = r#\"\n    struct A {\n    }\n        fn pay() {}\n    \"#;\n}\n\nconst CODE: &str = \"\n  outline: fn pay\n\";\n\n";
    let text = format!("{rest}{quoted}impl Till {{\n    fn pay(&self) {{}}\n}}\n");
    let places: Vec<usize> = define::places(text.as_bytes(), "pay").map(|p| p.start).collect();
    assert_eq!(places.len(), 3);
    let file = Parsed::only(Lang::Rust, &text, &places);
    assert_eq!(file.part, define::Part::Some);
    let found = file.definitions("pay");
    assert_eq!(found.iter().map(|d| (d.start, d.within.as_deref())).collect::<Vec<_>>(), [(places[2], Some("Till"))]);
}

/// Somebody may put it into a request. It takes the square of its depth to go
/// to each of these names, so at some point nobody does.
#[test]
fn brackets_without_end_take_no_time() {
    let deep = 30_000;
    let text = format!("const y = {}1{};\nfunction x() {{}}\n", "(x + ".repeat(deep), ")".repeat(deep));
    std::thread::Builder::new().stack_size(2 << 20).spawn(move || {
        let start = std::time::Instant::now();
        definitions(Lang::JavaScript, &text, "x");
        look(Lang::JavaScript, &text, &Syntax::of(Lang::JavaScript, &text), 11);
        let took = start.elapsed();
        println!("{took:?}");
        assert!(took.as_secs() < if cfg!(debug_assertions) { 12 } else { 2 }, "{took:?}");
    }).unwrap().join().unwrap();
}

/// What only names a type isn't parsed for: one long file more would take as
/// long as all the others.
#[test]
fn a_type_that_is_lent_is_not_defined_there() {
    let may = |text: &str| may_define(Lang::Rust, text.as_bytes(), "Till");
    for text in ["fn pay(till: &mut Till) {}", "fn pay<'a>(till: &'a mut Till) {}", "|till: & mut Till, cx| {}"] {
        assert!(!may(text), "{text}");
    }
    for text in ["static mut Till: u32 = 1;", "let mut Till = 1;", "fn pay((mut Till, b): (u32, u32)) {}", "pub struct Till;"] {
        assert!(may(text), "{text}");
    }
}
