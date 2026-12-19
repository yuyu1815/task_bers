//! Quick-reference illustrations assembled exclusively from the demo
//! panels rendered in this run. Never include a user's screen or settings.
use super::*;
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};

const BLUE: u32 = 0x006cbb;
const INK: u32 = 0x102a42;
const PAPER: u32 = 0xf1f6fb;
const GOLD: u32 = 0xffc845;

fn shot(name: &str) -> Id {
    let path = std::env::current_dir()
        .unwrap()
        .join(format!("target/shots/{name}.png"));
    unsafe {
        let raw: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![raw, initWithContentsOfFile:&*mac::ns(path.to_str().unwrap())]
    }
}

fn save(name: &str, s: Scene, page: Rect) {
    let mut frame = Panel::new(true);
    frame.set(page);
    frame.update(s);
    frame.snapshot(&format!("target/shots/{name}.png"));
}

fn caption(s: &mut Scene, x: f64, y: f64, number: &str, title: &str) {
    s.fill(r(x, y, 28., 28.), BLUE);
    s.center(r(x, y, 28., 28.), number, WHITE, 16.);
    s.heading(r(x + 40., y - 4., 328., 36.), title, INK, 20.);
}

fn compact_bar(s: &mut Scene, bar: &mut Bar, x: f64, y: f64, width: f64) {
    bar.screen.w = width;
    bar.config.search = tenbar::model::Search::Icon;
    bar.layout();
    s.image(r(x, y, width, 40.), bar.bar.illustration());
    let button = bar.cell(Item::App(0));
    s.border(r(x + button.x, y, button.w, button.h), GOLD, 2.);
}

fn maximized(bar: &mut Bar) {
    let page = r(0., 0., 584., 528.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    caption(&mut s, 22., 19., "1", "最大化した窓の下端まで使う");
    s.fill(r(22., 62., 540., 148.), WHITE);
    s.detail(38., 68., r(334., 534., 488., 141.), shot("taskbar-area"));
    s.fill(r(22., 211., 540., 3.), BLUE);
    caption(&mut s, 22., 234., "2", "画面の端へ → バーが戻る");
    s.fill(r(22., 276., 540., 230.), 0x386391);
    s.image(r(32., 288., 419., 178.), shot("hover"));
    compact_bar(&mut s, bar, 22., 466., 540.);
    s.glyph("down", r(486., 335., 32., 32.), WHITE);
    s.glyph("down", r(486., 356., 32., 32.), WHITE);
    save("maximized", s, page);
}

fn preview_setup() {
    let page = r(0., 0., 1060., 292.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    for (x, n, label) in [
        (24., "1", "画像が出ないとき"),
        (270., "2", "Mac で TenBar を許可"),
        (617., "3", "バーのアイコンに合わせる"),
    ] {
        caption(&mut s, x, 22., n, label);
    }
    s.image(r(24., 76., 208., 154.), shot("preview"));
    s.border(r(34., 195., 188., 25.), GOLD, 2.);
    s.detail(
        270.,
        76.,
        r(327., 401., 309., 154.),
        shot("test-preview-page"),
    );
    s.border(r(280., 127., 224., 37.), GOLD, 2.);
    s.image(r(617., 64., 419., 178.), shot("hover"));
    for x in [240., 587.] {
        s.glyph("right", r(x, 140., 22., 22.), BLUE);
    }
    s.text(
        r(270., 248., 684., 28.),
        "窓ごとに切り替えるときは、アクセシビリティもオンにします。",
        INK,
        14.,
    );
    save("preview-help", s, page);
}

pub(super) fn render(bar: &mut Bar) {
    preview_setup();
    bar.config = Config::default();
    maximized(bar);
    let page = r(0., 0., 1200., 1030.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    s.fill(r(0., 0., 1200., 78.), 0x113552);
    s.glyph("start", r(28., 25., 26., 26.), 0x73d4ff);
    s.heading(
        r(74., 13., 546., 52.),
        format!("TenBar  {}　操作の早見表", env!("CARGO_PKG_VERSION")),
        WHITE,
        26.,
    );
    s.heading(r(735., 15., 160., 48.), "時計の左から →", WHITE, 16.);
    s.image(r(907., 19., 265., 40.), shot("wired"));
    s.border(r(931., 19., 72., 40.), GOLD, 2.);
    s.border(r(1027., 19., 24., 40.), GOLD, 2.);
    for (x, y, i, title) in [
        (28., 100., "1", "Wi-Fi 一覧・有線 LAN"),
        (416., 100., "2", "アプリごとの音量"),
        (804., 100., "3", "歯車でコントロール センター"),
        (804., 538., "4", "電池のマークで残り時間"),
        (28., 684., "5", "画面端でバーを再表示"),
        (493., 684., "6", "スタートでタイルを編集"),
        (874., 684., "7", "電源から再起動"),
    ] {
        caption(&mut s, x, y, i, title);
    }
    s.image(r(28., 143., 360., 504.), shot("network"));
    s.detail(416., 143., r(0., 86., 360., 50.), shot("mixer-start"));
    s.border(r(677., 149., 88., 38.), GOLD, 2.);
    s.glyph("down", r(584., 199., 24., 24.), BLUE);
    s.image(r(416., 229., 360., 324.), shot("sound"));
    s.text(
        r(416., 564., 360., 35.),
        "つまみをドラッグして音量を変更",
        INK,
        16.,
    );
    s.text(
        r(416., 599., 360., 35.),
        "アプリのアイコンを押すと消音",
        INK,
        16.,
    );
    s.image(r(804., 143., 368., 374.), shot("control"));
    s.detail(804., 580., r(0., 6., 360., 67.), shot("battery"));
    s.fill(r(28., 664., 1144., 1.), 0xcbdce9);
    s.image(r(28., 728., 419., 178.), shot("hover"));
    compact_bar(&mut s, bar, 28., 906., 419.);
    s.text(
        r(28., 961., 435., 36.),
        "アイコンに合わせて窓を選択、右クリックでメニュー",
        INK,
        15.,
    );
    s.detail(493., 728., r(318., 0., 330., 46.), shot("start"));
    s.border(r(706., 733., 101., 38.), GOLD, 2.);
    s.detail(493., 789., r(318., 0., 330., 160.), shot("tiles"));
    s.text(
        r(493., 961., 350., 36.),
        "鉛筆で名前を変更　・　× で解除",
        INK,
        15.,
    );
    s.image(r(874., 728., 298., 283.), shot("power"));
    s.border(r(882., 793., 282., 34.), GOLD, 2.);
    s.border(r(882., 904., 282., 34.), GOLD, 2.);
    save("quick-guide", s, page);
}
